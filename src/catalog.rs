use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolLabels {
    pub reads_untrusted: bool,
    pub outbound: bool,
}

impl ToolLabels {
    pub const RESTRICTIVE: ToolLabels = ToolLabels {
        reads_untrusted: true,
        outbound: true,
    };

    pub fn is_dual(&self) -> bool {
        self.reads_untrusted && self.outbound
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolDescriptor {
    pub artifact_digest: String,
    pub tool: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provenance {
    Curated,
    Assumed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelledTool {
    pub descriptor: ToolDescriptor,
    pub labels: ToolLabels,
    pub provenance: Provenance,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackEntry {
    pub artifact_digest: String,
    pub tool: String,
    pub labels: ToolLabels,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pack {
    pub id: String,
    pub version: String,
    pub entries: Vec<PackEntry>,
}

#[derive(Debug, Clone, Default)]
pub struct Packs {
    entries: Vec<(String, PackEntry)>,
}

impl Packs {
    pub fn from_packs(packs: &[Pack]) -> Packs {
        let mut entries = Vec::new();
        for pack in packs {
            for entry in &pack.entries {
                entries.push((pack.id.clone(), entry.clone()));
            }
        }
        Packs { entries }
    }

    fn find(&self, descriptor: &ToolDescriptor) -> Option<&(String, PackEntry)> {
        self.entries.iter().find(|(_, entry)| {
            entry.artifact_digest == descriptor.artifact_digest && entry.tool == descriptor.tool
        })
    }
}

pub fn label(descriptor: &ToolDescriptor, packs: &Packs) -> LabelledTool {
    match packs.find(descriptor) {
        Some((_, entry)) => LabelledTool {
            descriptor: descriptor.clone(),
            labels: entry.labels,
            provenance: Provenance::Curated,
        },
        None => LabelledTool {
            descriptor: descriptor.clone(),
            labels: ToolLabels::RESTRICTIVE,
            provenance: Provenance::Assumed,
        },
    }
}
