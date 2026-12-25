//! The explicit re-lock command's diff: what a pack set would pin now, and what changed since the pin
//! that is already committed.
//!
//! Re-locking is never automatic. Issue #10 asks for a command that prints a diff, so a human sees added,
//! removed and changed tools with the tier that assigned each label before the pin moves. Nothing here
//! reads or writes a file; the binary does that, and this module is what a test can call.

use crate::catalog::{LabelledTool, Provenance, Tier, ToolLabels};
use crate::lock::{Lock, LockEntry};

/// Which way an entry moved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ChangeKind {
    /// The new lock lists a tool the old one did not.
    Added,
    /// The old lock listed a tool the new one does not.
    Removed,
    /// The tool is in both, and its labels or its provenance moved.
    Changed,
}

/// One row of the diff an operator reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub kind: ChangeKind,
    pub tool: String,
    pub digest: String,
    pub tier: Tier,
    pub detail: String,
}

impl Change {
    /// One line, prefixed so a diff reads the way a patch does.
    pub fn render(&self) -> String {
        let mark = match self.kind {
            ChangeKind::Added => "+",
            ChangeKind::Removed => "-",
            ChangeKind::Changed => "~",
        };
        format!(
            "{mark} {} {} [{}] {}",
            self.tool,
            self.digest,
            tier_name(&self.tier),
            self.detail
        )
    }
}

fn tier_name(tier: &Tier) -> &'static str {
    match tier {
        Tier::Curated => "tier 1 curated",
        Tier::Unrecognised => "tier 3 unrecognised",
    }
}

fn bits(labels: &ToolLabels) -> String {
    format!(
        "reads={} out={}",
        labels.reads_untrusted, labels.carries_data_out
    )
}

fn provenance_name(provenance: &Provenance) -> String {
    match provenance {
        Provenance::Curated { pack, version } => format!("{pack}@{version}"),
        Provenance::Assumed => "assumed".to_string(),
    }
}

fn same_key(left: &LockEntry, right: &LockEntry) -> bool {
    left.tool == right.tool && left.artifact_digest == right.artifact_digest
}

fn row(kind: ChangeKind, entry: &LockEntry, detail: String) -> Change {
    Change {
        kind,
        tool: entry.tool.clone(),
        digest: entry.artifact_digest.as_hex().to_string(),
        tier: entry.provenance.tier(),
        detail,
    }
}

fn added(entry: &LockEntry) -> Change {
    let detail = format!(
        "{} from {}",
        bits(&entry.labels),
        provenance_name(&entry.provenance)
    );
    row(ChangeKind::Added, entry, detail)
}

fn removed(entry: &LockEntry) -> Change {
    let detail = format!(
        "was {} from {}",
        bits(&entry.labels),
        provenance_name(&entry.provenance)
    );
    row(ChangeKind::Removed, entry, detail)
}

fn changed(before: &LockEntry, entry: &LockEntry) -> Change {
    let detail = format!(
        "{} -> {}; {} -> {}",
        bits(&before.labels),
        bits(&entry.labels),
        provenance_name(&before.provenance),
        provenance_name(&entry.provenance)
    );
    row(ChangeKind::Changed, entry, detail)
}

/// What this entry's arrival means, or `None` when the committed pin already said the same thing.
fn classify(old: &[LockEntry], entry: &LockEntry) -> Option<Change> {
    let before = old.iter().find(|candidate| same_key(candidate, entry));
    let Some(before) = before else {
        return Some(added(entry));
    };
    let unchanged = before.labels == entry.labels && before.provenance == entry.provenance;
    if unchanged {
        return None;
    }
    Some(changed(before, entry))
}

fn order(left: &Change, right: &Change) -> std::cmp::Ordering {
    left.tool
        .cmp(&right.tool)
        .then_with(|| left.digest.cmp(&right.digest))
        .then_with(|| left.kind.cmp(&right.kind))
}

/// Every difference between the pin on disk and the pin the packs would produce now.
///
/// `previous` is `None` for the first lock, which makes every tool an addition. The result is sorted by
/// tool and then by digest, so two runs against the same inputs print the same order.
pub fn diff(previous: Option<&Lock>, next: &Lock) -> Vec<Change> {
    let empty: &[LockEntry] = &[];
    let old = previous.map(Lock::entries).unwrap_or(empty);
    let new = next.entries();

    let mut changes: Vec<Change> = new.iter().filter_map(|entry| classify(old, entry)).collect();
    let departed = old
        .iter()
        .filter(|entry| !new.iter().any(|after| same_key(entry, after)))
        .map(removed);
    changes.extend(departed);
    changes.sort_by(order);
    changes
}

/// Label a set of descriptors against packs, in the order given, so a caller does not have to pair
/// `label` with `Lock::from_labelled` and get the order wrong.
pub fn relabel(
    descriptors: &[crate::catalog::ToolDescriptor],
    packs: &crate::catalog::Packs,
) -> Vec<LabelledTool> {
    descriptors
        .iter()
        .map(|descriptor| crate::catalog::label(descriptor, packs))
        .collect()
}
