use crate::canonical::{collapse, push_str};
use crate::catalog::{
    ArtifactDigest, LabelledTool, Provenance, ToolDescriptor, ToolLabels, CATALOG_MISMATCH,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::path::Path;

pub const LOCK_VERSION: u8 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LockEntry {
    pub artifact_digest: ArtifactDigest,
    pub tool: String,
    pub labels: ToolLabels,
    pub provenance: Provenance,
}

/// A pin obtained from a document. The fields are private and no `Deserialize` impl exists for this type,
/// so `load` is the only way to obtain one: a lock that did not parse is not a lock.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Lock {
    version: u8,
    entries: Vec<LockEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LockDocument {
    version: u8,
    entries: Vec<LockEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocumentError {
    Empty,
    ContradictoryDuplicate { tool: String },
    Missing { path: String },
    Unreadable { path: String },
    Unwritable { path: String },
    /// A pinned field cannot carry the length prefix the canonical encoding writes. Refused rather than
    /// truncated, because a truncated length turns two different pins into one name.
    TooLong { limit: usize, actual: usize },
    /// The pin could not be encoded as JSON at all.
    Unencodable,
    Unparseable,
    UnsupportedVersion { found: u8 },
}

impl DocumentError {
    pub fn code(&self) -> &'static str {
        match self {
            DocumentError::Missing { .. } => "CATALOG_PIN_MISSING",
            DocumentError::Unwritable { .. } => "CATALOG_PIN_UNWRITABLE",
            _ => "CATALOG_PIN_INVALID",
        }
    }
}

impl std::fmt::Display for DocumentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&describe_document_error(self))
    }
}

impl std::error::Error for DocumentError {}

fn describe_document_error(error: &DocumentError) -> String {
    match error {
        DocumentError::Empty => "a pin with no entries pins nothing".to_string(),
        DocumentError::ContradictoryDuplicate { tool } => {
            format!("the pin names tool {tool} twice with different contents")
        }
        DocumentError::Missing { path } => format!("no pin at {path}"),
        DocumentError::Unreadable { path } => format!("the pin at {path} could not be read"),
        DocumentError::Unwritable { path } => format!("the pin at {path} could not be written"),
        DocumentError::TooLong { limit, actual } => format!(
            "a pinned field carries {actual} bytes and the canonical encoding carries at most {limit}"
        ),
        DocumentError::Unencodable => "the pin could not be encoded".to_string(),
        DocumentError::Unparseable => "the pin is not a pin document".to_string(),
        DocumentError::UnsupportedVersion { found } => {
            format!("pin version {found} is not version {LOCK_VERSION}")
        }
    }
}

impl Lock {
    /// The only way to obtain a `Lock`. A missing file, an unparseable document, an empty entry list, an
    /// unknown version or two answers for one tool are all refusals, so a runtime gate that never loaded
    /// a pin denies rather than passes.
    pub fn load(path: impl AsRef<Path>) -> Result<Lock, DocumentError> {
        let document = read_document(path.as_ref())?;
        Lock::from_entries(document.version, document.entries)
    }

    pub(crate) fn from_entries(
        version: u8,
        entries: Vec<LockEntry>,
    ) -> Result<Lock, DocumentError> {
        if version != LOCK_VERSION {
            return Err(DocumentError::UnsupportedVersion { found: version });
        }
        if entries.is_empty() {
            return Err(DocumentError::Empty);
        }
        let entries = collapse(entries, lock_order, |left, right| left == right)
            .map_err(|entry| DocumentError::ContradictoryDuplicate { tool: entry.tool })?;
        Ok(Lock { version, entries })
    }

    /// The lock a set of already-labelled tools produces. This is the re-lock path: what it pins is what
    /// the trusted packs say, so a hand-written document cannot become the pin the runtime later trusts.
    /// It is the only constructor besides `load`, and it reads no file.
    pub fn from_labelled(tools: &[crate::catalog::LabelledTool]) -> Result<Lock, DocumentError> {
        let entries = tools
            .iter()
            .map(|tool| LockEntry {
                artifact_digest: tool.descriptor.artifact_digest.clone(),
                tool: tool.descriptor.tool.clone(),
                labels: tool.labels,
                provenance: tool.provenance.clone(),
            })
            .collect();
        Lock::from_entries(LOCK_VERSION, entries)
    }


    pub fn version(&self) -> u8 {
        self.version
    }

    pub fn entries(&self) -> &[LockEntry] {
        &self.entries
    }

    /// The bytes the pin's name is taken over: the version, every entry sorted by the key the catalog
    /// resolves on, and every field length-prefixed, with the pack a curated label came from written next
    /// to the tag that says it was curated.
    pub fn canonical_bytes(&self) -> Result<Vec<u8>, DocumentError> {
        let mut out = Vec::new();
        out.push(self.version);
        push_len(&mut out, self.entries.len())?;
        for entry in &self.entries {
            push_str(&mut out, entry.artifact_digest.as_hex()).map_err(unencodable)?;
            push_str(&mut out, &entry.tool).map_err(unencodable)?;
            out.push(entry.labels.tag());
            out.push(entry.provenance.tag());
            if let Provenance::Curated { pack, version } = &entry.provenance {
                push_str(&mut out, pack).map_err(unencodable)?;
                push_str(&mut out, version).map_err(unencodable)?;
            }
        }
        Ok(out)
    }

    pub fn hash(&self) -> Result<String, DocumentError> {
        Ok(crate::hex(&Sha256::digest(self.canonical_bytes()?)))
    }
}

fn push_len(out: &mut Vec<u8>, value: usize) -> Result<(), DocumentError> {
    crate::canonical::push_len(out, value).map_err(unencodable)
}

fn unencodable(overflow: crate::canonical::LengthOverflow) -> DocumentError {
    DocumentError::TooLong {
        limit: overflow.limit,
        actual: overflow.actual,
    }
}

fn read_document(path: &Path) -> Result<LockDocument, DocumentError> {
    let bytes = std::fs::read(path).map_err(|error| read_error(path, &error))?;
    serde_json::from_slice(&bytes).map_err(|_| DocumentError::Unparseable)
}

fn read_error(path: &Path, error: &std::io::Error) -> DocumentError {
    if error.kind() == std::io::ErrorKind::NotFound {
        return DocumentError::Missing {
            path: path.display().to_string(),
        };
    }
    DocumentError::Unreadable {
        path: path.display().to_string(),
    }
}

fn lock_order(left: &LockEntry, right: &LockEntry) -> Ordering {
    (&left.artifact_digest, &left.tool).cmp(&(&right.artifact_digest, &right.tool))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LockError {
    ToolAppeared {
        tool: String,
    },
    DigestChanged {
        tool: String,
        pinned: ArtifactDigest,
        observed: ArtifactDigest,
    },
    LabelChanged {
        tool: String,
        pinned: ToolLabels,
        observed: ToolLabels,
    },
    ProvenanceChanged {
        tool: String,
        pinned: Provenance,
        observed: Provenance,
    },
    PackChanged {
        tool: String,
        pinned: Provenance,
        observed: Provenance,
    },
    MissingTool {
        tool: String,
    },
    AmbiguousObservation {
        tool: String,
    },
}

impl LockError {
    pub fn code(&self) -> &'static str {
        CATALOG_MISMATCH
    }

    pub fn tool(&self) -> &str {
        match self {
            LockError::ToolAppeared { tool }
            | LockError::DigestChanged { tool, .. }
            | LockError::LabelChanged { tool, .. }
            | LockError::ProvenanceChanged { tool, .. }
            | LockError::PackChanged { tool, .. }
            | LockError::MissingTool { tool }
            | LockError::AmbiguousObservation { tool } => tool,
        }
    }
}

impl std::fmt::Display for LockError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&describe_lock_error(self))
    }
}

impl std::error::Error for LockError {}

fn describe_lock_error(error: &LockError) -> String {
    match error {
        LockError::ToolAppeared { tool } => format!("tool {tool} was not in the pin"),
        LockError::MissingTool { tool } => format!("pinned tool {tool} is gone"),
        LockError::AmbiguousObservation { tool } => {
            format!("tool {tool} was observed twice with different contents")
        }
        LockError::DigestChanged {
            tool,
            pinned,
            observed,
        } => digest_drift(tool, pinned, observed),
        LockError::LabelChanged {
            tool,
            pinned,
            observed,
        } => labels_drift(tool, *pinned, *observed),
        LockError::ProvenanceChanged {
            tool,
            pinned,
            observed,
        } => provenance_drift(tool, pinned, observed),
        LockError::PackChanged {
            tool,
            pinned,
            observed,
        } => pack_drift(tool, pinned, observed),
    }
}

fn digest_drift(tool: &str, pinned: &ArtifactDigest, observed: &ArtifactDigest) -> String {
    format!(
        "tool {tool} moved from {} to {}",
        pinned.as_hex(),
        observed.as_hex()
    )
}

fn labels_drift(tool: &str, pinned: ToolLabels, observed: ToolLabels) -> String {
    format!(
        "tool {tool} is pinned as reads_untrusted={} carries_data_out={} and labels as reads_untrusted={} carries_data_out={}",
        pinned.reads_untrusted,
        pinned.carries_data_out,
        observed.reads_untrusted,
        observed.carries_data_out
    )
}

fn provenance_drift(tool: &str, pinned: &Provenance, observed: &Provenance) -> String {
    format!(
        "tool {tool} is pinned as {} and labels as {}",
        describe_provenance(pinned),
        describe_provenance(observed)
    )
}

fn pack_drift(tool: &str, pinned: &Provenance, observed: &Provenance) -> String {
    format!(
        "tool {tool} moved from {} to {}",
        describe_provenance(pinned),
        describe_provenance(observed)
    )
}

fn describe_provenance(provenance: &Provenance) -> String {
    match provenance {
        Provenance::Curated { pack, version } => format!("pack {pack} at version {version}"),
        Provenance::Assumed => "no pack".to_string(),
    }
}

fn same_tier(left: &Provenance, right: &Provenance) -> bool {
    matches!(
        (left, right),
        (Provenance::Curated { .. }, Provenance::Curated { .. })
            | (Provenance::Assumed, Provenance::Assumed)
    )
}

/// Compares every field the pin records, against the observation as the shipped packs label it. Labels
/// and provenance are compared, not just the pair they were assigned to: a pin that only checks presence
/// lets a runtime gate run on a weaker label than the one that was reviewed.
pub fn verify(lock: &Lock, observed: &[LabelledTool]) -> Result<(), LockError> {
    let observed = unique_observation(observed)?;
    for tool in &observed {
        let Some(pinned) = exact_entry(lock, &tool.descriptor) else {
            return Err(unpinned(lock, &tool.descriptor));
        };
        compare_entry(pinned, tool)?;
    }
    for entry in &lock.entries {
        if !observed
            .iter()
            .any(|tool| same_tool(&tool.descriptor, entry))
        {
            return Err(LockError::MissingTool {
                tool: entry.tool.clone(),
            });
        }
    }
    Ok(())
}

fn unique_observation(observed: &[LabelledTool]) -> Result<Vec<LabelledTool>, LockError> {
    collapse(observed.to_vec(), observation_order, |left, right| {
        left == right
    })
    .map_err(|tool| LockError::AmbiguousObservation {
        tool: tool.descriptor.tool,
    })
}

fn exact_entry<'a>(lock: &'a Lock, descriptor: &ToolDescriptor) -> Option<&'a LockEntry> {
    lock.entries
        .iter()
        .find(|entry| same_tool(descriptor, entry))
}

fn same_tool(descriptor: &ToolDescriptor, entry: &LockEntry) -> bool {
    entry.artifact_digest == descriptor.artifact_digest && entry.tool == descriptor.tool
}

fn unpinned(lock: &Lock, descriptor: &ToolDescriptor) -> LockError {
    let same_name = lock
        .entries
        .iter()
        .find(|entry| entry.tool == descriptor.tool);
    match same_name {
        Some(entry) => LockError::DigestChanged {
            tool: descriptor.tool.clone(),
            pinned: entry.artifact_digest.clone(),
            observed: descriptor.artifact_digest.clone(),
        },
        None => LockError::ToolAppeared {
            tool: descriptor.tool.clone(),
        },
    }
}

fn compare_entry(pinned: &LockEntry, tool: &LabelledTool) -> Result<(), LockError> {
    if pinned.labels != tool.labels {
        return Err(LockError::LabelChanged {
            tool: tool.descriptor.tool.clone(),
            pinned: pinned.labels,
            observed: tool.labels,
        });
    }
    if pinned.provenance == tool.provenance {
        return Ok(());
    }
    if !same_tier(&pinned.provenance, &tool.provenance) {
        return Err(LockError::ProvenanceChanged {
            tool: tool.descriptor.tool.clone(),
            pinned: pinned.provenance.clone(),
            observed: tool.provenance.clone(),
        });
    }
    Err(LockError::PackChanged {
        tool: tool.descriptor.tool.clone(),
        pinned: pinned.provenance.clone(),
        observed: tool.provenance.clone(),
    })
}

fn observation_order(left: &LabelledTool, right: &LabelledTool) -> Ordering {
    (
        &left.descriptor.artifact_digest,
        &left.descriptor.tool,
    )
        .cmp(&(&right.descriptor.artifact_digest, &right.descriptor.tool))
}
