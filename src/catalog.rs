use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt;

const DIGEST_HEX_LEN: usize = 64;
const DIGEST_PREFIX: &str = "sha256:";

/// The code a disagreement between the catalog and the table is answered with.
///
/// Two answers carry it and they are one fact: a pin that would not load says it as
/// [`LockError`](crate::lock::LockError), and a decided call whose tool the pin does not admit says it as
/// [`Deny::CatalogMismatch`](crate::monitor::Deny::CatalogMismatch). It is named once here so an operator
/// reading the first and a worker reading the second cannot be told two different things about it.
pub(crate) const CATALOG_MISMATCH: &str = "CATALOG_MISMATCH";

/// Why a digest could not be accepted. A digest is either 64 lowercase hex characters or
/// `sha256:` followed by those 64; there is no third state, so "no digest" is not expressible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DigestError {
    Empty,
    Length { expected: usize, actual: usize },
    NotLowercaseHex,
}

impl fmt::Display for DigestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DigestError::Empty => write!(f, "a digest is required"),
            DigestError::Length { expected, actual } => {
                write!(f, "a digest carries {actual} hex characters, not {expected}")
            }
            DigestError::NotLowercaseHex => write!(
                f,
                "a digest is 64 lowercase hex characters, optionally sha256:-prefixed"
            ),
        }
    }
}

impl std::error::Error for DigestError {}

/// The digest of the artifact a tool ships in, validated at the boundary.
///
/// The shape is enforced; the origin is not. A digest built with [`ArtifactDigest::of_bytes`] was
/// computed from the artifact's bytes, while [`ArtifactDigest::parse`] trusts the caller to have done
/// so. Nothing in the type system separates the two, which is the ceiling recorded in
/// `.planning/2026-12-25-catalog-labels.md`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ArtifactDigest {
    hex: String,
}

impl ArtifactDigest {
    pub fn parse(value: &str) -> Result<Self, DigestError> {
        let hex = value.strip_prefix(DIGEST_PREFIX).unwrap_or(value);
        if hex.is_empty() {
            return Err(DigestError::Empty);
        }
        if hex.len() != DIGEST_HEX_LEN {
            return Err(DigestError::Length {
                expected: DIGEST_HEX_LEN,
                actual: hex.len(),
            });
        }
        if !hex.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')) {
            return Err(DigestError::NotLowercaseHex);
        }
        Ok(ArtifactDigest {
            hex: hex.to_string(),
        })
    }

    pub fn of_bytes(bytes: &[u8]) -> Self {
        let digest = Sha256::digest(bytes);
        ArtifactDigest {
            hex: crate::hex(&digest),
        }
    }

    pub fn as_hex(&self) -> &str {
        &self.hex
    }
}

impl fmt::Display for ArtifactDigest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{DIGEST_PREFIX}{}", self.hex)
    }
}

impl From<ArtifactDigest> for String {
    fn from(digest: ArtifactDigest) -> String {
        digest.to_string()
    }
}

impl TryFrom<String> for ArtifactDigest {
    type Error = DigestError;

    fn try_from(value: String) -> Result<Self, DigestError> {
        ArtifactDigest::parse(&value)
    }
}

/// What a call can do to the envelope: read bytes it does not control, carry bytes out of it, or
/// both. `carries_data_out` covers every exit the invariant cares about, which is why it is not
/// called "outbound": a local filesystem write leaves the envelope exactly as a network send does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolLabels {
    pub reads_untrusted: bool,
    pub carries_data_out: bool,
}

impl ToolLabels {
    /// The default for a tool no pack names: both bits set, so it can neither launder untrusted data
    /// nor reach an exit without being denied.
    pub const RESTRICTIVE: ToolLabels = ToolLabels {
        reads_untrusted: true,
        carries_data_out: true,
    };

    /// A call that both reads untrusted bytes and carries bytes out. No approval node fits inside a
    /// single call, so the graph verifier cannot mediate it by adding a node.
    pub fn is_dual(&self) -> bool {
        self.reads_untrusted && self.carries_data_out
    }

    pub fn verdict(&self) -> Verdict {
        if self.is_dual() {
            Verdict::Deny
        } else {
            Verdict::Admit
        }
    }


    pub(crate) fn tag(self) -> u8 {
        u8::from(self.reads_untrusted) | (u8::from(self.carries_data_out) << 1)
    }
}

/// What the catalogue tells a compiler about one labelled call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// At most one capability bit is set, so the call sits on one side of a plan node and an
    /// approval node can be placed on the path to it.
    Admit,
    /// Both bits are set, so the read and the write are the same call and no approval node fits
    /// between them. A call-level gate bound to the canonical arguments is the only thing that could
    /// admit it, and that gate does not exist, so the call is denied.
    Deny,
}

/// Which level of evidence assigned a label. The architecture record's table had three rows; tier 2,
/// structural inference from a tool's name and parameter shape, was deleted because the server picks
/// the name as freely as the description the record already forbade it to read.
///
/// Neither [`Tier`] nor [`Verdict`] has a wire form yet: no lock file is written and no monitor reads
/// one, so their shape is a decision for issue #10 rather than a guess made here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    /// Tier 1: a curated pack stated the label, keyed on the artifact digest and the tool name.
    Curated,
    /// Tier 3: nothing matched, so the label is [`ToolLabels::RESTRICTIVE`].
    Unrecognised,
}

/// Where a label came from, in the form a lock file has to pin: the tier, and the pack and version
/// that claimed it. Issue #10 needs both, so neither is dropped here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provenance {
    Curated { pack: String, version: String },
    Assumed,
}

impl Provenance {
    pub fn tier(&self) -> Tier {
        match self {
            Provenance::Curated { .. } => Tier::Curated,
            Provenance::Assumed => Tier::Unrecognised,
        }
    }

    /// The tier as one byte, in the order the canonical encoding writes it. The pack and version a
    /// curated label carries are written after the tag, because two packs that assign the same two bits
    /// are still a different decision and a pin that cannot tell them apart is not a pin.
    pub(crate) fn tag(&self) -> u8 {
        match self {
            Provenance::Curated { .. } => 0,
            Provenance::Assumed => 1,
        }
    }
}

/// How a tool is identified: the artifact it ships in, and its name within that artifact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolDescriptor {
    pub artifact_digest: ArtifactDigest,
    pub tool: String,
}

impl ToolDescriptor {
    /// The digest is computed from the bytes handed in, so a descriptor built this way cannot claim a
    /// digest its artifact does not have.
    pub fn of_artifact(bytes: &[u8], tool: &str) -> ToolDescriptor {
        ToolDescriptor {
            artifact_digest: ArtifactDigest::of_bytes(bytes),
            tool: tool.to_string(),
        }
    }

    fn key(&self) -> ToolKey {
        ToolKey {
            artifact_digest: self.artifact_digest.clone(),
            tool: self.tool.clone(),
        }
    }
}

/// The lookup key a pack entry and a descriptor share. Nothing a server asserts about itself is in
/// it beyond the name of a tool inside a known artifact.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ToolKey {
    pub artifact_digest: ArtifactDigest,
    pub tool: String,
}

impl fmt::Display for ToolKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}@{}", self.tool, self.artifact_digest)
    }
}


#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelledTool {
    pub descriptor: ToolDescriptor,
    pub labels: ToolLabels,
    pub provenance: Provenance,
}

impl LabelledTool {
    pub fn verdict(&self) -> Verdict {
        self.labels.verdict()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackEntry {
    pub artifact_digest: ArtifactDigest,
    pub tool: String,
    pub labels: ToolLabels,
}

impl PackEntry {
    fn key(&self) -> ToolKey {
        ToolKey {
            artifact_digest: self.artifact_digest.clone(),
            tool: self.tool.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pack {
    pub id: String,
    pub version: String,
    pub entries: Vec<PackEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogError {
    /// A pack carries no id or no version, so an entry could not be attributed to it in a lock file.
    UnidentifiedPack { missing: &'static str },
    /// A pack entry carries no tool name, so its key cannot match anything a discovery step finds.
    UnnamedTool { pack: String },
    /// One pack id is declared at two different versions, so a pin that named the pack could not say
    /// which version it resolved against, and a re-lock could not express "the newer one wins".
    UnstablePack { id: String },
    /// Two entries key the same digest and tool with the same labels. Nothing differs, so nothing
    /// chooses between them, and a pack set that repeats a key is refused rather than de-duplicated.
    DuplicateKey { key: ToolKey, packs: [String; 2] },
    /// Two entries key the same digest and tool and disagree. Picking either would make the verdict a
    /// function of pack order, which is the failure this rejects.
    ConflictingKey { key: ToolKey, packs: [String; 2] },
}

impl CatalogError {
    /// One owner per stable code, so a test that asserts a code and the code it checks cannot drift
    /// apart.
    pub const UNIDENTIFIED_PACK: &'static str = "CATALOG_UNIDENTIFIED_PACK";
    pub const UNNAMED_TOOL: &'static str = "CATALOG_UNNAMED_TOOL";
    pub const UNSTABLE_PACK: &'static str = "CATALOG_UNSTABLE_PACK";
    pub const DUPLICATE_KEY: &'static str = "CATALOG_DUPLICATE_KEY";
    pub const CONFLICTING_KEY: &'static str = "CATALOG_CONFLICTING_KEY";

    pub fn code(&self) -> &'static str {
        match self {
            CatalogError::UnidentifiedPack { .. } => CatalogError::UNIDENTIFIED_PACK,
            CatalogError::UnnamedTool { .. } => CatalogError::UNNAMED_TOOL,
            CatalogError::UnstablePack { .. } => CatalogError::UNSTABLE_PACK,
            CatalogError::DuplicateKey { .. } => CatalogError::DUPLICATE_KEY,
            CatalogError::ConflictingKey { .. } => CatalogError::CONFLICTING_KEY,
        }
    }

    fn detail(&self) -> String {
        match self {
            CatalogError::UnidentifiedPack { missing } => {
                format!("a pack has no {missing}, so its entries cannot be attributed")
            }
            CatalogError::UnnamedTool { pack } => {
                format!("pack {pack} carries an entry with no tool name")
            }
            CatalogError::UnstablePack { id } => {
                format!("pack {id} is declared at two different versions")
            }
            CatalogError::DuplicateKey { key, packs } => {
                keyed_by(key, packs, "the same labels twice")
            }
            CatalogError::ConflictingKey { key, packs } => {
                keyed_by(key, packs, "two different label sets")
            }
        }
    }
}

impl fmt::Display for CatalogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.detail())
    }
}

/// The one sentence a repeated key produces, shared by both refusals so the pair cannot drift apart.
fn keyed_by(key: &ToolKey, packs: &[String; 2], what: &str) -> String {
    format!(
        "{key} is keyed with {what} by packs {} and {}; no order resolves this",
        packs[0], packs[1]
    )
}

impl std::error::Error for CatalogError {}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PackedLabel {
    pack: String,
    version: String,
    labels: ToolLabels,
}

#[derive(Debug, Clone, Default)]
pub struct Packs {
    entries: BTreeMap<ToolKey, PackedLabel>,
}

impl Packs {
    /// Builds the resolver, or refuses a pack set in which two entries claim one key.
    ///
    /// Fallible on purpose: with a first-match scan, the same descriptor resolves differently when the
    /// packs are ordered differently, and a security verdict that depends on input order is not a
    /// verdict. The join rule for two packs that both claim a tool is issue #25 and is still open, so
    /// this rejects the ambiguous input instead of inventing a precedence rule for it.
    pub fn try_from_packs(packs: &[Pack]) -> Result<Packs, CatalogError> {
        check_pack_versions(packs)?;
        let mut entries: BTreeMap<ToolKey, PackedLabel> = BTreeMap::new();
        for pack in packs {
            require_named(pack)?;
            for entry in &pack.entries {
                insert(&mut entries, pack, entry)?;
            }
        }
        Ok(Packs { entries })
    }

    fn find(&self, key: &ToolKey) -> Option<&PackedLabel> {
        self.entries.get(key)
    }
}

/// One pack id at two versions is refused before any entry is read, because a label whose owning
/// version is undecidable cannot be pinned. The scan reports the id alone, so the refusal does not
/// depend on which of the two versions arrived first.
fn check_pack_versions(packs: &[Pack]) -> Result<(), CatalogError> {
    let mut declared: BTreeMap<&str, &str> = BTreeMap::new();
    for pack in packs {
        let known = declared.get(pack.id.as_str()).copied();
        if known == Some(pack.version.as_str()) {
            continue;
        }
        if known.is_some() {
            return Err(CatalogError::UnstablePack {
                id: pack.id.clone(),
            });
        }
        declared.insert(pack.id.as_str(), pack.version.as_str());
    }
    Ok(())
}

/// A pack has to be attributable before any of its entries can be, because a label no pack claims is a
/// label a lock file cannot pin.
fn require_named(pack: &Pack) -> Result<(), CatalogError> {
    if pack.id.trim().is_empty() {
        return Err(CatalogError::UnidentifiedPack { missing: "id" });
    }
    if pack.version.trim().is_empty() {
        return Err(CatalogError::UnidentifiedPack { missing: "version" });
    }
    Ok(())
}

/// One entry into the map, refusing a key that is already claimed. The refusal happens before anything
/// is overwritten, so no ordering of packs can decide which label survives.
fn insert(
    entries: &mut BTreeMap<ToolKey, PackedLabel>,
    pack: &Pack,
    entry: &PackEntry,
) -> Result<(), CatalogError> {
    if entry.tool.trim().is_empty() {
        return Err(CatalogError::UnnamedTool {
            pack: pack.id.clone(),
        });
    }
    let key = entry.key();
    if let Some(held) = entries.get(&key) {
        return Err(refusal(key, held, pack, entry.labels));
    }
    entries.insert(
        key,
        PackedLabel {
            pack: pack.id.clone(),
            version: pack.version.clone(),
            labels: entry.labels,
        },
    );
    Ok(())
}

fn refusal(key: ToolKey, held: &PackedLabel, pack: &Pack, labels: ToolLabels) -> CatalogError {
    let packs = sorted_pair(&held.pack, &pack.id);
    if held.labels == labels {
        CatalogError::DuplicateKey { key, packs }
    } else {
        CatalogError::ConflictingKey { key, packs }
    }
}

/// Two pack ids in a fixed order, so the error a duplicate key produces does not depend on which pack
/// happened to be first in the slice.
fn sorted_pair(first: &str, second: &str) -> [String; 2] {
    if first <= second {
        [first.to_string(), second.to_string()]
    } else {
        [second.to_string(), first.to_string()]
    }
}

pub fn label(descriptor: &ToolDescriptor, packs: &Packs) -> LabelledTool {
    match packs.find(&descriptor.key()) {
        Some(packed) => LabelledTool {
            descriptor: descriptor.clone(),
            labels: packed.labels,
            provenance: Provenance::Curated {
                pack: packed.pack.clone(),
                version: packed.version.clone(),
            },
        },
        None => LabelledTool {
            descriptor: descriptor.clone(),
            labels: ToolLabels::RESTRICTIVE,
            provenance: Provenance::Assumed,
        },
    }
}
