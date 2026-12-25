//! The install-time half of the pin: the only code that turns an observation into a lock.
//!
//! Compiled behind the `pin-emit` feature, which is not a default feature, so the build that verifies a
//! pin carries no function that mints one from its own observation. See
//! `.planning/2026-12-25-catalog-pinning.md` for the ceiling and the trigger that removes the feature.

use crate::catalog::LabelledTool;
use crate::lock::{DocumentError, Lock, LockEntry, LOCK_VERSION};
use std::path::Path;

pub fn emit(tools: &[LabelledTool]) -> Result<Lock, DocumentError> {
    let entries: Vec<LockEntry> = tools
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

pub fn write(lock: &Lock, path: impl AsRef<Path>) -> Result<(), DocumentError> {
    let path = path.as_ref();
    let mut document = serde_json::to_vec_pretty(lock).map_err(|_| DocumentError::Unencodable)?;
    document.push(b'\n');
    std::fs::write(path, document).map_err(|_| DocumentError::Unwritable {
        path: path.display().to_string(),
    })
}
