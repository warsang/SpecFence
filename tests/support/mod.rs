//! The one pack the catalog tests and the pin tests both label against.
//!
//! It lives here rather than in each test file because the same tool names written twice have room to
//! drift apart, and a fixture that disagrees with itself tests nothing.

use specfence::catalog::{ArtifactDigest, Pack, PackEntry, Packs, ToolDescriptor, ToolLabels};

pub const ARTIFACT_FS: &[u8] = b"filesystem-server 1.0.0, tools: fs.read, fs.write, fs.exec";
pub const ARTIFACT_NOTES: &[u8] = b"notes-server 1.0.1, tools: notes.lookup";
pub const TOOL_READ: &str = "fs.read";
pub const TOOL_WRITE: &str = "fs.write";
pub const TOOL_NOTES: &str = "notes.lookup";
pub const PACK_ID: &str = "filesystem";
pub const PACK_VERSION: &str = "1.0.0";

pub fn digest_of(bytes: &[u8]) -> ArtifactDigest {
    ArtifactDigest::of_bytes(bytes)
}

pub fn entry(
    artifact: &[u8],
    tool: &str,
    reads_untrusted: bool,
    carries_data_out: bool,
) -> PackEntry {
    PackEntry {
        artifact_digest: digest_of(artifact),
        tool: tool.to_string(),
        labels: ToolLabels {
            reads_untrusted,
            carries_data_out,
        },
    }
}

pub fn pack(id: &str, version: &str, entries: Vec<PackEntry>) -> Pack {
    Pack {
        id: id.to_string(),
        version: version.to_string(),
        entries,
    }
}

pub fn descriptor(artifact: &[u8], tool: &str) -> ToolDescriptor {
    ToolDescriptor::of_artifact(artifact, tool)
}

pub fn filesystem_pack() -> Pack {
    pack(
        PACK_ID,
        PACK_VERSION,
        vec![
            entry(ARTIFACT_FS, TOOL_READ, false, false),
            entry(ARTIFACT_FS, TOOL_WRITE, false, true),
        ],
    )
}

pub fn packs_of(packs: &[Pack]) -> Packs {
    Packs::try_from_packs(packs).expect("a pack set with distinct keys is well formed")
}

pub fn packs() -> Packs {
    packs_of(&[filesystem_pack()])
}
