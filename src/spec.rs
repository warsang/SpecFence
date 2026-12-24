//! The transition table: its schema, its validation, and its canonical hash.
//!
//! A table is the artifact a session is allowed to execute, so its hash names an artifact that passed
//! validation rather than any JSON that happens to parse. That property is structural: [`ValidatedTable`]
//! has no public field and no `Deserialize`, [`parse`] is the only way to obtain one, and the encoder and
//! the hash accept nothing else. Deserialisation happens into a private `RawTable` that carries no hash
//! and no constructor of its own.

use crate::canonical::{push_len as encode_len, push_str as encode_str, LengthOverflow};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};

/// The largest table, in bytes, that [`parse`] will look at. The limit is checked before any parsing, so
/// a caller cannot spend memory proportional to a document it was always going to reject.
pub const MAX_TABLE_BYTES: usize = 1024 * 1024;

/// The domain separation tag that opens the canonical encoding.
///
/// Approvals hash argument bytes with the same digest, so without a tag a table hash and an approval hash
/// would be the same kind of value and one could be presented as the other. The tag names the encoding
/// version, which makes an encoding change a new tag rather than a silent reinterpretation of every hash
/// already stored.
pub const CANONICAL_TAG: &[u8] = b"specfence.table.v1\0";

/// The bytes an identifier may be written with: `a-z`, `0-9`, `_`, `.` and `-`, at least one of them.
///
/// The set is ASCII, so NFC is a property of the input rather than a step the encoder runs. `.` and `-`
/// are here because real tools carry them (`fs.read_text`, `gmail-send`); a leading or trailing separator
/// is still refused, because `done` and `done.` would be two names a reader cannot tell apart.
const IDENTIFIER_BYTES: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789_.-";

const TABLE_KEYS: [&str; 4] = ["version", "entry", "states", "transitions"];
const STATE_KEYS: [&str; 4] = ["id", "terminal", "taint", "visit_budget"];
const TRANSITION_KEYS: [&str; 5] = ["from", "tool", "to", "guard", "priority"];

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
    fn tag(self) -> u8 {
        match self {
            Taint::Pure => 0,
            Taint::Source => 1,
            Taint::Sink => 2,
            Taint::Approval => 3,
        }
    }
}

/// A state of a validated table. Its fields are private because a state is only ever part of a table that
/// passed validation, and a public field would be a way to edit the table behind the hash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct State {
    id: String,
    terminal: bool,
    taint: Taint,
    visit_budget: u32,
}

impl State {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn terminal(&self) -> bool {
        self.terminal
    }

    pub fn taint(&self) -> Taint {
        self.taint
    }

    pub fn visit_budget(&self) -> u32 {
        self.visit_budget
    }
}

/// A transition of a validated table, private for the same reason as [`State`].
///
/// `guard` is carried and hashed but not interpreted here: it becomes meaningful with the monitor, and
/// until then its text is opaque to this module.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Transition {
    from: String,
    tool: String,
    to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    guard: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    priority: Option<u32>,
}

impl Transition {
    pub fn from_state(&self) -> &str {
        &self.from
    }

    pub fn tool(&self) -> &str {
        &self.tool
    }

    pub fn to_state(&self) -> &str {
        &self.to
    }

    pub fn guard(&self) -> Option<&str> {
        self.guard.as_deref()
    }

    pub fn priority(&self) -> Option<u32> {
        self.priority
    }
}

/// A table that passed [`parse`]. The only type [`canonical_bytes`] and [`table_hash`] accept.
///
/// There is deliberately no `Deserialize` impl and no public field, so JSON cannot become a hashed table
/// without validation, and a struct literal cannot edit a table after the fact:
///
/// ```compile_fail
/// let table: specfence::spec::ValidatedTable = serde_json::from_str("{}").expect("no Deserialize impl");
/// ```
///
/// A validated table cannot be built from a struct literal either, because no field is public:
///
/// ```compile_fail
/// let table = specfence::spec::ValidatedTable {
///     version: 1,
///     entry: "start".to_string(),
///     states: Vec::new(),
///     transitions: Vec::new(),
///     canonical: Vec::new(),
/// };
/// ```
///
/// The fallible constructor is the only way in, and it is also where validation runs:
///
/// ```
/// let json = r#"{"version": 1, "entry": "start", "states": [
///   {"id": "start", "terminal": true, "taint": "pure", "visit_budget": 1}], "transitions": []}"#;
/// let table = specfence::spec::parse(json).expect("a valid table");
/// assert_eq!(table.entry(), "start");
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ValidatedTable {
    version: u8,
    entry: String,
    states: Vec<State>,
    transitions: Vec<Transition>,
    #[serde(skip)]
    canonical: Vec<u8>,
}

impl ValidatedTable {
    /// The schema version the table declared. It is not the encoding version, which lives in
    /// [`CANONICAL_TAG`].
    pub fn version(&self) -> u8 {
        self.version
    }

    /// The state a session starts in. It is guaranteed to be one of [`states`](Self::states).
    pub fn entry(&self) -> &str {
        &self.entry
    }

    /// Every state, sorted by id. The order is canonical, so two tables that describe the same graph
    /// compare equal as well as hashing equal.
    pub fn states(&self) -> &[State] {
        &self.states
    }

    /// Every transition, sorted by `from`, `tool`, `priority`, `to` and `guard`. That sort is total
    /// because validation rejects a second row for one `(from, tool, priority)`.
    pub fn transitions(&self) -> &[Transition] {
        &self.transitions
    }
}

/// Every way a table can be refused. The code of each variant is part of the public surface: a session
/// denies with one of these strings and nothing else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpecError {
    TooLarge {
        limit: usize,
        actual: usize,
    },
    Malformed(String),
    UnknownField(String),
    InvalidName {
        field: &'static str,
        value: String,
    },
    DuplicateState(String),
    MissingEntry(String),
    UnknownState(String),
    DuplicateTransition {
        from: String,
        tool: String,
        priority: Option<u32>,
    },
    AmbiguousTransition {
        from: String,
        tool: String,
        priority: Option<u32>,
    },
    Unencodable {
        limit: usize,
        actual: usize,
    },
}

impl SpecError {
    pub fn code(&self) -> &'static str {
        match self {
            SpecError::TooLarge { .. } => "TABLE_TOO_LARGE",
            SpecError::Malformed(_) => "TABLE_MALFORMED",
            SpecError::UnknownField(_) => "TABLE_UNKNOWN_FIELD",
            SpecError::InvalidName { .. } => "TABLE_INVALID_NAME",
            SpecError::DuplicateState(_) => "TABLE_DUPLICATE_STATE",
            SpecError::MissingEntry(_) => "TABLE_MISSING_ENTRY",
            SpecError::UnknownState(_) => "TABLE_UNKNOWN_STATE",
            SpecError::DuplicateTransition { .. } => "TABLE_DUPLICATE_TRANSITION",
            SpecError::AmbiguousTransition { .. } => "TABLE_AMBIGUOUS_TRANSITION",
            SpecError::Unencodable { .. } => "TABLE_UNENCODABLE",
        }
    }
}

impl std::fmt::Display for SpecError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.describe())
    }
}

impl SpecError {
    /// The sentence a code stands for. It is built as a string rather than written straight into the
    /// formatter so that every arm stays one expression instead of a nested block.
    fn describe(&self) -> String {
        match self {
            SpecError::TooLarge { limit, actual } => {
                format!("table is {actual} bytes, over the {limit} byte limit")
            }
            SpecError::Malformed(detail) => format!("table is malformed: {detail}"),
            SpecError::UnknownField(field) => format!("table carries an unknown field: {field}"),
            SpecError::InvalidName { field, value } => format!(
                "{field} {value:?} is not a name: it must be at least one character from a-z, 0-9 and _"
            ),
            SpecError::DuplicateState(id) => format!("state {id} is declared twice"),
            SpecError::MissingEntry(id) => format!("entry state {id} is not declared"),
            SpecError::UnknownState(id) => format!("transition names an undeclared state: {id}"),
            SpecError::DuplicateTransition { from, tool, priority } => format!(
                "the row from {from} on {tool} with {} is declared twice, so one table would have two hashes",
                priority_label(*priority)
            ),
            SpecError::AmbiguousTransition { from, tool, priority } => format!(
                "the row from {from} on {tool} with {} is declared twice with different successors, so the successor is undefined",
                priority_label(*priority)
            ),
            SpecError::Unencodable { limit, actual } => format!(
                "a length of {actual} does not fit the canonical encoding, whose limit is {limit}"
            ),
        }
    }
}

impl std::error::Error for SpecError {}

fn priority_label(priority: Option<u32>) -> String {
    match priority {
        Some(value) => format!("priority {value}"),
        None => "no priority".to_string(),
    }
}

/// The JSON shape of a table, as it arrives. It has no hash, no accessor and no public visibility: the
/// only thing to do with a `RawTable` is hand it to validation.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTable {
    version: u8,
    entry: String,
    states: Vec<RawState>,
    transitions: Vec<RawTransition>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawState {
    id: String,
    terminal: bool,
    taint: Taint,
    visit_budget: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTransition {
    from: String,
    tool: String,
    to: String,
    #[serde(default)]
    guard: Option<String>,
    #[serde(default)]
    priority: Option<u32>,
}

/// Read a table and return it only if it is valid, canonical and hashed.
///
/// The steps are ordered so that the first thing an attacker controls is the last thing that can decide
/// the outcome: the size limit, then the key set at every level, then the typed shape, then names, then
/// the graph's references, then successor uniqueness.
pub fn parse(input: &str) -> Result<ValidatedTable, SpecError> {
    if input.len() > MAX_TABLE_BYTES {
        return Err(SpecError::TooLarge {
            limit: MAX_TABLE_BYTES,
            actual: input.len(),
        });
    }
    let value: Value = serde_json::from_str(input).map_err(malformed)?;
    reject_unknown_fields(&value)?;
    let raw: RawTable = serde_json::from_value(value).map_err(malformed)?;
    validate(raw)
}

fn malformed(error: serde_json::Error) -> SpecError {
    SpecError::Malformed(error.to_string())
}

/// Reject any key the schema does not name, at every level, before the typed parse runs.
///
/// `serde`'s `deny_unknown_fields` catches the same input, but it reports the offending key only inside a
/// formatted message, so recovering the name meant slicing a string and a field called ``x`y`` was
/// reported as `x`. Walking the parsed value keeps the key exactly as written and leaves
/// `deny_unknown_fields` as defence in depth.
fn reject_unknown_fields(value: &Value) -> Result<(), SpecError> {
    let table = match value.as_object() {
        Some(object) => object,
        None => return Ok(()),
    };
    reject_unknown_keys(table, &TABLE_KEYS)?;
    reject_unknown_row_keys(table, "states", &STATE_KEYS)?;
    reject_unknown_row_keys(table, "transitions", &TRANSITION_KEYS)?;
    Ok(())
}

fn reject_unknown_row_keys(
    table: &Map<String, Value>,
    field: &str,
    allowed: &[&str],
) -> Result<(), SpecError> {
    let Some(Value::Array(rows)) = table.get(field) else {
        return Ok(());
    };
    for row in rows {
        let Some(object) = row.as_object() else {
            continue;
        };
        reject_unknown_keys(object, allowed)?;
    }
    Ok(())
}

fn reject_unknown_keys(object: &Map<String, Value>, allowed: &[&str]) -> Result<(), SpecError> {
    for key in object.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(SpecError::UnknownField(key.clone()));
        }
    }
    Ok(())
}

fn validate(raw: RawTable) -> Result<ValidatedTable, SpecError> {
    check_identifier("entry", &raw.entry)?;

    let mut states = Vec::with_capacity(raw.states.len());
    for row in raw.states {
        check_identifier("state.id", &row.id)?;
        states.push(State {
            id: row.id,
            terminal: row.terminal,
            taint: row.taint,
            visit_budget: row.visit_budget,
        });
    }

    let mut transitions = Vec::with_capacity(raw.transitions.len());
    for row in raw.transitions {
        check_identifier("transition.from", &row.from)?;
        check_identifier("transition.tool", &row.tool)?;
        check_identifier("transition.to", &row.to)?;
        transitions.push(Transition {
            from: row.from,
            tool: row.tool,
            to: row.to,
            guard: row.guard,
            priority: row.priority,
        });
    }

    let mut declared: HashSet<&str> = HashSet::new();
    for state in &states {
        if !declared.insert(state.id.as_str()) {
            return Err(SpecError::DuplicateState(state.id.clone()));
        }
    }
    if !declared.contains(raw.entry.as_str()) {
        return Err(SpecError::MissingEntry(raw.entry.clone()));
    }
    for transition in &transitions {
        if !declared.contains(transition.from.as_str()) {
            return Err(SpecError::UnknownState(transition.from.clone()));
        }
        if !declared.contains(transition.to.as_str()) {
            return Err(SpecError::UnknownState(transition.to.clone()));
        }
    }
    reject_duplicate_and_ambiguous(&transitions)?;

    states.sort_by(|left, right| left.id.cmp(&right.id));
    transitions.sort_by(|left, right| sort_key(left).cmp(&sort_key(right)));
    let canonical = encode(raw.version, &raw.entry, &states, &transitions)?;
    Ok(ValidatedTable {
        version: raw.version,
        entry: raw.entry,
        states,
        transitions,
        canonical,
    })
}

fn check_identifier(field: &'static str, value: &str) -> Result<(), SpecError> {
    let edge = value.starts_with(['.', '-']) || value.ends_with(['.', '-']);
    let valid = !edge && !value.is_empty() && value.bytes().all(|byte| IDENTIFIER_BYTES.contains(&byte));
    if valid {
        return Ok(());
    }
    Err(SpecError::InvalidName {
        field,
        value: value.to_string(),
    })
}

/// One row per `(from, tool, priority)`.
///
/// Two rows for one key mean either the same logical table written twice, which is two hashes for one
/// table, or two different successors, which means the successor is whatever order the rows happen to be
/// read in. Both are refused, and refusing them is also what makes the encoder's sort key total, so the
/// canonical bytes are unique per logical table.
fn reject_duplicate_and_ambiguous(transitions: &[Transition]) -> Result<(), SpecError> {
    let mut seen: HashMap<(&str, &str, Option<u32>), &Transition> = HashMap::new();
    for transition in transitions {
        let key = transition_key(transition);
        let Some(previous) = seen.get(&key) else {
            seen.insert(key, transition);
            continue;
        };
        if *previous == transition {
            return Err(duplicate_row(transition));
        }
        return Err(ambiguous_row(transition));
    }
    Ok(())
}

fn duplicate_row(transition: &Transition) -> SpecError {
    SpecError::DuplicateTransition {
        from: transition.from.clone(),
        tool: transition.tool.clone(),
        priority: transition.priority,
    }
}

fn ambiguous_row(transition: &Transition) -> SpecError {
    SpecError::AmbiguousTransition {
        from: transition.from.clone(),
        tool: transition.tool.clone(),
        priority: transition.priority,
    }
}

fn transition_key(transition: &Transition) -> (&str, &str, Option<u32>) {
    (
        transition.from.as_str(),
        transition.tool.as_str(),
        transition.priority,
    )
}

fn sort_key(transition: &Transition) -> (&str, &str, Option<u32>, &str, Option<&str>) {
    (
        transition.from.as_str(),
        transition.tool.as_str(),
        transition.priority,
        transition.to.as_str(),
        transition.guard.as_deref(),
    )
}

/// The canonical encoding of a validated table: the domain tag, then every field length-prefixed and
/// every collection sorted, so the bytes are a function of the graph rather than of the spelling of the
/// JSON it arrived in.
fn encode(
    version: u8,
    entry: &str,
    states: &[State],
    transitions: &[Transition],
) -> Result<Vec<u8>, SpecError> {
    let mut out = Vec::new();
    out.extend_from_slice(CANONICAL_TAG);
    out.push(version);
    push_str(&mut out, entry)?;
    push_len(&mut out, states.len())?;
    for state in states {
        push_str(&mut out, &state.id)?;
        out.push(u8::from(state.terminal));
        out.push(state.taint.tag());
        out.extend_from_slice(&state.visit_budget.to_le_bytes());
    }
    push_len(&mut out, transitions.len())?;
    for transition in transitions {
        push_str(&mut out, &transition.from)?;
        push_str(&mut out, &transition.tool)?;
        push_str(&mut out, &transition.to)?;
        push_optional_str(&mut out, transition.guard.as_deref())?;
        match transition.priority {
            Some(priority) => {
                out.push(1);
                out.extend_from_slice(&priority.to_le_bytes());
            }
            None => out.push(0),
        }
    }
    Ok(out)
}

/// A length as four little-endian bytes, or the table's own refusal when the length does not fit.
///
/// The conversion happens in [`crate::canonical`], where the pin encoder makes the same check, rather
/// than as an `as u32` cast: a cast would silently truncate, and a truncated length turns two different
/// tables into one encoding, which is exactly the property the hash is supposed to have. Validation
/// bounds every length well below the ceiling, so this error is unreachable for a table that reached
/// this function through [`parse`], and it still exists so the function cannot lie if that ever stops
/// being true.
fn push_len(out: &mut Vec<u8>, value: usize) -> Result<(), SpecError> {
    encode_len(out, value).map_err(unencodable)
}

fn push_str(out: &mut Vec<u8>, value: &str) -> Result<(), SpecError> {
    encode_str(out, value).map_err(unencodable)
}

fn unencodable(overflow: LengthOverflow) -> SpecError {
    SpecError::Unencodable {
        limit: overflow.limit,
        actual: overflow.actual,
    }
}

fn push_optional_str(out: &mut Vec<u8>, value: Option<&str>) -> Result<(), SpecError> {
    match value {
        Some(text) => {
            out.push(1);
            push_str(out, text)
        }
        None => {
            out.push(0);
            Ok(())
        }
    }
}

/// The bytes a table hash is taken over. Only a validated table has any.
pub fn canonical_bytes(table: &ValidatedTable) -> &[u8] {
    &table.canonical
}

/// The name of a validated table: `sha256` over its canonical bytes, as lowercase hex.
pub fn table_hash(table: &ValidatedTable) -> String {
    crate::hex(&Sha256::digest(canonical_bytes(table)))
}
