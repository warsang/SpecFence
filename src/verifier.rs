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

mod pattern;

pub use pattern::{Guard, GuardError};

use crate::spec::{self, State, Taint, Transition, ValidatedTable};
use std::collections::{HashMap, VecDeque};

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
            } => match subject {
                Some(state) => format!(
                    "state {state} exceeds the compiled {cap} cap: {actual} against {limit}"
                ),
                None => format!("the chart exceeds the compiled {cap} cap: {actual} against {limit}"),
            },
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
    /// A state whose taint is [`Taint::Approval`]: a person decides before the sink runs.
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
        let refused = spec::SpecError::MissingEntry(table.entry().to_string());
        return Err(vec![Rejection::RefusedTable {
            code: refused.code(),
            detail: format!(
                "entry state {} is not declared, which the schema refuses before this module sees it",
                table.entry()
            ),
        }]);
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

    let terminals: Vec<usize> = graph
        .states
        .iter()
        .enumerate()
        .filter(|(_, state)| state.terminal())
        .map(|(position, _)| position)
        .collect();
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

    let unreachable = graph
        .states
        .iter()
        .enumerate()
        .filter(|(position, _)| !walk.reached(*position))
        .map(|(_, state)| state.id().to_string())
        .collect();
    Ok(Report {
        entry: table.entry().to_string(),
        depth,
        terminals: terminals.len(),
        unreachable,
        mediated: graph.mediated(&guards),
        loops: loops.unwrap_or_default(),
    })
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
            cap: "visit_budget",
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
        .map(|transition| match transition.guard() {
            None => None,
            Some(pattern) => match Guard::compile(pattern) {
                Ok(guard) => Some(guard),
                Err(reason) => {
                    rejections.push(Rejection::GuardRefused {
                        from: transition.from_state().to_string(),
                        tool: transition.tool().to_string(),
                        reason,
                    });
                    None
                }
            },
        })
        .collect()
}

#[derive(Debug, Clone, Copy)]
struct Edge {
    to: usize,
}

struct Graph<'a> {
    states: &'a [State],
    transcript: &'a [Transition],
    index: HashMap<&'a str, usize>,
    edges: Vec<Edge>,
    out: Vec<Vec<usize>>,
    incoming: Vec<Vec<usize>>,
}

impl<'a> Graph<'a> {
    fn build(table: &'a ValidatedTable) -> Result<Graph<'a>, Rejection> {
        let states = table.states();
        let transcript = table.transitions();
        let index: HashMap<&str, usize> = states
            .iter()
            .enumerate()
            .map(|(position, state)| (state.id(), position))
            .collect();
        let mut edges = Vec::with_capacity(transcript.len());
        let mut out = vec![Vec::new(); states.len()];
        let mut incoming = vec![Vec::new(); states.len()];
        // `ValidatedTable` refuses a transition that names an undeclared state, so this branch is
        // unreachable for a table that came through `spec::parse`. It is a refusal rather than a
        // `continue` because dropping the edge would make this verifier accept a chart it should
        // refuse, and a refusal is the direction this module is allowed to be wrong in.
        for (position, transition) in transcript.iter().enumerate() {
            let (Some(&from), Some(&to)) = (
                index.get(transition.from_state()),
                index.get(transition.to_state()),
            ) else {
                let named = if index.contains_key(transition.from_state()) {
                    transition.to_state()
                } else {
                    transition.from_state()
                };
                let refused = spec::SpecError::UnknownState(named.to_string());
                return Err(Rejection::RefusedTable {
                    code: refused.code(),
                    detail: format!("a transition names an undeclared state: {named}"),
                });
            };
            edges.push(Edge { to });
            out[from].push(position);
            incoming[to].push(from);
        }
        Ok(Graph {
            states,
            transcript,
            index,
            edges,
            out,
            incoming,
        })
    }

    fn position(&self, state: &str) -> Option<usize> {
        self.index.get(state).copied()
    }

    fn ids(&self, states: &[usize]) -> Vec<String> {
        states
            .iter()
            .map(|&state| self.states[state].id().to_string())
            .collect()
    }

    fn edges_from(&self, state: usize) -> impl Iterator<Item = usize> + '_ {
        self.out[state].iter().copied()
    }

    fn walk(&self, from: usize) -> Walk {
        let mut distance = vec![usize::MAX; self.states.len()];
        let mut parent: Vec<Option<usize>> = vec![None; self.states.len()];
        distance[from] = 0;
        let mut queue = VecDeque::from([from]);
        while let Some(state) = queue.pop_front() {
            for position in self.edges_from(state) {
                let next = self.edges[position].to;
                if distance[next] != usize::MAX {
                    continue;
                }
                distance[next] = distance[state] + 1;
                parent[next] = Some(state);
                queue.push_back(next);
            }
        }
        Walk { distance, parent }
    }

    /// Everything that can reach one of `roots`, walking transitions backwards. This is the whole
    /// of "must reach a terminal" and, with different roots, the witness for a stranded state.
    fn reverse_reach(&self, roots: &[usize]) -> Vec<bool> {
        let mut seen = vec![false; self.states.len()];
        let mut queue = VecDeque::new();
        for &root in roots {
            if !seen[root] {
                seen[root] = true;
                queue.push_back(root);
            }
        }
        while let Some(state) = queue.pop_front() {
            for &previous in &self.incoming[state] {
                if !seen[previous] {
                    seen[previous] = true;
                    queue.push_back(previous);
                }
            }
        }
        seen
    }

    /// Kosaraju in two iterative passes. A cycle is what a strongly connected component of size two
    /// or more is, plus a state that transitions to itself; nothing here recurses, so a chart with a
    /// thousand states cannot exhaust the stack of the component that gates it.
    fn components(&self) -> Components {
        let count = self.states.len();
        let mut visited = vec![false; count];
        let mut order = Vec::with_capacity(count);
        for root in 0..count {
            if visited[root] {
                continue;
            }
            let mut stack = vec![(root, false)];
            while let Some((state, exiting)) = stack.pop() {
                if exiting {
                    order.push(state);
                    continue;
                }
                if visited[state] {
                    continue;
                }
                visited[state] = true;
                stack.push((state, true));
                for position in self.edges_from(state) {
                    let next = self.edges[position].to;
                    if !visited[next] {
                        stack.push((next, false));
                    }
                }
            }
        }
        let mut of = vec![usize::MAX; count];
        let mut members: Vec<Vec<usize>> = Vec::new();
        for &root in order.iter().rev() {
            if of[root] != usize::MAX {
                continue;
            }
            let component = members.len();
            let mut group = Vec::new();
            let mut stack = vec![root];
            of[root] = component;
            while let Some(state) = stack.pop() {
                group.push(state);
                for &previous in &self.incoming[state] {
                    if of[previous] == usize::MAX {
                        of[previous] = component;
                        stack.push(previous);
                    }
                }
            }
            group.sort_unstable();
            members.push(group);
        }
        let cyclic = members
            .iter()
            .map(|group| group.len() > 1 || self.has_self_loop(group[0]))
            .collect();
        Components { of, members, cyclic }
    }

    fn has_self_loop(&self, state: usize) -> bool {
        self.edges_from(state)
            .any(|position| self.edges[position].to == state)
    }

    /// Issue #11's three shapes: a state with no successor, a cycle that cannot exit, and a state
    /// that only drains into one of those. The last is what makes the check complete rather than a
    /// scan for leaves.
    fn stranding(
        &self,
        walk: &Walk,
        reaches_terminal: &[bool],
        components: &Components,
    ) -> Vec<Rejection> {
        let stranded = |position: usize| -> bool {
            !self.states[position].terminal() && !reaches_terminal[position]
        };
        let roots: Vec<usize> = self
            .states
            .iter()
            .enumerate()
            .filter(|(position, _)| {
                stranded(*position)
                    && (self.out[*position].is_empty()
                        || components.cyclic[components.of[*position]])
            })
            .map(|(position, _)| position)
            .collect();
        let drain = self.drain(&roots);
        let mut rejections = Vec::new();
        for (position, state) in self.states.iter().enumerate() {
            if !stranded(position) {
                continue;
            }
            if self.out[position].is_empty() {
                rejections.push(Rejection::DeadEnd {
                    state: state.id().to_string(),
                    path: walk.chain(self, position),
                });
                continue;
            }
            let component = components.of[position];
            if components.cyclic[component] {
                let group = &components.members[component];
                if group[0] == position {
                    rejections.push(Rejection::TrapCycle {
                        state: state.id().to_string(),
                        states: self.ids(group),
                        path: walk.chain(self, position),
                    });
                }
                continue;
            }
            let mut chain = walk.chain_states(position);
            chain.extend(self.drain_states(position, &drain).into_iter().skip(1));
            rejections.push(Rejection::Stranded {
                state: state.id().to_string(),
                path: self.ids(&chain),
            });
        }
        rejections
    }

    /// One reverse pass giving every state that drains into a root the next state on that way, so
    /// the witness for a stranded state costs one pointer per state rather than a search per state.
    fn drain(&self, roots: &[usize]) -> Vec<Option<usize>> {
        let mut next: Vec<Option<usize>> = vec![None; self.states.len()];
        let mut seen = vec![false; self.states.len()];
        let mut queue = VecDeque::new();
        for &root in roots {
            if !seen[root] {
                seen[root] = true;
                queue.push_back(root);
            }
        }
        while let Some(state) = queue.pop_front() {
            for &previous in &self.incoming[state] {
                if seen[previous] {
                    continue;
                }
                seen[previous] = true;
                next[previous] = Some(state);
                queue.push_back(previous);
            }
        }
        next
    }

    fn drain_states(&self, state: usize, next: &[Option<usize>]) -> Vec<usize> {
        let mut chain = vec![state];
        let mut cursor = state;
        while let Some(step) = next[cursor] {
            cursor = step;
            chain.push(cursor);
        }
        chain
    }

    /// `NoExfilAfterUntrustedRead` as reachability. Every approval state is deleted, every
    /// transition whose guard names its whole argument set is deleted, and a sink left reachable
    /// from a source is the violation. Entry reachability is deliberately not consulted: the monitor
    /// executes whatever the table holds, so a path that exists is a path worth refusing.
    fn exfiltration(&self, guards: &[Option<Guard>]) -> Vec<Rejection> {
        let blocked: Vec<bool> = guards
            .iter()
            .map(|guard| guard.as_ref().is_some_and(Guard::is_literal_set))
            .collect();
        let mut rejections = Vec::new();
        for (source, state) in self.states.iter().enumerate() {
            if state.taint() != Taint::Source {
                continue;
            }
            let mut parent: Vec<Option<usize>> = vec![None; self.states.len()];
            let mut seen = vec![false; self.states.len()];
            seen[source] = true;
            let mut queue = VecDeque::from([source]);
            let mut found = None;
            while let Some(current) = queue.pop_front() {
                if self.states[current].taint() == Taint::Sink {
                    found = Some(current);
                    break;
                }
                for position in self.edges_from(current) {
                    if blocked[position] {
                        continue;
                    }
                    let next = self.edges[position].to;
                    if self.states[next].taint() == Taint::Approval || seen[next] {
                        continue;
                    }
                    seen[next] = true;
                    parent[next] = Some(current);
                    queue.push_back(next);
                }
            }
            let Some(sink) = found else {
                continue;
            };
            rejections.push(Rejection::Exfiltration {
                source: state.id().to_string(),
                sink: self.states[sink].id().to_string(),
                path: self.ids(&chain_to(&parent, sink)),
            });
        }
        rejections
    }

    fn mediated(&self, guards: &[Option<Guard>]) -> Vec<Mediator> {
        let mut mediated = Vec::new();
        for (position, transition) in self.transcript.iter().enumerate() {
            if guards[position]
                .as_ref()
                .is_some_and(Guard::is_literal_set)
            {
                mediated.push(Mediator::Literal {
                    from: transition.from_state().to_string(),
                    to: transition.to_state().to_string(),
                });
            }
        }
        for state in self.states {
            if state.taint() == Taint::Approval {
                mediated.push(Mediator::Approval {
                    state: state.id().to_string(),
                });
            }
        }
        mediated
    }

    /// The liveness half of the caps. A cycle can run at most as many times as the smallest budget
    /// on it, so the work it authorises is that count times its size; a chart that authorises more
    /// than a session may spend is refused before it runs rather than discovered by the monitor.
    fn loops(
        &self,
        walk: &Walk,
        components: &Components,
    ) -> Result<Vec<LoopBound>, Vec<Rejection>> {
        let mut bounds = Vec::new();
        let mut rejections = Vec::new();
        for (component, group) in components.members.iter().enumerate() {
            if !components.cyclic[component] {
                continue;
            }
            if !group.iter().any(|&state| !self.states[state].terminal()) {
                continue;
            }
            if !group.iter().any(|&state| walk.reached(state)) {
                continue;
            }
            let traversals = group
                .iter()
                .map(|&state| self.states[state].visit_budget())
                .min()
                .unwrap_or(0);
            let authorised = u64::from(traversals) * group.len() as u64;
            if authorised > MAX_TOTAL_CALLS {
                rejections.push(Rejection::UnboundedLoop {
                    states: self.ids(group),
                    authorised,
                    limit: MAX_TOTAL_CALLS,
                });
                continue;
            }
            bounds.push(LoopBound {
                states: self.ids(group),
                traversals,
                authorised,
            });
        }
        if rejections.is_empty() {
            Ok(bounds)
        } else {
            Err(rejections)
        }
    }
}

fn chain_to(parent: &[Option<usize>], state: usize) -> Vec<usize> {
    let mut chain = vec![state];
    let mut cursor = state;
    while let Some(previous) = parent[cursor] {
        cursor = previous;
        chain.push(cursor);
    }
    chain.reverse();
    chain
}

struct Walk {
    distance: Vec<usize>,
    parent: Vec<Option<usize>>,
}

impl Walk {
    fn reached(&self, state: usize) -> bool {
        self.distance[state] != usize::MAX
    }

    fn depth(&self) -> usize {
        self.distance
            .iter()
            .copied()
            .filter(|distance| *distance != usize::MAX)
            .max()
            .unwrap_or(0)
    }

    fn chain_states(&self, state: usize) -> Vec<usize> {
        if !self.reached(state) {
            return Vec::new();
        }
        let mut chain = vec![state];
        let mut cursor = state;
        while let Some(previous) = self.parent[cursor] {
            cursor = previous;
            chain.push(cursor);
        }
        chain.reverse();
        chain
    }

    fn chain(&self, graph: &Graph<'_>, state: usize) -> Vec<String> {
        graph.ids(&self.chain_states(state))
    }
}

struct Components {
    of: Vec<usize>,
    members: Vec<Vec<usize>>,
    cyclic: Vec<bool>,
}

/// What the monitor must do with a call: take one transition, or refuse the call with one static
/// code. There is no third arm, because a fallthrough is the failure this resolves.
#[derive(Debug, Clone, Copy)]
pub enum Resolution<'a> {
    Allow(&'a Transition),
    Deny { code: &'static str },
}

impl Resolution<'_> {
    /// The code a denial carries, or `None` when the call is allowed.
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Resolution::Allow(_) => None,
            Resolution::Deny { code } => Some(code),
        }
    }
}

/// The one successor for a `(state, tool)` pair, chosen by priority and then by guard.
///
/// Priority order is total because the table refuses a second row for one
/// `(from, tool, priority)`: an explicit priority outranks an absent one, and the larger number
/// outranks the smaller. Ties are therefore unrepresentable, which is what makes repeated
/// verification of one table select the same successor every time.
///
/// A pair with no row, or with no guard that matches the argument, is `TRANSITION_DENIED`: a denial
/// and not a gap, because the tool is simply not enabled in that state.
pub fn resolve<'a>(
    table: &'a ValidatedTable,
    state: &str,
    tool: &str,
    argument: &str,
) -> Resolution<'a> {
    if !table.states().iter().any(|candidate| candidate.id() == state) {
        return Resolution::Deny {
            code: UNKNOWN_STATE,
        };
    }
    let mut candidates: Vec<&Transition> = table
        .transitions()
        .iter()
        .filter(|transition| transition.from_state() == state && transition.tool() == tool)
        .collect();
    candidates.sort_by_key(|transition| std::cmp::Reverse(rank(transition.priority())));
    for transition in candidates {
        let Some(pattern) = transition.guard() else {
            return Resolution::Allow(transition);
        };
        match Guard::compile(pattern) {
            Ok(guard) => match guard.matches(argument) {
                Ok(true) => return Resolution::Allow(transition),
                Ok(false) => continue,
                Err(error) => return Resolution::Deny { code: error.code() },
            },
            Err(error) => return Resolution::Deny { code: error.code() },
        }
    }
    Resolution::Deny {
        code: TRANSITION_DENIED,
    }
}

fn rank(priority: Option<u32>) -> u64 {
    priority.map_or(0, |value| u64::from(value) + 1)
}

/// The visit ledger the monitor keeps: one budget per state and one for the session.
///
/// The verifier proves the bound statically; this is the same bound made executable, so a test can
/// drive a cycle past it and see the halt instead of taking the proof on trust. Issue #17 wires it
/// into the monitor; nothing here decides anything the table did not.
pub struct Ledger<'a> {
    table: &'a ValidatedTable,
    remaining: Vec<u32>,
    session: u64,
}

impl<'a> Ledger<'a> {
    pub fn new(table: &'a ValidatedTable) -> Ledger<'a> {
        Ledger {
            table,
            remaining: table
                .states()
                .iter()
                .map(|state| state.visit_budget())
                .collect(),
            session: MAX_TOTAL_CALLS,
        }
    }

    /// Charge one visit of `state`, or refuse the call with [`BUDGET_EXHAUSTED`] or
    /// [`SESSION_EXHAUSTED`].
    pub fn enter(&mut self, state: &str) -> Result<(), &'static str> {
        let Some(position) = self
            .table
            .states()
            .iter()
            .position(|candidate| candidate.id() == state)
        else {
            return Err(UNKNOWN_STATE);
        };
        if self.remaining[position] == 0 {
            return Err(BUDGET_EXHAUSTED);
        }
        if self.session == 0 {
            return Err(SESSION_EXHAUSTED);
        }
        self.remaining[position] -= 1;
        self.session -= 1;
        Ok(())
    }

    /// The calls the session has left.
    pub fn remaining(&self) -> u64 {
        self.session
    }
}
