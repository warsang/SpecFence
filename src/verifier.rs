//! Static verification of the frozen table, run before the monitor executes a byte of it.
//!
//! The table is untrusted input: the planner writes the plan, the compiler freezes it, and the
//! verifier is the gate between that artifact and a session. Five questions are answered here, all
//! of them by walking the graph that is already in the table, so the cost is linear in states plus
//! transitions and nothing in this module enumerates a path.
//!
//! - Every non-terminal state reaches a terminal state ([`Rejection::DeadEnd`],
//!   [`Rejection::TrapCycle`], [`Rejection::Stranded`]). Reverse reachability from the terminal set
//!   answers it in one pass; a cycle with no exit is reported separately from a plain dead end
//!   because the fixes differ.
//! - No sink is reachable from a source unless a mediator sits between them
//!   ([`Rejection::Exfiltration`]). This is `NoExfilAfterUntrustedRead` from
//!   `spec/model/SpecFence.tla`, `(node = "sink") => (~tainted \/ approved)`, as a reachability
//!   question: delete the mediator nodes and edges, then ask whether a sink survives from a source.
//!   The model has one mediator, the approval node; this table vocabulary has two, because a
//!   transition guard that names its whole argument set is a deterministic sanitiser and clears
//!   taint the way `tainted' = FALSE` would. A guard that does not qualify is not a mediator, and
//!   the same edge without it is a violation.
//! - The caps in this file bound the chart instead of the chart bounding itself
//!   ([`Rejection::CapExceeded`]). They are `const`s here: no table, plan or catalogue field can
//!   raise one, and the table schema rejects an unknown field rather than ignoring it.
//! - Every loop terminates ([`Rejection::UnboundedLoop`]). Finite per-state budgets already bound a
//!   cycle; the check is that the work a cycle authorises fits inside the session's total call cap.
//! - A guard is refused before it can run ([`Rejection::GuardRefused`]): a pattern outside the
//!   guard language, one that expands past the automaton cap, or one that accepts the empty
//!   argument. Matching itself is in [`pattern`], linear in the argument.
//!
//! What this cannot see is the real exfiltration channel: taint is tracked per state, so a chart
//! whose arguments are laundered inside an otherwise valid state passes. That gap is recorded
//! against this project rather than papered over here.

mod graph;
mod ledger;
mod pattern;
mod resolve;

pub use ledger::Ledger;
pub use pattern::{Guard, GuardError};
pub use resolve::{resolve, Resolution};

use crate::keys::VISIT_BUDGET;
use crate::spec::{self, Transition, ValidatedTable};
use graph::Graph;

/// The largest chart the verifier will look at. A chart is compiled per session, so this is also
/// the ceiling on the per-session verification cost.
pub const MAX_STATES: usize = 1024;

/// The deepest a session may go from its entry state, measured as the longest shortest path. A
/// cycle makes the naive "longest path" infinite, and a BFS distance is the number a session
/// actually pays.
pub const MAX_DEPTH: usize = 64;

/// The most visits one state may declare. `u32::MAX` reads as "no limit" and is refused by this
/// cap rather than honoured.
pub const MAX_VISIT_BUDGET: u32 = 64;

/// The most calls a chart may authorise in total. Straight-line work is bounded by
/// [`MAX_DEPTH`]; this is the bound a loop has to fit inside.
pub const MAX_TOTAL_CALLS: u64 = 512;

/// The most bytes of guard text. A guard is a hand-written predicate, not a program.
pub const MAX_GUARD_BYTES: usize = 256;

/// The most bytes of argument that will be matched. A longer argument is refused, never truncated:
/// truncating would match a prefix the tool never receives.
pub const MAX_ARGUMENT_BYTES: usize = 4096;

/// The most automaton states a guard may expand to, which is what bounds one matched byte.
pub const MAX_GUARD_STATES: usize = 1024;

/// The largest repetition count a guard may write, so `a{4000}` cannot expand the automaton.
pub const MAX_REPEAT: u32 = 64;

pub const CAP_EXCEEDED: &str = "CAP_EXCEEDED";
pub const DEAD_END: &str = "DEAD_END";
pub const TRAP_CYCLE: &str = "TRAP_CYCLE";
pub const STRANDED: &str = "STRANDED";
pub const EXFILTRATION: &str = "EXFILTRATION";
pub const UNBOUNDED_LOOP: &str = "UNBOUNDED_LOOP";
pub const UNKNOWN_STATE: &str = "UNKNOWN_STATE";
pub const TRANSITION_DENIED: &str = "TRANSITION_DENIED";
pub const BUDGET_EXHAUSTED: &str = "BUDGET_EXHAUSTED";
pub const SESSION_EXHAUSTED: &str = "SESSION_EXHAUSTED";

/// Every way a chart is refused, plus the table that never became a chart.
///
/// Each variant carries the witness a reader needs to act on it: the state that strands, the cycle
/// that traps, the path from a source to a sink. A rejection that only says "no" is a rejection the
/// author resolves by guessing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rejection {
    /// A cap in this module was exceeded. `cap` names it, `subject` is the state when the cap is
    /// per state rather than per chart.
    CapExceeded {
        cap: &'static str,
        limit: u64,
        actual: u64,
        subject: Option<String>,
    },
    /// [`spec::parse`] refused the table, so nothing was verified. The code is the table's own.
    RefusedTable { code: &'static str, detail: String },
    /// A transition's guard was refused at compile time.
    GuardRefused {
        from: String,
        tool: String,
        reason: GuardError,
    },
    /// A non-terminal state with no successor at all.
    DeadEnd { state: String, path: Vec<String> },
    /// A cycle that cannot exit to a terminal. `state` is the lowest id on it, so the named state
    /// does not depend on where the search started.
    TrapCycle {
        state: String,
        states: Vec<String>,
        path: Vec<String>,
    },
    /// A non-terminal state that drains into a dead end or a trapped cycle without being either.
    Stranded { state: String, path: Vec<String> },
    /// A sink reachable from a source with no mediator between them.
    Exfiltration {
        source: String,
        sink: String,
        path: Vec<String>,
    },
    /// A reachable cycle whose visit budgets authorise more work than a session may spend.
    UnboundedLoop {
        states: Vec<String>,
        authorised: u64,
        limit: u64,
    },
}

impl Rejection {
    pub fn code(&self) -> &'static str {
        match self {
            Rejection::CapExceeded { .. } => CAP_EXCEEDED,
            Rejection::RefusedTable { code, .. } => code,
            Rejection::GuardRefused { reason, .. } => reason.code(),
            Rejection::DeadEnd { .. } => DEAD_END,
            Rejection::TrapCycle { .. } => TRAP_CYCLE,
            Rejection::Stranded { .. } => STRANDED,
            Rejection::Exfiltration { .. } => EXFILTRATION,
            Rejection::UnboundedLoop { .. } => UNBOUNDED_LOOP,
        }
    }

    /// The sentence the code stands for.
    pub fn detail(&self) -> String {
        match self {
            Rejection::CapExceeded {
                cap,
                limit,
                actual,
                subject,
            } => describe_cap(cap, *limit, *actual, subject.as_deref()),
            Rejection::RefusedTable { detail, .. } => detail.clone(),
            Rejection::GuardRefused { from, tool, reason } => {
                format!("the guard on {from} calling {tool} is refused: {reason}")
            }
            Rejection::DeadEnd { state, path } => format!(
                "{state} has no successor, so a chart that reaches it can never finish; witness {}",
                joined(path)
            ),
            Rejection::TrapCycle {
                state,
                states,
                path,
            } => format!(
                "the cycle through {} cannot exit to a terminal; {} is on it and the witness is {}",
                states.join(", "),
                state,
                joined(path)
            ),
            Rejection::Stranded { state, path } => format!(
                "{state} can only reach a state that has no way to finish; witness {}",
                joined(path)
            ),
            Rejection::Exfiltration {
                source,
                sink,
                path,
            } => format!(
                "untrusted data read at {source} reaches {sink} with no approval or sanitiser between them; witness {}",
                joined(path)
            ),
            Rejection::UnboundedLoop {
                states,
                authorised,
                limit,
            } => format!(
                "the cycle through {} authorises {authorised} calls, over the {limit} call cap",
                states.join(", ")
            ),
        }
    }
}

/// The sentence a cap carries: the state it measured when the cap is per state, the chart when it
/// is not. Split out so the arm above stays one expression.
fn describe_cap(cap: &str, limit: u64, actual: u64, subject: Option<&str>) -> String {
    match subject {
        Some(state) => format!(
            "state {state} exceeds the compiled {cap} cap: {actual} against {limit}"
        ),
        None => format!("the chart exceeds the compiled {cap} cap: {actual} against {limit}"),
    }
}

fn joined(path: &[String]) -> String {
    if path.is_empty() {
        "unreachable from the entry state".to_string()
    } else {
        path.join(" -> ")
    }
}

impl std::fmt::Display for Rejection {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.detail())
    }
}

impl std::error::Error for Rejection {}

/// The edge the exfiltration check did not treat as untrusted flow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mediator {
    /// A state whose taint is [`Taint`](crate::spec::Taint::Approval): a person decides before the
    /// sink runs.
    Approval { state: String },
    /// A transition whose guard names its whole argument set, so the call carries a value the
    /// plan author wrote down rather than one the worker produced.
    Literal { from: String, to: String },
}

/// One cycle the verifier proved terminates, with the bound it proved it from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoopBound {
    states: Vec<String>,
    traversals: u32,
    authorised: u64,
}

impl LoopBound {
    /// The strongly connected component, in id order.
    pub fn states(&self) -> &[String] {
        &self.states
    }

    /// How many times the cycle may run: the smallest visit budget on it.
    pub fn traversals(&self) -> u32 {
        self.traversals
    }

    /// The calls the cycle may authorise, `traversals * states`.
    pub fn authorised(&self) -> u64 {
        self.authorised
    }
}

/// What an accepted chart proves, beyond "no rejection".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    entry: String,
    depth: usize,
    terminals: usize,
    unreachable: Vec<String>,
    mediated: Vec<Mediator>,
    loops: Vec<LoopBound>,
}

impl Report {
    pub fn entry(&self) -> &str {
        &self.entry
    }

    /// The longest shortest path from the entry state.
    pub fn depth(&self) -> usize {
        self.depth
    }

    pub fn terminals(&self) -> usize {
        self.terminals
    }

    /// States no path from the entry state reaches. Reported, never a rejection on its own: dead
    /// weight is a chart nobody read, which is a different defect from a chart that strands a worker.
    pub fn unreachable(&self) -> &[String] {
        &self.unreachable
    }

    /// Every mediator the exfiltration check found: the approval states, then the guard edges that
    /// name their whole argument set.
    pub fn mediated(&self) -> &[Mediator] {
        &self.mediated
    }

    /// Every cycle the chart can run, with the bound that stops it.
    pub fn loops(&self) -> &[LoopBound] {
        &self.loops
    }
}

/// Verify a table from JSON, so a chart that declares its own caps is refused by the schema before
/// anything is verified rather than quietly ignored.
pub fn verify_json(input: &str) -> Result<Report, Vec<Rejection>> {
    match spec::parse(input) {
        Ok(table) => verify(&table),
        Err(error) => Err(vec![Rejection::RefusedTable {
            code: error.code(),
            detail: error.to_string(),
        }]),
    }
}

/// Verify an already frozen table.
///
/// Caps and guards are checked first and stop the run, because they are the cheap questions and a
/// chart that fails one is not worth walking. The graph checks then collect everything they find,
/// so an author fixes one round rather than one rejection per run.
pub fn verify(table: &ValidatedTable) -> Result<Report, Vec<Rejection>> {
    let mut rejections = chart_caps(table);
    let guards = guards(table, &mut rejections);
    if !rejections.is_empty() {
        return Err(rejections);
    }

    let graph = match Graph::build(table) {
        Ok(graph) => graph,
        Err(rejection) => return Err(vec![rejection]),
    };
    let Some(entry) = graph.position(table.entry()) else {
        return Err(vec![missing_entry(table.entry())]);
    };
    let walk = graph.walk(entry);
    let depth = walk.depth();
    if depth > MAX_DEPTH {
        return Err(vec![Rejection::CapExceeded {
            cap: "depth",
            limit: MAX_DEPTH as u64,
            actual: depth as u64,
            subject: None,
        }]);
    }

    let terminals = graph.terminals();
    let reaches_terminal = graph.reverse_reach(&terminals);
    let components = graph.components();

    rejections.extend(graph.stranding(&walk, &reaches_terminal, &components));
    rejections.extend(graph.exfiltration(&guards));
    let loops = graph.loops(&walk, &components);
    if let Err(found) = loops.as_ref() {
        rejections.extend(found.iter().cloned());
    }
    if !rejections.is_empty() {
        return Err(rejections);
    }

    Ok(Report {
        entry: table.entry().to_string(),
        depth,
        terminals: terminals.len(),
        unreachable: graph.unreachable(&walk),
        mediated: graph.mediated(&guards),
        loops: loops.unwrap_or_default(),
    })
}

/// The refusal for an entry state the table never declared. The schema refuses this before the
/// verifier sees it; the arm exists because a chart without an entry has nothing to verify.
fn missing_entry(entry: &str) -> Rejection {
    let refused = spec::SpecError::MissingEntry(entry.to_string());
    Rejection::RefusedTable {
        code: refused.code(),
        detail: format!(
            "entry state {entry} is not declared, which the schema refuses before this module sees it"
        ),
    }
}

fn chart_caps(table: &ValidatedTable) -> Vec<Rejection> {
    if table.states().len() > MAX_STATES {
        return vec![Rejection::CapExceeded {
            cap: "states",
            limit: MAX_STATES as u64,
            actual: table.states().len() as u64,
            subject: None,
        }];
    }
    table
        .states()
        .iter()
        .filter(|state| u64::from(state.visit_budget()) > u64::from(MAX_VISIT_BUDGET))
        .map(|state| Rejection::CapExceeded {
            cap: VISIT_BUDGET,
            limit: u64::from(MAX_VISIT_BUDGET),
            actual: u64::from(state.visit_budget()),
            subject: Some(state.id().to_string()),
        })
        .collect()
}

/// Compile every guard once, aligned with the transitions, so a failed compile is a rejection
/// rather than a surprise at the first call that carries the guard.
fn guards(table: &ValidatedTable, rejections: &mut Vec<Rejection>) -> Vec<Option<Guard>> {
    table
        .transitions()
        .iter()
        .map(|transition| compile_guard(transition, rejections))
        .collect()
}

/// Compile one transition's guard, turning a refusal into a rejection rather than a surprise at the
/// first call that carries it.
fn compile_guard(transition: &Transition, rejections: &mut Vec<Rejection>) -> Option<Guard> {
    let pattern = transition.guard()?;
    match Guard::compile(pattern) {
        Ok(guard) => Some(guard),
        Err(reason) => {
            rejections.push(Rejection::GuardRefused {
                from: transition.from_state().to_string(),
                tool: transition.tool().to_string(),
                reason,
            });
            None
        }
    }
}
