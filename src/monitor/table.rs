//! The frozen table, indexed once so a decision is two hash lookups and no scan.
//!
//! The index is keyed on the state and then on the tool, so the cost of a decision does not depend on how
//! many states or transitions the table holds. Building it is linear and happens once, before the session
//! is admitted: a table that cannot be indexed is a table that cannot be executed, and the monitor reads
//! its rows from the validated artifact rather than from JSON.
//!
//! `guard` text is carried and ordered here but not interpreted: the language that gives it meaning is
//! issue #14's, and this module owns only the order the list is tried in.

use crate::monitor::call::ToolCall;
use crate::spec::{table_hash, Taint, ValidatedTable};
use std::collections::HashMap;

/// The frozen table, keyed for lookup.
#[derive(Debug)]
pub(crate) struct FrozenTable {
    hash: String,
    entry: String,
    states: HashMap<String, StateRow>,
}

/// One state's row set: its label, its budget, and the tools that leave it.
#[derive(Debug)]
pub(crate) struct StateRow {
    terminal: bool,
    taint: Taint,
    visit_budget: u32,
    rows: HashMap<String, Row>,
}

impl StateRow {
    pub(crate) fn is_terminal(&self) -> bool {
        self.terminal
    }

    pub(crate) fn taint(&self) -> Taint {
        self.taint
    }

    pub(crate) fn visit_budget(&self) -> u32 {
        self.visit_budget
    }

    /// The transitions that leave this state on this tool, in the order they are tried.
    pub(crate) fn row(&self, tool: &str) -> Option<&Row> {
        self.rows.get(tool)
    }
}

/// Every transition from one state on one tool, in a total order.
#[derive(Debug, Default)]
pub(crate) struct Row {
    steps: Vec<Step>,
}

impl Row {
    pub(crate) fn steps(&self) -> &[Step] {
        &self.steps
    }
}

/// One successor, with the guard text that has to admit it.
#[derive(Debug)]
pub(crate) struct Step {
    to: String,
    guard: Option<String>,
    priority: u32,
}

impl Step {
    pub(crate) fn to(&self) -> &str {
        &self.to
    }

    pub(crate) fn guard(&self) -> Option<&str> {
        self.guard.as_deref()
    }
}

impl FrozenTable {
    /// Index a validated table. It cannot fail: validation has already refused the shapes that would make a
    /// row ambiguous, and a row that points at an undeclared state cannot exist.
    pub(crate) fn index(table: &ValidatedTable) -> FrozenTable {
        let mut states: HashMap<String, StateRow> = HashMap::with_capacity(table.states().len());
        for state in table.states() {
            states.insert(
                state.id().to_string(),
                StateRow {
                    terminal: state.terminal(),
                    taint: state.taint(),
                    visit_budget: state.visit_budget(),
                    rows: HashMap::new(),
                },
            );
        }
        for transition in table.transitions() {
            let Some(state) = states.get_mut(transition.from_state()) else {
                continue;
            };
            state
                .rows
                .entry(transition.tool().to_string())
                .or_default()
                .steps
                .push(Step {
                    to: transition.to_state().to_string(),
                    guard: transition.guard().map(str::to_string),
                    priority: transition.priority().unwrap_or(0),
                });
        }
        for state in states.values_mut() {
            for row in state.rows.values_mut() {
                row.order();
            }
        }
        FrozenTable {
            hash: table_hash(table),
            entry: table.entry().to_string(),
            states,
        }
    }

    /// The state a session starts in.
    pub(crate) fn entry(&self) -> &str {
        &self.entry
    }

    /// The row set for a state, or `None` for a state the table does not declare.
    pub(crate) fn state(&self, id: &str) -> Option<&StateRow> {
        self.states.get(id)
    }

    /// The name of the table this index was built from, so every audit entry can say which artifact it
    /// executed.
    pub(crate) fn hash(&self) -> &str {
        &self.hash
    }
}

impl Row {
    /// Order the successors: higher priority first, then by successor name and guard text.
    ///
    /// Validation refuses a second row for one `(from, tool, priority)`, so the secondary keys only ever
    /// separate a row that named no priority from one that named priority zero. They are here so the order
    /// is total rather than dependent on the order rows arrived in.
    fn order(&mut self) {
        self.steps.sort_by(|left, right| {
            right
                .priority
                .cmp(&left.priority)
                .then_with(|| left.to.cmp(&right.to))
                .then_with(|| left.guard.cmp(&right.guard))
        });
    }
}

/// What a guard list is asked, and the only place a guard implementation can enter the monitor.
///
/// The trait exists because the monitor owns the *order* the list is tried in and issue #14 owns what the
/// text means. Until that lands, [`OpaqueGuards`] is the only implementation in this crate: a step that
/// carries guard text is not interpretable, so it is not taken.
///
/// An implementation that panics is caught by the monitor and answered as
/// [`Deny::InternalDeny`](crate::monitor::Deny::InternalDeny) rather than unwinding through a decision.
pub trait Guards: Send + Sync {
    /// Whether this step is taken for this call. `false` falls through to the next successor in the row.
    fn admits(&self, guard: Option<&str>, call: &ToolCall) -> bool;
}

/// Admits a successor that carries no guard text, and nothing else.
///
/// A monitor that treated uninterpretable guard text as satisfied would run the step a guard was written to
/// hold back, so the conservative reading of "this build cannot evaluate a guard" is to refuse the step.
/// The row then falls through, and a row with nothing else left denies.
#[derive(Debug, Default, Clone, Copy)]
pub struct OpaqueGuards;

impl Guards for OpaqueGuards {
    fn admits(&self, guard: Option<&str>, _call: &ToolCall) -> bool {
        guard.is_none()
    }
}
