//! The shadow pass: sampled out-of-band re-verification of a decision the fast path already made.
//!
//! A session is decided by the in-process verifier, which has to answer before the worker runs and
//! therefore cannot afford an exhaustive check. The shadow pass runs beside that decision instead of
//! inside it: it re-checks a sampled fraction of sessions, compares the second answer with the one the
//! session already acted on, and reports a disagreement as an alarm.
//!
//! Three boundaries this module keeps, because each is a way the compensating control could quietly stop
//! compensating:
//!
//! - **It never returns a decision.** [`ShadowPass::observe`] returns an [`Alarm`] or nothing. A slower
//!   second opinion does not overwrite the verdict a session already acted on; the alarm is how a
//!   disagreement reaches an operator, and the quarantine is how the affected session is taken out of
//!   service. The pass is not a gate, which is what lets it run after the fact.
//! - **The sampling fraction is a compiled per-deployment setting.** [`ShadowConfig`] has no `Deserialize`
//!   impl and no public field, so no plan, chart or catalog document can produce one or edit one. A rate a
//!   planner could write is a rate a planner could set to zero.
//! - **The re-check is a boundary, not an implementation.** Rendering the table to TLA+ and checking it is
//!   [`Recheck`], which a deployment supplies; this module owns what happens to the answer. A re-check that
//!   cannot run is an alarm of its own rather than agreement, because a checker that is absent should not
//!   read as a session that passed.

use crate::spec::{table_hash, ValidatedTable};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fmt;

/// The domain tag the sampling hash is opened with, so a session id sampled here and the same bytes hashed
/// for another purpose cannot land in the same bucket.
const SAMPLE_TAG: &[u8] = b"specfence.shadow.sample.v1\0";

/// The documented default sampling fraction: one session in a thousand.
///
/// It is a policy default rather than a measured optimum. A deployment that has measured its own session
/// rate, its re-check latency and the time it takes to notice a bad table sets this to its own value; what
/// it must not do is ship with no value, because then the one control that can catch a bad table is the one
/// nobody turned on.
pub const DEFAULT_ONE_IN: u32 = 1000;

/// The two-valued outcome of a session decision, as the fast path and the re-check both produce it.
///
/// It is a decision, not a verdict: [`crate::catalog::Verdict`] is the label a catalog gives one tool, and
/// collapsing the two words would make a session's outcome and a tool's label the same fact.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Decision {
    /// Serialised as `allow`, the word the alarm line and the offline record both use.
    #[serde(rename = "allow")]
    Allow,
    /// Serialised as `deny`, for the same reason.
    #[serde(rename = "deny")]
    Deny,
}

impl fmt::Display for Decision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Decision::Allow => "allow",
            Decision::Deny => "deny",
        })
    }
}

/// The fraction of sessions the shadow pass re-checks, written as "one in `n`".
///
/// It is an integer ratio rather than a fraction of one: a rate is compared, stored and reported, and a
/// float would carry a NaN and a rounding error into a control that decides whether a security check runs.
/// Zero is refused rather than read as "off", because off is [`Mode::Off`] and a rate that silently checks
/// nothing is how a compensating control disappears without anyone deleting it.
///
/// ```
/// let rate = specfence::shadow::SampleRate::new(4).expect("four is a rate");
/// assert_eq!(rate.one_in(), 4);
/// assert_eq!(specfence::shadow::SampleRate::new(0), None);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SampleRate {
    one_in: u32,
}

impl SampleRate {
    /// One session in `one_in`, or `None` when `one_in` is zero.
    pub fn new(one_in: u32) -> Option<SampleRate> {
        if one_in == 0 {
            return None;
        }
        Some(SampleRate { one_in })
    }

    /// The documented default, one in [`DEFAULT_ONE_IN`].
    pub const DEFAULT: SampleRate = SampleRate {
        one_in: DEFAULT_ONE_IN,
    };

    /// The denominator: one session in this many is re-checked.
    pub fn one_in(&self) -> u32 {
        self.one_in
    }

    /// Whether this session falls in the sample.
    ///
    /// The bucket is a hash of the session id, not a counter over arrivals. A counter makes the checked
    /// session a function of arrival order, so a caller that can delay or replay a request chooses which
    /// session is checked, and the session it wants unchecked is the one it sends on its own.
    pub fn samples(&self, session: &str) -> bool {
        bucket(session).is_multiple_of(u64::from(self.one_in))
    }
}

/// The sampling bucket of a session: the first eight bytes of a domain-separated digest, most significant
/// byte first, so the value is a function of the id alone and is the same in every process and on every
/// machine. No random source is involved, which is why the same session is sampled by a shed and by the
/// replays of that shed's alarms.
fn bucket(session: &str) -> u64 {
    let mut hasher = Sha256::new();
    hasher.update(SAMPLE_TAG);
    hasher.update(session.as_bytes());
    hasher
        .finalize()
        .iter()
        .take(8)
        .fold(0u64, |value, byte| (value << 8) | u64::from(*byte))
}

/// How often the shadow pass re-checks, chosen per deployment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Nothing is re-checked. The sampling decision is a match arm, so the session path pays no hash and
    /// no render; a deployment that cannot afford the pass turns it here rather than at a rate near zero.
    Off,
    /// The sessions whose bucket falls in `rate` are re-checked, after the decision they were given.
    Sampled(SampleRate),
    /// Every session is re-checked. A deployment that will pay the latency chooses this. The pass has no
    /// clock and no handle on its caller, so it cannot tell whether the caller actually waited.
    Strict,
}

/// The compiled per-deployment setting the pass samples by.
///
/// It is not a document. There is no `Deserialize` impl, so a rate cannot arrive in a plan, a chart, a
/// catalog or a lock file, and no field is public, so one cannot be built by a struct literal either:
///
/// ```compile_fail
/// let document = "{\"mode\": \"strict\"}";
/// let config: specfence::shadow::ShadowConfig = serde_json::from_str(document).unwrap();
/// ```
///
/// ```compile_fail
/// let config = specfence::shadow::ShadowConfig {
///     mode: specfence::shadow::Mode::Strict,
/// };
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShadowConfig {
    mode: Mode,
}

impl ShadowConfig {
    /// One session in [`DEFAULT_ONE_IN`], sampled after its decision.
    ///
    /// The default lives on this one type rather than at the call sites, so a deployment that never read
    /// the setting still gets a control, and a deployment that changes it changes it in one place.
    pub const DEFAULT: ShadowConfig = ShadowConfig {
        mode: Mode::Sampled(SampleRate::DEFAULT),
    };

    pub const fn off() -> ShadowConfig {
        ShadowConfig { mode: Mode::Off }
    }

    pub const fn sampled(rate: SampleRate) -> ShadowConfig {
        ShadowConfig {
            mode: Mode::Sampled(rate),
        }
    }

    pub const fn strict() -> ShadowConfig {
        ShadowConfig { mode: Mode::Strict }
    }

    pub const fn mode(&self) -> Mode {
        self.mode
    }

    /// Whether `session` is re-checked. In the off and sampled modes this comparison is the whole added
    /// work on the session path.
    pub fn samples(&self, session: &str) -> bool {
        match self.mode {
            Mode::Off => false,
            Mode::Sampled(rate) => rate.samples(session),
            Mode::Strict => true,
        }
    }
}

impl Default for ShadowConfig {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// One session, as the pass sees it after the fast path answered.
#[derive(Debug, Clone, Copy)]
pub struct SessionFacts<'a> {
    session: &'a str,
    table: &'a ValidatedTable,
    catalog_hash: &'a str,
    fast: Decision,
}

impl<'a> SessionFacts<'a> {
    /// The catalog hash is the one the session already resolved against, so it is handed in rather than
    /// recomputed: hashing the pin again on the session path is the latency this module exists not to add.
    /// The table hash is deliberately not handed in — the pass computes it from the table it re-checks, so
    /// the name in an alarm cannot come from a different table than the re-check saw.
    pub fn new(
        session: &'a str,
        table: &'a ValidatedTable,
        catalog_hash: &'a str,
        fast: Decision,
    ) -> SessionFacts<'a> {
        SessionFacts {
            session,
            table,
            catalog_hash,
            fast,
        }
    }

    pub fn session(&self) -> &str {
        self.session
    }

    pub fn table(&self) -> &ValidatedTable {
        self.table
    }

    pub fn catalog_hash(&self) -> &str {
        self.catalog_hash
    }

    /// The decision the session already acted on.
    pub fn fast(&self) -> Decision {
        self.fast
    }
}

/// What a re-check is given: the artifact to render, both names it must report, and the decision it is
/// being compared against.
#[derive(Debug, Clone, Copy)]
pub struct RecheckRequest<'a> {
    session: &'a str,
    table: &'a ValidatedTable,
    table_hash: &'a str,
    catalog_hash: &'a str,
    fast: Decision,
}

impl<'a> RecheckRequest<'a> {
    fn of(facts: &SessionFacts<'a>, table_hash: &'a str) -> RecheckRequest<'a> {
        RecheckRequest {
            session: facts.session,
            table: facts.table,
            table_hash,
            catalog_hash: facts.catalog_hash,
            fast: facts.fast,
        }
    }

    pub fn session(&self) -> &str {
        self.session
    }

    /// The table to render. It is the same bytes the fast path read, because it is the same value.
    pub fn table(&self) -> &ValidatedTable {
        self.table
    }

    pub fn table_hash(&self) -> &str {
        self.table_hash
    }

    pub fn catalog_hash(&self) -> &str {
        self.catalog_hash
    }

    pub fn fast(&self) -> Decision {
        self.fast
    }
}

/// The out-of-band re-verification: render the frozen table, check it, answer with its own decision.
///
/// The implementation lives with the renderer, not here, and it is expected to run in another process or
/// at least on another pass over the table; a re-check that reuses the fast path's own code proves that
/// code is self-consistent and nothing more.
pub trait Recheck {
    /// Why the re-check could not answer. It has to be reportable, because a failure to re-check is not a
    /// verdict and must not be read as one.
    type Failure: fmt::Display;

    /// # Errors
    ///
    /// [`Self::Failure`] when the implementation could not reach a decision. The pass reports that as an
    /// alarm of its own; returning a decision it did not reach would be the failure this boundary exists
    /// to prevent.
    fn recheck(&self, request: &RecheckRequest<'_>) -> Result<Decision, Self::Failure>;
}

/// Which of the two reportable states an alarm describes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum AlarmKind {
    /// Both paths answered and the answers differ. This is the state the pass exists to report.
    #[serde(rename = "disagreement")]
    Disagreement { fast: Decision, shadow: Decision },
    /// The re-check produced no verdict, so the two paths were never compared. It is an alarm rather than
    /// silence: a shadow pass whose checker stopped running looks exactly like a shadow pass that keeps
    /// agreeing with the fast path.
    #[serde(rename = "unavailable")]
    Unavailable { reason: String },
}

/// One thing an operator has to be told, with everything needed to reproduce it offline.
///
/// The record is the two decisions, the session, and the hashes of the table and the catalog the decision
/// was made under. Those four facts are enough to rebuild the same table, the same pin and the same
/// disagreement on a desk, which is what makes the alarm evidence rather than a notification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Alarm {
    session: String,
    table_hash: String,
    catalog_hash: String,
    kind: AlarmKind,
}

impl Alarm {
    /// The code a disagreement is reported with.
    pub const DISAGREEMENT: &'static str = "SHADOW_DISAGREEMENT";
    /// The code a re-check that produced no verdict is reported with.
    pub const UNAVAILABLE: &'static str = "SHADOW_RECHECK_UNAVAILABLE";

    /// The stable code, one owner per state, so a log filter and the test that checks it cannot drift.
    pub fn code(&self) -> &'static str {
        match self.kind {
            AlarmKind::Disagreement { .. } => Alarm::DISAGREEMENT,
            AlarmKind::Unavailable { .. } => Alarm::UNAVAILABLE,
        }
    }

    pub fn session(&self) -> &str {
        &self.session
    }

    /// The name of the table the disagreement was found in.
    pub fn table_hash(&self) -> &str {
        &self.table_hash
    }

    /// The name of the catalog the session was decided against.
    pub fn catalog_hash(&self) -> &str {
        &self.catalog_hash
    }

    pub fn kind(&self) -> &AlarmKind {
        &self.kind
    }

    /// Both decisions, fast path first, or `None` when the re-check produced none to compare.
    pub fn decisions(&self) -> Option<(Decision, Decision)> {
        match self.kind {
            AlarmKind::Disagreement { fast, shadow } => Some((fast, shadow)),
            AlarmKind::Unavailable { .. } => None,
        }
    }

    /// The one line an operator reads. A disagreement names both decisions, because "the shadow pass
    /// disagreed" without saying what it disagreed with is a report nobody can act on.
    pub fn describe(&self) -> String {
        match &self.kind {
            AlarmKind::Disagreement { fast, shadow } => format!(
                "{}: session {} was decided {fast} by the fast path and {shadow} by the re-check (table {}, catalog {})",
                Alarm::DISAGREEMENT, self.session, self.table_hash, self.catalog_hash
            ),
            AlarmKind::Unavailable { reason } => format!(
                "{}: the re-check for session {} produced no verdict: {reason} (table {}, catalog {})",
                Alarm::UNAVAILABLE, self.session, self.table_hash, self.catalog_hash
            ),
        }
    }
}

impl fmt::Display for Alarm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.describe())
    }
}

fn disagreement(facts: &SessionFacts<'_>, table_hash: &str, shadow: Decision) -> Alarm {
    Alarm {
        session: facts.session.to_string(),
        table_hash: table_hash.to_string(),
        catalog_hash: facts.catalog_hash.to_string(),
        kind: AlarmKind::Disagreement {
            fast: facts.fast,
            shadow,
        },
    }
}

fn unavailable(facts: &SessionFacts<'_>, table_hash: &str, reason: &str) -> Alarm {
    Alarm {
        session: facts.session.to_string(),
        table_hash: table_hash.to_string(),
        catalog_hash: facts.catalog_hash.to_string(),
        kind: AlarmKind::Unavailable {
            reason: reason.to_string(),
        },
    }
}

/// The sessions held out of service because a disagreement touched them.
///
/// Holding and releasing are the only two transitions and both are explicit. The set carries a session id
/// and nothing else, so releasing a session restores it rather than losing whatever the hold destroyed,
/// and nothing here expires a hold: a release is an operator's act, and the pass has no clock to age one
/// with. What a held session is not allowed to do is the monitor's decision, not this set's.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Quarantine {
    held: BTreeSet<String>,
}

impl Quarantine {
    pub fn new() -> Quarantine {
        Quarantine::default()
    }

    /// Hold `session`, returning whether the hold is new. Holding twice is neither an error nor a second
    /// quarantine.
    pub fn hold(&mut self, session: &str) -> bool {
        self.held.insert(session.to_string())
    }

    /// Release `session`, returning whether it was held. A caller can therefore tell a release that
    /// restored a session from one that named a session nobody had held.
    pub fn release(&mut self, session: &str) -> bool {
        self.held.remove(session)
    }

    pub fn holds(&self, session: &str) -> bool {
        self.held.contains(session)
    }

    pub fn len(&self) -> usize {
        self.held.len()
    }

    pub fn is_empty(&self) -> bool {
        self.held.is_empty()
    }

    /// The held sessions, in id order, for the operator who has to release them one at a time.
    pub fn sessions(&self) -> impl Iterator<Item = &str> {
        self.held.iter().map(String::as_str)
    }
}

/// One deployment's sampling setting, one re-check, and the holds and alarms the pass has raised.
///
/// A table that has disagreed once is re-checked on every later session, whatever the rate says. The
/// sampling fraction bounds the cost of finding a bad table; it does not bound the cost of having found
/// one. Until that first disagreement the set is empty, so a sampled session pays the sampler and the
/// escalation check is one `is_empty` call.
///
/// An off pass can never fill that set, because a disagreement needs a re-check and an off pass performs
/// none, so the set stays empty for the life of the process and `Mode::Off` really is a mode comparison
/// rather than a comparison plus a hash. That is a property of the type and not of the morning the
/// deployment was configured.
#[derive(Debug, Clone)]
pub struct ShadowPass<R> {
    config: ShadowConfig,
    recheck: R,
    quarantine: Quarantine,
    escalated: BTreeSet<String>,
    alarms: Vec<Alarm>,
}

impl<R: Recheck> ShadowPass<R> {
    pub fn new(config: ShadowConfig, recheck: R) -> ShadowPass<R> {
        ShadowPass {
            config,
            recheck,
            quarantine: Quarantine::new(),
            escalated: BTreeSet::new(),
            alarms: Vec::new(),
        }
    }

    pub fn config(&self) -> ShadowConfig {
        self.config
    }

    /// The re-check this pass was built with, so a deployment can inspect the implementation it chose
    /// rather than the pass's copy of it.
    pub fn recheck(&self) -> &R {
        &self.recheck
    }

    pub fn quarantine(&self) -> &Quarantine {
        &self.quarantine
    }

    /// Release a held session. It is the pass's only way out of quarantine, and it is reversible in one
    /// step: the hold carries no state beyond the id, so a released session is the session it was.
    pub fn release(&mut self, session: &str) -> bool {
        self.quarantine.release(session)
    }

    pub fn alarms(&self) -> &[Alarm] {
        &self.alarms
    }

    /// Take the alarms recorded so far and empty the list, so a deployment drains the record instead of
    /// growing it for the lifetime of the process.
    pub fn take_alarms(&mut self) -> Vec<Alarm> {
        std::mem::take(&mut self.alarms)
    }

    /// Re-check this session if it is in the sample, and return the alarm if there is one.
    ///
    /// `None` means the session was not re-checked. In the off and sampled modes that is the answer for
    /// almost every session, and the selection step returns before any hash is taken and before the
    /// re-check is called, so the added work on the session path is one mode comparison.
    pub fn observe(&mut self, facts: &SessionFacts<'_>) -> Option<Alarm> {
        let table_hash = self.select(facts)?;
        let alarm = self.compare(facts, &table_hash)?;
        self.hold(&alarm);
        self.alarms.push(alarm.clone());
        Some(alarm)
    }

    /// `Some(table hash)` when this session is re-checked. The hash is taken only for a session that will
    /// be checked, or while a disagreement is escalated.
    fn select(&self, facts: &SessionFacts<'_>) -> Option<String> {
        if self.config.samples(facts.session()) {
            return Some(table_hash(facts.table()));
        }
        if self.escalated.is_empty() {
            return None;
        }
        let hash = table_hash(facts.table());
        self.escalated.contains(&hash).then_some(hash)
    }

    fn compare(&self, facts: &SessionFacts<'_>, table_hash: &str) -> Option<Alarm> {
        let request = RecheckRequest::of(facts, table_hash);
        match self.recheck.recheck(&request) {
            Ok(shadow) if shadow == facts.fast => None,
            Ok(shadow) => Some(disagreement(facts, table_hash, shadow)),
            Err(failure) => Some(unavailable(facts, table_hash, &failure.to_string())),
        }
    }

    /// Quarantine and escalate on a disagreement. A re-check that could not run is not evidence against
    /// the session, so it alarms and holds nothing.
    fn hold(&mut self, alarm: &Alarm) {
        if !matches!(alarm.kind, AlarmKind::Disagreement { .. }) {
            return;
        }
        self.quarantine.hold(&alarm.session);
        self.escalated.insert(alarm.table_hash.clone());
    }
}
