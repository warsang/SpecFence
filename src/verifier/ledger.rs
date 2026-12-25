//! The visit ledger the monitor keeps: the static bound made executable.

use crate::spec::ValidatedTable;
use crate::verifier::{BUDGET_EXHAUSTED, MAX_TOTAL_CALLS, SESSION_EXHAUSTED, UNKNOWN_STATE};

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
