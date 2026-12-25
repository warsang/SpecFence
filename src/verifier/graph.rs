//! The chart as a graph, and the four questions asked of it.
//!
//! Every check here is a walk over the graph the table already encodes, so the cost is linear in
//! states plus transitions and nothing enumerates a path: reachability, Kosaraju's components, a
//! reverse pass for witnesses, and one bounded search per source state.

use super::{Guard, LoopBound, Mediator, Rejection};
use crate::spec::{self, State, Taint, Transition, ValidatedTable};
use crate::verifier::MAX_TOTAL_CALLS;
use std::collections::{HashMap, VecDeque};

#[derive(Debug, Clone, Copy)]
struct Edge {
    to: usize,
}

pub(super) struct Graph<'a> {
    states: &'a [State],
    transcript: &'a [Transition],
    index: HashMap<&'a str, usize>,
    edges: Vec<Edge>,
    out: Vec<Vec<usize>>,
    incoming: Vec<Vec<usize>>,
}

impl<'a> Graph<'a> {
    pub(super) fn build(table: &'a ValidatedTable) -> Result<Graph<'a>, Rejection> {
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
                return Err(undeclared(transition, &index));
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

    pub(super) fn position(&self, state: &str) -> Option<usize> {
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

    /// Every terminal state, by position.
    pub(super) fn terminals(&self) -> Vec<usize> {
        self.states
            .iter()
            .enumerate()
            .filter(|(_, state)| state.terminal())
            .map(|(position, _)| position)
            .collect()
    }

    /// States no path from the entry state reaches. Reported, never a rejection on its own.
    pub(super) fn unreachable(&self, walk: &Walk) -> Vec<String> {
        self.states
            .iter()
            .enumerate()
            .filter(|(position, _)| !walk.reached(*position))
            .map(|(_, state)| state.id().to_string())
            .collect()
    }

    pub(super) fn walk(&self, from: usize) -> Walk {
        let mut distance = vec![usize::MAX; self.states.len()];
        let mut parent: Vec<Option<usize>> = vec![None; self.states.len()];
        distance[from] = 0;
        let mut queue = VecDeque::from([from]);
        while let Some(state) = queue.pop_front() {
            for position in self.edges_from(state) {
                let next = self.edges[position].to;
                self.relax(state, next, &mut distance, &mut parent, &mut queue);
            }
        }
        Walk { distance, parent }
    }

    /// Record the first time `next` is reached, which is its shortest distance from the entry.
    fn relax(
        &self,
        state: usize,
        next: usize,
        distance: &mut [usize],
        parent: &mut [Option<usize>],
        queue: &mut VecDeque<usize>,
    ) {
        if distance[next] != usize::MAX {
            return;
        }
        distance[next] = distance[state] + 1;
        parent[next] = Some(state);
        queue.push_back(next);
    }

    /// Everything that can reach one of `roots`, walking transitions backwards. This is the whole
    /// of "must reach a terminal" and, with different roots, the witness for a stranded state.
    pub(super) fn reverse_reach(&self, roots: &[usize]) -> Vec<bool> {
        self.reverse_pass(roots).0
    }

    /// One reverse pass from `roots`: which states reach a root, and for each the next state on the
    /// way out. Both answers come from one traversal because they are the same traversal: the first
    /// predecessor found is the shortest way out, which is the witness a stranded state needs.
    fn reverse_pass(&self, roots: &[usize]) -> (Vec<bool>, Vec<Option<usize>>) {
        let mut seen = vec![false; self.states.len()];
        let mut next: Vec<Option<usize>> = vec![None; self.states.len()];
        let mut queue = VecDeque::new();
        for &root in roots {
            if !seen[root] {
                seen[root] = true;
                queue.push_back(root);
            }
        }
        while let Some(state) = queue.pop_front() {
            self.fan_in(state, &mut seen, &mut next, &mut queue);
        }
        (seen, next)
    }

    /// One state's incoming edges: every unvisited predecessor is queued, and the pointer records
    /// the state it was reached from.
    fn fan_in(
        &self,
        state: usize,
        seen: &mut [bool],
        next: &mut [Option<usize>],
        queue: &mut VecDeque<usize>,
    ) {
        for &previous in &self.incoming[state] {
            if seen[previous] {
                continue;
            }
            seen[previous] = true;
            next[previous] = Some(state);
            queue.push_back(previous);
        }
    }

    /// Kosaraju in two iterative passes. A cycle is what a strongly connected component of size two
    /// or more is, plus a state that transitions to itself; nothing here recurses, so a chart with a
    /// thousand states cannot exhaust the stack of the component that gates it.
    pub(super) fn components(&self) -> Components {
        let count = self.states.len();
        let mut visited = vec![false; count];
        let mut order = Vec::with_capacity(count);
        for root in 0..count {
            if !visited[root] {
                self.finish_order(root, &mut visited, &mut order);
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
            self.collect_component(root, component, &mut of, &mut group);
            group.sort_unstable();
            members.push(group);
        }
        let cyclic = members
            .iter()
            .map(|group| group.len() > 1 || self.has_self_loop(group[0]))
            .collect();
        Components { of, members, cyclic }
    }

    /// One depth-first pass over the outgoing edges, recording each state the second time it is
    /// seen. The stack carries the `exiting` flag rather than recursing, so a deep chart costs heap
    /// rather than the caller's stack.
    fn finish_order(&self, root: usize, visited: &mut [bool], order: &mut Vec<usize>) {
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
            self.push_successors(state, visited, &mut stack);
        }
    }

    /// Queue every unvisited successor, so the pass above reaches it next.
    fn push_successors(&self, state: usize, visited: &[bool], stack: &mut Vec<(usize, bool)>) {
        for position in self.edges_from(state) {
            let next = self.edges[position].to;
            if !visited[next] {
                stack.push((next, false));
            }
        }
    }

    /// One component: every state that reaches `root` backwards, which is what Kosaraju's second
    /// pass over the reversed finishing order collects.
    fn collect_component(
        &self,
        root: usize,
        component: usize,
        of: &mut [usize],
        group: &mut Vec<usize>,
    ) {
        let mut stack = vec![root];
        of[root] = component;
        while let Some(state) = stack.pop() {
            group.push(state);
            self.pull_predecessors(state, component, of, &mut stack);
        }
    }

    /// Claim every predecessor that no component owns yet.
    fn pull_predecessors(
        &self,
        state: usize,
        component: usize,
        of: &mut [usize],
        stack: &mut Vec<usize>,
    ) {
        for &previous in &self.incoming[state] {
            if of[previous] != usize::MAX {
                continue;
            }
            of[previous] = component;
            stack.push(previous);
        }
    }

    fn has_self_loop(&self, state: usize) -> bool {
        self.edges_from(state)
            .any(|position| self.edges[position].to == state)
    }

    /// Issue #11's three shapes: a state with no successor, a cycle that cannot exit, and a state
    /// that only drains into one of those. The last is what makes the check complete rather than a
    /// scan for leaves.
    pub(super) fn stranding(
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
        let drain = self.reverse_pass(&roots).1;
        let mut rejections = Vec::new();
        for position in 0..self.states.len() {
            if stranded(position) {
                rejections.extend(self.stranded_rejection(position, walk, components, &drain));
            }
        }
        rejections
    }

    /// The one rejection a stranded state earns, or `None` when another state on its component is
    /// the one that reports it.
    fn stranded_rejection(
        &self,
        position: usize,
        walk: &Walk,
        components: &Components,
        drain: &[Option<usize>],
    ) -> Option<Rejection> {
        if self.out[position].is_empty() {
            return Some(self.dead_end(position, walk));
        }
        let component = components.of[position];
        if !components.cyclic[component] {
            return Some(self.drained(position, drain, walk));
        }
        let group = &components.members[component];
        if group[0] != position {
            return None;
        }
        Some(self.trap_cycle(position, group, walk))
    }

    /// A non-terminal state with no successor at all.
    fn dead_end(&self, position: usize, walk: &Walk) -> Rejection {
        Rejection::DeadEnd {
            state: self.states[position].id().to_string(),
            path: walk.chain(self, position),
        }
    }

    /// A cycle that cannot exit to a terminal. `position` is the lowest id on it, so the named state
    /// does not depend on where the search started.
    fn trap_cycle(&self, position: usize, group: &[usize], walk: &Walk) -> Rejection {
        Rejection::TrapCycle {
            state: self.states[position].id().to_string(),
            states: self.ids(group),
            path: walk.chain(self, position),
        }
    }

    /// A state that only drains into one of the two above.
    fn drained(&self, position: usize, drain: &[Option<usize>], walk: &Walk) -> Rejection {
        let mut chain = walk.chain_states(position);
        chain.extend(self.drain_states(position, drain).into_iter().skip(1));
        Rejection::Stranded {
            state: self.states[position].id().to_string(),
            path: self.ids(&chain),
        }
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
    pub(super) fn exfiltration(&self, guards: &[Option<Guard>]) -> Vec<Rejection> {
        let blocked: Vec<bool> = guards
            .iter()
            .map(|guard| guard.as_ref().is_some_and(Guard::is_literal_set))
            .collect();
        let mut rejections = Vec::new();
        for (source, state) in self.states.iter().enumerate() {
            if state.taint() != Taint::Source {
                continue;
            }
            let Some((sink, path)) = self.leak(source, &blocked) else {
                continue;
            };
            rejections.push(self.exfiltration_witness(state, sink, &path));
        }
        rejections
    }

    /// The first sink reachable from `source` once the mediators are deleted, with the path that
    /// reached it. Breadth-first, so the witness is the shortest one and the report is readable.
    fn leak(&self, source: usize, blocked: &[bool]) -> Option<(usize, Vec<usize>)> {
        let mut parent: Vec<Option<usize>> = vec![None; self.states.len()];
        let mut seen = vec![false; self.states.len()];
        seen[source] = true;
        let mut queue = VecDeque::from([source]);
        while let Some(current) = queue.pop_front() {
            if self.states[current].taint() == Taint::Sink {
                return Some((current, chain_to(&parent, current)));
            }
            self.fan_out(current, blocked, &mut seen, &mut parent, &mut queue);
        }
        None
    }

    /// Every edge out of `current` that the search may still take: not a mediator's edge, not one
    /// arriving at an approval state, and not one the search already reached.
    fn fan_out(
        &self,
        current: usize,
        blocked: &[bool],
        seen: &mut [bool],
        parent: &mut [Option<usize>],
        queue: &mut VecDeque<usize>,
    ) {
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

    /// The witness a leak earns: the source, the sink, and the path between them.
    fn exfiltration_witness(&self, source: &State, sink: usize, path: &[usize]) -> Rejection {
        Rejection::Exfiltration {
            source: source.id().to_string(),
            sink: self.states[sink].id().to_string(),
            path: self.ids(path),
        }
    }

    pub(super) fn mediated(&self, guards: &[Option<Guard>]) -> Vec<Mediator> {
        let mut mediated = Vec::new();
        for (position, transition) in self.transcript.iter().enumerate() {
            if guards[position].as_ref().is_some_and(Guard::is_literal_set) {
                mediated.push(self.literal_mediator(transition));
            }
        }
        for state in self.states {
            if state.taint() == Taint::Approval {
                mediated.push(approval_mediator(state));
            }
        }
        mediated
    }

    /// A transition whose guard names its whole argument set.
    fn literal_mediator(&self, transition: &Transition) -> Mediator {
        Mediator::Literal {
            from: transition.from_state().to_string(),
            to: transition.to_state().to_string(),
        }
    }

    /// The liveness half of the caps. A cycle can run at most as many times as the smallest budget
    /// on it, so the work it authorises is that count times its size; a chart that authorises more
    /// than a session may spend is refused before it runs rather than discovered by the monitor.
    pub(super) fn loops(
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
            match self.bound_of(group, traversals) {
                Ok(bound) => bounds.push(bound),
                Err(rejection) => rejections.push(rejection),
            }
        }
        if rejections.is_empty() {
            Ok(bounds)
        } else {
            Err(rejections)
        }
    }

    /// The loop one cyclic component is, or the rejection it earns when its budgets authorise more
    /// than a session may spend.
    fn bound_of(&self, group: &[usize], traversals: u32) -> Result<LoopBound, Rejection> {
        let authorised = u64::from(traversals) * group.len() as u64;
        if authorised > MAX_TOTAL_CALLS {
            return Err(Rejection::UnboundedLoop {
                states: self.ids(group),
                authorised,
                limit: MAX_TOTAL_CALLS,
            });
        }
        Ok(LoopBound {
            states: self.ids(group),
            traversals,
            authorised,
        })
    }
}

/// The refusal for a transition that names a state the table never declared. `ValidatedTable`
/// already refuses this, so the branch is unreachable for a parsed table; naming it here keeps the
/// edge out of the graph rather than silently dropped.
fn undeclared(transition: &Transition, index: &HashMap<&str, usize>) -> Rejection {
    let named = if index.contains_key(transition.from_state()) {
        transition.to_state()
    } else {
        transition.from_state()
    };
    let refused = spec::SpecError::UnknownState(named.to_string());
    Rejection::RefusedTable {
        code: refused.code(),
        detail: format!("a transition names an undeclared state: {named}"),
    }
}

/// The mediator the model already has: a state where a person decides before the sink runs.
fn approval_mediator(state: &State) -> Mediator {
    Mediator::Approval {
        state: state.id().to_string(),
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

pub(super) struct Walk {
    distance: Vec<usize>,
    parent: Vec<Option<usize>>,
}

impl Walk {
    pub(super) fn reached(&self, state: usize) -> bool {
        self.distance[state] != usize::MAX
    }

    pub(super) fn depth(&self) -> usize {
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

pub(super) struct Components {
    of: Vec<usize>,
    members: Vec<Vec<usize>>,
    cyclic: Vec<bool>,
}
