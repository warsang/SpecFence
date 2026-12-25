//! The field names a frozen table is written with, in the one place they are spelled.
//!
//! The schema validates against these names and the encoder writes the same fields, so a name
//! repeated in a second module is a name that can drift from the first. The verifier reports a
//! per-state cap by the field it measured, which is why the budget key is public here rather than
//! local to [`crate::spec`].

/// The keys a table may carry at the top level.
pub(crate) const TABLE_KEYS: [&str; 4] = ["version", "entry", "states", "transitions"];

/// The keys one state row may carry.
pub(crate) const STATE_KEYS: [&str; 4] = ["id", "terminal", "taint", VISIT_BUDGET];

/// The keys one transition row may carry.
pub(crate) const TRANSITION_KEYS: [&str; 5] = ["from", "tool", "to", "guard", "priority"];

/// The state field that bounds how often one state may be visited. Public because a per-state cap
/// is reported by the field it measured, and a rejection that named it twice could disagree with
/// the schema that enforced it.
pub const VISIT_BUDGET: &str = "visit_budget";
