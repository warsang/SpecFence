//! The runtime enforcement point: one hash lookup per call, a deny for everything it does not recognise, a
//! record written before the effect, and no capability the worker can reach.
//!
//! This is where a frozen table stops being an artifact and starts being the only way a session can act. The
//! monitor is deterministic and has no model in the loop. What it adds to the table is the part a table
//! cannot carry on its own:
//!
//! 1. **Every unknown resolves to a denial.** An unknown state, an unknown tool, a state with no row for the
//!    tool, a row whose guards all decline, a terminal state, a caller that is not the session's current
//!    state, and a guard that panics all end at one [`Deny`] from a closed enum. There is no default arm in
//!    the decision and no code path that admits because it did not recognise something.
//! 2. **The record is written before the effect.** A decision is chained into the audit log before the
//!    upstream call and the completion is a second entry, so a crash mid-call leaves an admit that says a
//!    call may have escaped. A decision that cannot be logged is not taken.
//! 3. **Approval is bound to the call.** In a state labelled [`Taint::Approval`] the call runs only with an
//!    approval for exactly that call in exactly that session, spent once, inside a time to live.
//! 4. **The worker has no key.** Sessions authenticate with a per-session token the monitor holds only a
//!    digest of, and the upstream credentials live in a type with no public constructor. The worker's whole
//!    surface is [`Monitor::serve`]: a frame in, a frame out.
//!
//! What this module is not: a transport, a socket, or a network namespace. The wire is a string and the
//! deployment owns how it crosses the boundary; see the module's closing notes in
//! `.planning/2026-12-25-monitor-cluster.md` for what a real deployment has to add around it.

mod approval;
mod audit;
mod call;
mod deny;
mod session;
mod table;
mod wire;

pub use approval::ApprovalId;
pub use audit::{verify, BreakReason, ChainBreak, MemorySink, Sink, Verified};
pub use call::ToolCall;
pub use deny::{Deny, Refusal};
pub use session::{
    Clock, Credential, Entropy, Monotonic, SessionId, SessionToken, StdEntropy, TOKEN_BYTES,
};
pub use table::{Guards, OpaqueGuards};
pub use wire::{Prepared, Ready, Reply, MAX_FRAME_BYTES};

use crate::catalog::{ToolLabels, Verdict};
use crate::flags::{Guardrail, Mode, RolloutConfig};
use crate::lock::Lock;
use crate::spec::{Taint, ValidatedTable};
use audit::{Outcome, ABSENT};
use wire::{decode_frame, Frame};
use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex};
use table::{FrozenTable, StateRow, Step};


/// The bounds a session runs under.
///
/// These are the monitor's own limits, not the meta-policy caps of issue #13: they bound how long a state
/// may stand and how long an approval lives, and the deployment passes them in. A planner cannot reach
/// them, because nothing a plan says is read here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// How long a session may stand in one state before calls in it deny with
    /// [`Deny::StateTimeout`].
    pub state_ttl_ms: u64,
    /// How long an approval may be spent after it was granted.
    pub approval_ttl_ms: u64,
}

impl Limits {
    /// The bounds a deployment gets when it names none: a minute in a state, thirty seconds to approve.
    pub const DEFAULT: Limits = Limits {
        state_ttl_ms: 60_000,
        approval_ttl_ms: 30_000,
    };
}

impl Default for Limits {
    fn default() -> Limits {
        Limits::DEFAULT
    }
}

/// What a seam says when it could not do its job.
///
/// It is deliberately empty: a sink that cannot write and an upstream that fails are both answered by a
/// code from the monitor's own closed vocabulary, because the sentence a failing seam would like to add is
/// exactly the kind of text that must not reach the worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unavailable;

/// Where the monitor's outbound calls go, and the seam that keeps the credentials out of the worker.
///
/// The credential is a parameter rather than a field a caller could hold, so the only code that ever sees
/// one is the monitor and the upstream client the deployment wired into it.
pub trait Upstream: Send + Sync {
    /// Run the call. An error is answered as [`Deny::InternalDeny`] and the upstream's own text never
    /// reaches the worker: an error message from a tool is attacker-adjacent data about the tool.
    fn call(&self, credential: &Credential, call: &ToolCall) -> Result<String, Unavailable>;
}

/// The five seams, the two bounds and the rollout modes a monitor is built from.
pub struct Config {
    pub limits: Limits,
    pub rollout: RolloutConfig,
    pub guards: Arc<dyn Guards>,
    pub sink: Arc<dyn Sink>,
    pub entropy: Arc<dyn Entropy>,
    pub clock: Arc<dyn Clock>,
    pub upstream: Arc<dyn Upstream>,
}

impl Config {
    /// A configuration with every seam but the outbound one set to its shipped implementation.
    ///
    /// The seams are shared rather than owned so the process that wired them keeps its own handle: an
    /// operator watching the sink and the upstream is the operator who notices a session that stopped
    /// making calls.
    pub fn new(upstream: Arc<dyn Upstream>) -> Config {
        Config {
            limits: Limits::default(),
            rollout: RolloutConfig::default(),
            guards: Arc::new(OpaqueGuards),
            sink: Arc::new(MemorySink::new()),
            entropy: Arc::new(StdEntropy),
            clock: Arc::new(Monotonic::new()),
            upstream,
        }
    }
}

/// One session's half of the state, keyed in the monitor by its token's digest.
#[derive(Debug)]
struct Session {
    id: String,
    open: bool,
    current: String,
    entered_ms: u64,
    visits: HashMap<String, u32>,
}

/// Everything a decision mutates, behind one lock, so a decision and the approval it spends are one step.
#[derive(Debug, Default)]
struct Inner {
    sessions: HashMap<String, Session>,
    approvals: approval::Approvals,
}

/// The enforcement point.
///
/// A monitor is built from a validated table, the pin that catalog names, and the credentials the
/// deployment owns. It is shared by every session the deployment runs against those artifacts, and
/// [`Monitor::serve`] takes `&self` for that reason: the decisions are serialised by a lock rather than by
/// a single owner, and a call that arrives concurrently with another cannot interleave inside a decision.
pub struct Monitor {
    table: FrozenTable,
    catalog: String,
    labels: HashMap<String, ToolLabels>,
    limits: Limits,
    rollout: RolloutConfig,
    guards: Arc<dyn Guards>,
    entropy: Arc<dyn Entropy>,
    clock: Arc<dyn Clock>,
    upstream: Arc<dyn Upstream>,
    keys: session::KeyRing,
    inner: Mutex<Inner>,
    audit: Mutex<audit::AuditLog>,
}

impl Monitor {
    /// Build a monitor, or refuse to.
    ///
    /// The refusal is [`Deny::CatalogMismatch`] and it happens before any session exists, because it is the
    /// moment the frozen table is compared against the pin: a table row that names a tool the pin does not
    /// hold would be a route the monitor cannot execute, and a credential offered for a tool the pin denies
    /// would be a capability the catalog has already refused.
    ///
    /// ```
    /// use specfence::lock::Lock;
    /// use specfence::monitor::{
    ///     Config, Credential, Monitor, Prepared, Reply, ToolCall, Unavailable, Upstream,
    /// };
    /// use std::sync::Arc;
    ///
    /// struct Nop;
    /// impl Upstream for Nop {
    ///     fn call(&self, _credential: &Credential, _call: &ToolCall) -> Result<String, Unavailable> {
    ///         Ok("done".to_string())
    ///     }
    /// }
    ///
    /// let pin = Lock::load("tests/fixtures/catalog.lock").expect("the pinned catalog");
    /// let source = std::fs::read_to_string("tests/fixtures/monitor.json").expect("the fixture table");
    /// let table = specfence::spec::parse(&source).expect("the fixture table parses");
    /// let monitor = Monitor::new(&table, &pin, &[("fs.read", "seed-for-read")], Config::new(Arc::new(Nop)))
    ///     .expect("every tool the table routes is pinned and held");
    /// let (_, token) = monitor.open_session().expect("a fresh session");
    /// let request = format!(
    ///     r#"{{"token":"{}","state":"start","tool":"fs.read","args":{{"path":"a.txt"}}}}"#,
    ///     token.reveal()
    /// );
    /// let Prepared::Admitted(ready) = monitor.prepare(&request) else {
    ///     panic!("the table routes this call from the entry state, so it has to be admitted");
    /// };
    /// assert_eq!(monitor.run(ready), Reply::Completed("done".to_string()));
    /// ```
    pub fn new(
        table: &ValidatedTable,
        pin: &Lock,
        secrets: &[(&str, &str)],
        config: Config,
    ) -> Result<Monitor, Deny> {
        let catalog = pin.hash().map_err(|_| Deny::CatalogMismatch)?;
        let mut labels: HashMap<String, ToolLabels> = HashMap::with_capacity(pin.entries().len());
        for entry in pin.entries() {
            labels.insert(entry.tool.clone(), entry.labels);
        }
        let mut keys = session::KeyRing::default();
        for (tool, secret) in secrets {
            let labels = labels.get(*tool).ok_or(Deny::CatalogMismatch)?;
            if labels.verdict() != Verdict::Admit {
                return Err(Deny::CatalogMismatch);
            }
            keys.hold(tool, secret);
        }
        let frozen = FrozenTable::index(table);
        let audit = audit::AuditLog::new(config.sink, frozen.hash(), &catalog);
        Ok(Monitor {
            table: frozen,
            catalog,
            labels,
            limits: config.limits,
            rollout: config.rollout,
            guards: config.guards,
            entropy: config.entropy,
            clock: config.clock,
            upstream: config.upstream,
            keys,
            inner: Mutex::new(Inner::default()),
            audit: Mutex::new(audit),
        })
    }

    /// The frozen table this monitor executes.
    pub fn table_hash(&self) -> &str {
        self.table.hash()
    }

    /// The pin this monitor compares against.
    pub fn catalog_hash(&self) -> &str {
        &self.catalog
    }

    /// The head of the audit chain. A deployment that keeps this value somewhere the worker cannot write
    /// makes a wholesale truncation of the log visible; a verifier alone cannot see one.
    pub fn audit_head(&self) -> Result<String, Deny> {
        let audit = self.audit.lock().map_err(|_| Deny::InternalDeny)?;
        Ok(audit.head().to_string())
    }

    /// Start a session: a token for the worker and an id for the log.
    ///
    /// The monitor keeps the token's digest and nothing else. Neither value is written anywhere, and the
    /// token has no `Display`, so a log line cannot carry it even by accident.
    pub fn open_session(&self) -> Result<(SessionId, SessionToken), Deny> {
        let mut inner = self.inner.lock().map_err(|_| Deny::InternalDeny)?;
        let token = session::mint(&*self.entropy);
        let id = SessionId::new(session::mint(&*self.entropy));
        let mut visits = HashMap::new();
        visits.insert(self.table.entry().to_string(), 1);
        inner.sessions.insert(
            session::token_digest(&token),
            Session {
                id: id.as_str().to_string(),
                open: true,
                current: self.table.entry().to_string(),
                entered_ms: self.clock.now_ms(),
                visits,
            },
        );
        Ok((id, SessionToken::new(token)))
    }

    /// End a session. Its token is refused from then on, and the refusal is logged rather than ignored.
    pub fn end_session(&self, id: &SessionId) -> Result<(), Deny> {
        let mut inner = self.inner.lock().map_err(|_| Deny::InternalDeny)?;
        let Some(session) = inner
            .sessions
            .values_mut()
            .find(|session| session.id == id.as_str())
        else {
            return Err(Deny::TransitionDenied);
        };
        session.open = false;
        Ok(())
    }

    /// Grant an approval for one call in one session, and return the id the worker will present.
    ///
    /// This is the approver's channel, not the worker's: it takes a session id and a decoded call, and a
    /// worker holds neither. The grant is for `/that/` hash, so approving `send(to=a@x)` does not approve
    /// `send(to=b@x)` however alike the two look.
    pub fn grant(&self, session: &SessionId, call: &ToolCall) -> Result<ApprovalId, Deny> {
        let mut inner = self.inner.lock().map_err(|_| Deny::InternalDeny)?;
        let open = inner
            .sessions
            .values()
            .any(|candidate| candidate.id == session.as_str() && candidate.open);
        if !open {
            return Err(Deny::TransitionDenied);
        }
        let id = session::mint(&*self.entropy);
        Ok(inner.approvals.grant(
            id,
            session.as_str(),
            call.hash(),
            self.clock.now_ms(),
            self.limits.approval_ttl_ms,
        ))
    }

    /// Decide a frame and record the decision, without executing it.
    ///
    /// This is one half of [`Monitor::serve`] and it is public so the window between the decision and the
    /// effect can be driven in a test: dropping the returned [`Ready`] is a process that died mid-call, and
    /// the admit line is already in the log when that happens.
    pub fn prepare(&self, frame: &str) -> Prepared {
        let Ok(mut inner) = self.inner.lock() else {
            return self.poisoned();
        };
        let now = self.clock.now_ms();
        let frame = match decode_frame(frame) {
            Ok(frame) => frame,
            Err(refusal) => {
                self.note(ABSENT, ABSENT, ABSENT, ABSENT, Outcome::Refused(refusal));
                return Prepared::Refused(refusal);
            }
        };
        let Some(token) = frame.token.as_deref().filter(|token| !token.is_empty()) else {
            self.note(ABSENT, ABSENT, ABSENT, ABSENT, Outcome::Refused(Refusal::NoToken));
            return Prepared::Refused(Refusal::NoToken);
        };
        let Inner { sessions, approvals } = &mut *inner;
        let Some(session) = sessions.get_mut(&session::token_digest(token)) else {
            self.note(ABSENT, ABSENT, ABSENT, ABSENT, Outcome::Refused(Refusal::WrongToken));
            return Prepared::Refused(Refusal::WrongToken);
        };
        if !session.open {
            self.note(&session.id, ABSENT, ABSENT, ABSENT, Outcome::Refused(Refusal::EndedSession));
            return Prepared::Refused(Refusal::EndedSession);
        }
        let call = match ToolCall::decode(&frame.state, &frame.tool, frame.args.clone()) {
            Ok(call) => call,
            Err(deny) => {
                self.note(&session.id, &frame.state, &frame.tool, ABSENT, Outcome::Denied(deny));
                return Prepared::Denied(deny);
            }
        };
        let admitted = self.decide(session, approvals, &frame, &call, now);
        match admitted {
            Ok(to) => self.admit(session, &call, to, now),
            Err(deny) => {
                let digest = call.arguments_digest();
                self.note(&session.id, &frame.state, &frame.tool, digest, Outcome::Denied(deny));
                Prepared::Denied(deny)
            }
        }
    }

    /// Execute an admitted call and record what happened.
    ///
    /// The completion is a second entry, so an admit with no completion behind it is a call that may have
    /// escaped rather than a call that never ran. A failure to write the completion is answered as a denial
    /// even though the effect may have happened, because an unrecorded execution is the one outcome the
    /// worker must not read as success.
    pub fn run(&self, ready: Ready) -> Reply {
        let Ready { session, call } = ready;
        let digest = call.arguments_digest();
        let Some(credential) = self.keys.credential(call.tool()) else {
            self.note(&session, call.state(), call.tool(), digest, Outcome::Failed);
            return Reply::Denied(Deny::InternalDeny);
        };
        let outcome = match self.upstream.call(credential, &call) {
            Ok(output) => {
                let settled =
                    self.record(&session, call.state(), call.tool(), digest, Outcome::Complete);
                if settled.is_err() {
                    return Reply::Denied(Deny::InternalDeny);
                }
                return Reply::Completed(output);
            }
            Err(_) => Outcome::Failed,
        };
        self.note(&session, call.state(), call.tool(), digest, outcome);
        Reply::Denied(Deny::InternalDeny)
    }

    /// Decide and execute one frame. The whole worker-facing surface.
    pub fn serve(&self, frame: &str) -> String {
        match self.prepare(frame) {
            Prepared::Admitted(ready) => self.run(ready).frame(),
            Prepared::Denied(deny) => Reply::Denied(deny).frame(),
            Prepared::Refused(refusal) => Reply::Refused(refusal).frame(),
        }
    }

    /// The decision: every check that must hold before an admit line is written, in a fixed order.
    ///
    /// The order is part of the design. The session's own state is checked before the table is read, the
    /// table before the catalog, the catalog before the approval, and the approval before the budget of the
    /// state it would enter, so a refusal never spends an approval and never says anything about a tool the
    /// table does not route.
    fn decide(
        &self,
        session: &Session,
        approvals: &mut approval::Approvals,
        frame: &Frame,
        call: &ToolCall,
        now: u64,
    ) -> Result<String, Deny> {
        let (current, step) = self.resolve(session, call, now)?;
        let to = step.to().to_string();
        self.reachable(call)?;
        let target = self.table.state(&to).ok_or(Deny::InternalDeny)?;
        let visits = session.visits.get(&to).copied().unwrap_or(0);
        if visits.saturating_add(1) > target.visit_budget() {
            self.relaxed(Deny::BudgetExhausted, session, call)?;
        }
        if current.taint() == Taint::Approval {
            approvals.consume(frame.approval.as_deref(), &session.id, call.hash(), now)?;
        }
        Ok(to)
    }

    /// Find the successor this call takes, or say why it takes none.
    fn resolve(
        &self,
        session: &Session,
        call: &ToolCall,
        now: u64,
    ) -> Result<(&StateRow, &Step), Deny> {
        if call.state() != session.current {
            return Err(Deny::TransitionDenied);
        }
        let state = self.table.state(&session.current).ok_or(Deny::InternalDeny)?;
        if now.saturating_sub(session.entered_ms) > self.limits.state_ttl_ms {
            self.relaxed(Deny::StateTimeout, session, call)?;
        }
        let visits = session.visits.get(&session.current).copied().unwrap_or(0);
        if visits > state.visit_budget() {
            self.relaxed(Deny::BudgetExhausted, session, call)?;
        }
        if state.is_terminal() {
            return Err(Deny::TransitionDenied);
        }
        let row = state.row(call.tool()).ok_or(Deny::TransitionDenied)?;
        for step in row.steps() {
            if self.guard_admits(step, call)? {
                return Ok((state, step));
            }
        }
        Err(Deny::TransitionDenied)
    }

    /// Ask the rollout config what a firing guardrail means here, and record the answer before the effect.
    ///
    /// `Ok` means the call goes on: the guardrail is relaxed and, in `LogOnly`, the entry that names it is
    /// already in the chain. `Err` is the denial the caller returns, which is the guardrail itself unless the
    /// entry could not be written — a relaxed admit that cannot be recorded is [`Deny::InternalDeny`],
    /// because a decision nobody can read back is the one outcome the chain exists to prevent. `Enforce` is
    /// the answer for everything the document did not mention.
    fn relaxed(&self, deny: Deny, session: &Session, call: &ToolCall) -> Result<(), Deny> {
        let Some(guardrail) = Guardrail::of_deny(deny) else {
            return Err(deny);
        };
        match self.rollout.resolve(&[guardrail]) {
            Mode::Enforce => Err(deny),
            Mode::LogOnly => {
                self.record(
                    &session.id,
                    call.state(),
                    call.tool(),
                    call.arguments_digest(),
                    Outcome::Logged(deny),
                )
                .map_err(|_| Deny::InternalDeny)
            }
            Mode::Off => Ok(()),
        }
    }

    /// Ask one step's guard, and turn a panicking guard into a denial.
    ///
    /// The guard is the one implementation a deployment supplies, so it is also the one place a decision can
    /// unwind. Catching it here rather than at the seam keeps the monitor's answer in its own vocabulary:
    /// whatever the guard did, the worker is told [`Deny::InternalDeny`] and the state does not move.
    fn guard_admits(&self, step: &Step, call: &ToolCall) -> Result<bool, Deny> {
        match catch_unwind(AssertUnwindSafe(|| self.guards.admits(step.guard(), call))) {
            Ok(admitted) => Ok(admitted),
            Err(_) => Err(Deny::InternalDeny),
        }
    }

    /// The half of the catalog check a table cannot make: the pin has to know the tool and admit it, and the
    /// monitor has to hold the credential, or the call has no route out of this process at all.
    fn reachable(&self, call: &ToolCall) -> Result<(), Deny> {
        let Some(labels) = self.labels.get(call.tool()) else {
            return Err(Deny::CatalogMismatch);
        };
        if labels.verdict() != Verdict::Admit {
            return Err(Deny::CatalogMismatch);
        }
        match self.keys.credential(call.tool()) {
            Some(_) => Ok(()),
            None => Err(Deny::CatalogMismatch),
        }
    }

    /// Record the admit and advance the session, or deny because the admit could not be written.
    fn admit(&self, session: &mut Session, call: &ToolCall, to: String, now: u64) -> Prepared {
        let written = self.record(
            &session.id,
            call.state(),
            call.tool(),
            call.arguments_digest(),
            Outcome::Admit,
        );
        if written.is_err() {
            return Prepared::Denied(Deny::InternalDeny);
        }
        session.entered_ms = now;
        session.current = to.clone();
        let visits = session.visits.entry(to.clone()).or_insert(0);
        *visits = visits.saturating_add(1);
        Prepared::Admitted(Ready {
            session: session.id.clone(),
            call: call.clone(),
        })
    }

    /// Record a decision whose answer is already settled.
    ///
    /// A refusal or a denial stands whether or not its line could be written, so the write's error is
    /// dropped here rather than turned into a different answer for the worker. The two paths where it
    /// matters — the admit line and the completion — go through [`Monitor::record`] and deny on failure.
    fn note(&self, session: &str, state: &str, tool: &str, call: &str, outcome: Outcome) {
        let _ = self.record(session, state, tool, call, outcome);
    }

    fn record(
        &self,
        session: &str,
        state: &str,
        tool: &str,
        call: &str,
        outcome: Outcome,
    ) -> Result<(), Deny> {
        let mut audit = self.audit.lock().map_err(|_| Deny::InternalDeny)?;
        audit.append(session, state, tool, call, outcome)
    }

    /// The decision store no longer holds its invariant. Nothing is admitted and the deny is recorded if the
    /// log is still writable.
    fn poisoned(&self) -> Prepared {
        self.note(ABSENT, ABSENT, ABSENT, ABSENT, Outcome::Denied(Deny::InternalDeny));
        Prepared::Denied(Deny::InternalDeny)
    }
}
