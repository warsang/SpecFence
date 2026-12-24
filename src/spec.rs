use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

pub const MAX_TABLE_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Taint {
    Pure,
    Source,
    Sink,
    Approval,
}

impl Taint {
    fn tag(self) -> u8 {
        match self {
            Taint::Pure => 0,
            Taint::Source => 1,
            Taint::Sink => 2,
            Taint::Approval => 3,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    pub id: String,
    pub terminal: bool,
    pub taint: Taint,
    pub visit_budget: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transition {
    pub from: String,
    pub tool: String,
    pub to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guard: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Table {
    pub version: u8,
    pub entry: String,
    pub states: Vec<State>,
    pub transitions: Vec<Transition>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpecError {
    TooLarge { limit: usize, actual: usize },
    Malformed(String),
    UnknownField(String),
    DuplicateState(String),
    MissingEntry(String),
    UnknownState(String),
}

impl SpecError {
    pub fn code(&self) -> &'static str {
        match self {
            SpecError::TooLarge { .. } => "TABLE_TOO_LARGE",
            SpecError::Malformed(_) => "TABLE_MALFORMED",
            SpecError::UnknownField(_) => "TABLE_UNKNOWN_FIELD",
            SpecError::DuplicateState(_) => "TABLE_DUPLICATE_STATE",
            SpecError::MissingEntry(_) => "TABLE_MISSING_ENTRY",
            SpecError::UnknownState(_) => "TABLE_UNKNOWN_STATE",
        }
    }
}

impl std::fmt::Display for SpecError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SpecError::TooLarge { limit, actual } => {
                write!(f, "table is {actual} bytes, over the {limit} byte limit")
            }
            SpecError::Malformed(detail) => write!(f, "table is malformed: {detail}"),
            SpecError::UnknownField(field) => write!(f, "table carries an unknown field: {field}"),
            SpecError::DuplicateState(id) => write!(f, "state {id} is declared twice"),
            SpecError::MissingEntry(id) => write!(f, "entry state {id} is not declared"),
            SpecError::UnknownState(id) => write!(f, "transition names an undeclared state: {id}"),
        }
    }
}

impl std::error::Error for SpecError {}

pub fn parse(input: &str) -> Result<Table, SpecError> {
    if input.len() > MAX_TABLE_BYTES {
        return Err(SpecError::TooLarge {
            limit: MAX_TABLE_BYTES,
            actual: input.len(),
        });
    }
    let table: Table = serde_json::from_str(input).map_err(classify)?;
    validate(&table)?;
    Ok(table)
}

fn classify(error: serde_json::Error) -> SpecError {
    let message = error.to_string();
    match extract_unknown_field(&message) {
        Some(field) => SpecError::UnknownField(field),
        None => SpecError::Malformed(message),
    }
}

fn extract_unknown_field(message: &str) -> Option<String> {
    let marker = "unknown field `";
    let start = message.find(marker)? + marker.len();
    let rest = &message[start..];
    let end = rest.find('`')?;
    Some(rest[..end].to_string())
}

fn validate(table: &Table) -> Result<(), SpecError> {
    let mut ids: HashSet<&str> = HashSet::new();
    for state in &table.states {
        if !ids.insert(state.id.as_str()) {
            return Err(SpecError::DuplicateState(state.id.clone()));
        }
    }
    if !ids.contains(table.entry.as_str()) {
        return Err(SpecError::MissingEntry(table.entry.clone()));
    }
    for transition in &table.transitions {
        if !ids.contains(transition.from.as_str()) {
            return Err(SpecError::UnknownState(transition.from.clone()));
        }
        if !ids.contains(transition.to.as_str()) {
            return Err(SpecError::UnknownState(transition.to.clone()));
        }
    }
    Ok(())
}

pub fn canonical_bytes(table: &Table) -> Vec<u8> {
    let mut out = Vec::new();
    out.push(table.version);
    push_str(&mut out, &table.entry);

    let mut states: Vec<&State> = table.states.iter().collect();
    states.sort_by(|a, b| a.id.cmp(&b.id));
    out.extend_from_slice(&(states.len() as u32).to_le_bytes());
    for state in states {
        push_str(&mut out, &state.id);
        out.push(u8::from(state.terminal));
        out.push(state.taint.tag());
        out.extend_from_slice(&state.visit_budget.to_le_bytes());
    }

    let mut transitions: Vec<&Transition> = table.transitions.iter().collect();
    transitions.sort_by(|a, b| {
        (a.from.as_str(), a.tool.as_str(), a.priority, a.to.as_str(), a.guard.as_deref()).cmp(&(
            b.from.as_str(),
            b.tool.as_str(),
            b.priority,
            b.to.as_str(),
            b.guard.as_deref(),
        ))
    });
    out.extend_from_slice(&(transitions.len() as u32).to_le_bytes());
    for transition in transitions {
        push_str(&mut out, &transition.from);
        push_str(&mut out, &transition.tool);
        push_str(&mut out, &transition.to);
        match &transition.guard {
            Some(guard) => {
                out.push(1);
                push_str(&mut out, guard);
            }
            None => out.push(0),
        }
        match transition.priority {
            Some(priority) => {
                out.push(1);
                out.extend_from_slice(&priority.to_le_bytes());
            }
            None => out.push(0),
        }
    }
    out
}

fn push_str(out: &mut Vec<u8>, value: &str) {
    out.extend_from_slice(&(value.len() as u32).to_le_bytes());
    out.extend_from_slice(value.as_bytes());
}

pub fn table_hash(table: &Table) -> String {
    let digest = Sha256::digest(canonical_bytes(table));
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}
