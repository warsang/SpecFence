//! The table's four taints and the combination rule, in one file because `spec` is at its line budget
//! and this is the seam that already existed: a vocabulary type with no parsing of its own.

use serde::{Deserialize, Serialize};

/// What a node in the frozen table does with untrusted data.
///
/// `Approval` is a node kind, not a tool capability. It is a value here because the frozen table names
/// nodes and a node that gates everything after it on a human approval has to be one of them; a tool
/// carries no approval bit, and the tool vocabulary is `catalog::ToolLabels`, whose two bits say only
/// what a call reads and what it carries out. A tool that both does the reading and carries the bytes
/// out cannot be mediated by adding an `Approval` node, because there is no point inside a single call
/// at which to place it: that case is `catalog::Verdict::Deny`.
///
/// ```
/// let taint: specfence::spec::Taint = serde_json::from_str("\"source\"").expect("a snake_case name");
/// assert_eq!(taint, specfence::spec::Taint::Source);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Taint {
    Pure,
    Source,
    Sink,
    Approval,
}

impl Taint {
    /// The combination rule: a state carries one taint, so two calls arriving in one state join only where
    /// they agree, and every other pair is refused rather than merged.
    ///
    /// This is deliberately not a join with `Pure` as a bottom. Merging a pure call with a source call would
    /// make the state's taint depend on which call the reader expects, and the point of freezing the table is
    /// that it does not. The set is flat: four members, no ordering, so only the diagonal answers `Some`.
    ///
    /// ```
    /// use specfence::spec::Taint;
    /// assert_eq!(Taint::Source.join(Taint::Source), Some(Taint::Source));
    /// assert_eq!(Taint::Pure.join(Taint::Source), None);
    /// ```
    pub fn join(self, other: Self) -> Option<Self> {
        (self == other).then_some(self)
    }

    pub(crate) fn tag(self) -> u8 {
        match self {
            Taint::Pure => 0,
            Taint::Source => 1,
            Taint::Sink => 2,
            Taint::Approval => 3,
        }
    }
}
