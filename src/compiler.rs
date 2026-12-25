//! The compiler: a plan parsed into a bounded form, then a candidate table built from it and a pin.
//!
//! The two stages hold opposite trust. [`parse`] reads a plan, which is attacker-controlled even though
//! the user wrote the prompt, because the planner that produced the plan may have been injected: it
//! reads it into [`Plan`], a bounded structure that has no label in it anywhere. [`compile`] then joins
//! that structure to a pinned [`Lock`], and every label the emitted table carries comes from the pin.
//! The plan chooses how labelled calls are composed; the pin decides what each call is, and nothing in
//! the plan's grammar can write a label, a trust bit or a sanitisation claim.
//!
//! Neither stage judges the graph. [`compile`] emits a candidate table that `spec::parse` accepts and
//! stops there, so construction and verification can be tested apart.

mod scan;
mod table;

use scan::{scan, Fields, Node};
pub use table::{compile, CompileError, Compiled};

use std::collections::{HashMap, HashSet};
use std::fmt;

/// The plan schema this module reads. A plan naming another version is refused rather than guessed at,
/// because a later schema may mean something different by a field this one accepts.
pub const PLAN_VERSION: u8 = 1;

/// The table schema version the emitted bytes declare. It is `spec`'s version, written by the compiler
/// rather than read from the plan: the plan's `version` names the plan's grammar, not the table's.
pub const TABLE_VERSION: u8 = 1;

/// The largest plan, in bytes, that [`parse`] will look at. A caller that reads a file has to enforce
/// this while reading, by reading at most one byte past it; the limit here is checked before the first
/// token is parsed, so an oversized document costs one buffer and no parse.
pub const MAX_PLAN_BYTES: usize = 64 * 1024;

/// How deeply a plan may nest containers. A plan's own shape is three deep (object, array, object), so
/// this bound leaves room for a schema that grows and still refuses a document nested past a screen.
///
/// The bound belongs to the scan rather than to a check afterwards, because a recursive descent into a
/// document nested a hundred thousand deep overflows the stack before any later check can run.
pub const MAX_PLAN_DEPTH: u32 = 8;

/// The most states a plan may declare. A larger plan is refused rather than truncated, because a
/// truncated plan is a different plan from the one the user approved.
pub const MAX_PLAN_STATES: usize = 256;

/// The most steps a plan may order. See [`MAX_PLAN_STATES`].
pub const MAX_PLAN_STEPS: usize = 1024;

/// The longest name a plan may write. `spec` bounds a name's alphabet but not its length, and the
/// monitor logs names, so the bound is enforced here instead of carried into every later component.
pub const MAX_NAME_BYTES: usize = 64;

/// The visit budget written on every state. It is a compiler constant, not a plan field: the record's
/// caps are compiled in, so a planner cannot widen the resource bound it runs under.
pub const VISIT_BUDGET: u32 = 1;

/// The bytes a name may be written with, equal to the set `spec` accepts so a plan that parses here
/// cannot fail the table schema later.
const NAME_BYTES: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789_.-";

const PLAN_KEYS: [&str; 4] = ["version", "entry", "states", "steps"];
const STATE_KEYS: [&str; 2] = ["id", "terminal"];
const STEP_KEYS: [&str; 3] = ["from", "tool", "to"];

/// A state of a parsed plan: a name and whether the run stops there.
///
/// The fields are private and there is no `Deserialize` impl, so a `PlanState` is only ever part of a
/// [`Plan`] that [`parse`] returned. That is what keeps a label out of it: the type has no field to put
/// one in.
///
/// ```compile_fail
/// let state = specfence::compiler::PlanState { id: "start".to_string(), terminal: true };
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanState {
    id: String,
    terminal: bool,
}

impl PlanState {
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Whether the agent stops in this state. A plan may stop early; it cannot widen what a call does.
    pub fn terminal(&self) -> bool {
        self.terminal
    }
}

/// One ordered step of a plan: the state it leaves, the tool it calls, the state it arrives in.
///
/// There is no label, no trust bit and no priority here. A step is a composition of one catalogued call,
/// and the call's meaning belongs to the pin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanStep {
    from: String,
    tool: String,
    to: String,
}

impl PlanStep {
    pub fn from_state(&self) -> &str {
        &self.from
    }

    pub fn tool(&self) -> &str {
        &self.tool
    }

    pub fn to_state(&self) -> &str {
        &self.to
    }
}

/// A plan that passed [`parse`]. The only type [`compile`] accepts, so no table is ever built from a
/// structure this module did not bound.
///
/// ```compile_fail
/// let json = "{}";
/// let plan: specfence::compiler::Plan = serde_json::from_str(json).expect("a Plan is built by parse");
/// ```
///
/// ```compile_fail
/// let plan = specfence::compiler::Plan {
///     version: 1,
///     entry: "start".to_string(),
///     states: Vec::new(),
///     steps: Vec::new(),
/// };
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    version: u8,
    entry: String,
    states: Vec<PlanState>,
    steps: Vec<PlanStep>,
}

impl Plan {
    /// The plan schema version, which [`parse`] guarantees is [`PLAN_VERSION`].
    pub fn version(&self) -> u8 {
        self.version
    }

    pub fn entry(&self) -> &str {
        &self.entry
    }

    /// Every state, in the order the plan declared them. Nothing downstream may depend on that order,
    /// which is why [`compile`] sorts before it emits.
    pub fn states(&self) -> &[PlanState] {
        &self.states
    }

    /// Every step, in the order the plan declared them. See [`states`](Self::states).
    pub fn steps(&self) -> &[PlanStep] {
        &self.steps
    }
}

/// Every way a plan can be refused, and every code is part of the public surface: a session denies with
/// one of these strings and nothing else. The variants carry the offending name or field because a
/// planner that is told which field it got wrong can repair it without seeing a parser's internal text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanError {
    TooLarge { limit: usize, actual: usize },
    TooDeep { limit: u32 },
    Malformed,
    DuplicateKey { field: String },
    UnknownField(String),
    WrongType { field: &'static str },
    MissingField { field: &'static str },
    InvalidName { field: &'static str, value: String },
    UnsupportedVersion { found: u64 },
    TooManyStates { limit: usize, actual: usize },
    TooManySteps { limit: usize, actual: usize },
    DuplicateState(String),
    MissingEntry(String),
    UnknownState(String),
    DuplicateStep { from: String, tool: String },
    AmbiguousStep { from: String, tool: String },
}

impl PlanError {
    pub fn code(&self) -> &'static str {
        match self {
            PlanError::TooLarge { .. } => "PLAN_TOO_LARGE",
            PlanError::TooDeep { .. } => "PLAN_TOO_DEEP",
            PlanError::Malformed => "PLAN_MALFORMED",
            PlanError::DuplicateKey { .. } => "PLAN_DUPLICATE_KEY",
            PlanError::UnknownField(_) => "PLAN_UNKNOWN_FIELD",
            PlanError::WrongType { .. } => "PLAN_WRONG_TYPE",
            PlanError::MissingField { .. } => "PLAN_MISSING_FIELD",
            PlanError::InvalidName { .. } => "PLAN_INVALID_NAME",
            PlanError::UnsupportedVersion { .. } => "PLAN_UNSUPPORTED_VERSION",
            PlanError::TooManyStates { .. } => "PLAN_TOO_MANY_STATES",
            PlanError::TooManySteps { .. } => "PLAN_TOO_MANY_STEPS",
            PlanError::DuplicateState(_) => "PLAN_DUPLICATE_STATE",
            PlanError::MissingEntry(_) => "PLAN_MISSING_ENTRY",
            PlanError::UnknownState(_) => "PLAN_UNKNOWN_STATE",
            PlanError::DuplicateStep { .. } => "PLAN_DUPLICATE_STEP",
            PlanError::AmbiguousStep { .. } => "PLAN_AMBIGUOUS_STEP",
        }
    }

    fn describe(&self) -> String {
        match self {
            PlanError::TooLarge { limit, actual } => {
                format!("the plan is {actual} bytes, over the {limit} byte limit")
            }
            PlanError::TooDeep { limit } => format!("the plan nests deeper than {limit} containers"),
            PlanError::Malformed => "the plan is not a JSON document of the shape the schema names".to_string(),
            PlanError::DuplicateKey { field } => {
                format!("the plan writes the key {field} twice in one object, so one of the two is silent")
            }
            PlanError::UnknownField(field) => format!("the plan carries a field the schema does not name: {field}"),
            PlanError::WrongType { field } => {
                format!("the field {field} is not the JSON type the plan schema names for it")
            }
            PlanError::MissingField { field } => format!("the plan does not carry the field {field}"),
            PlanError::InvalidName { field, value } => format!(
                "{field} {value:?} is not a name: it is at most {MAX_NAME_BYTES} bytes of a-z, 0-9, _ and . and -"
            ),
            PlanError::UnsupportedVersion { found } => {
                format!("plan version {found} is not version {PLAN_VERSION}")
            }
            PlanError::TooManyStates { limit, actual } => {
                format!("the plan declares {actual} states, over the {limit} state limit")
            }
            PlanError::TooManySteps { limit, actual } => {
                format!("the plan orders {actual} steps, over the {limit} step limit")
            }
            PlanError::DuplicateState(id) => format!("the plan declares the state {id} twice"),
            PlanError::MissingEntry(id) => format!("the entry state {id} is not declared"),
            PlanError::UnknownState(id) => format!("a step names an undeclared state: {id}"),
            PlanError::DuplicateStep { from, tool } => {
                format!("the plan orders the call {tool} from {from} twice onto one successor")
            }
            PlanError::AmbiguousStep { from, tool } => format!(
                "the plan orders the call {tool} from {from} onto two successors, so the successor is undefined"
            ),
        }
    }
}

impl fmt::Display for PlanError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.describe())
    }
}

impl std::error::Error for PlanError {}

/// Read a plan into the bounded form, or refuse it with a static code.
///
/// The steps run in the order that lets the first thing an attacker controls be the last thing that
/// decides the outcome: the size bound, then the scan that owns nesting and repeated keys, then the key
/// set at every level, then the typed shape, then names, then the step graph.
///
/// ```
/// let source = r#"{"version": 1, "entry": "start",
///   "states": [{"id": "start", "terminal": false}, {"id": "done", "terminal": true}],
///   "steps": [{"from": "start", "tool": "fs.read", "to": "done"}]}"#;
/// let plan = specfence::compiler::parse(source).expect("a bounded plan");
/// assert_eq!(plan.entry(), "start");
/// assert_eq!(plan.steps()[0].tool(), "fs.read");
/// ```
pub fn parse(input: &str) -> Result<Plan, PlanError> {
    if input.len() > MAX_PLAN_BYTES {
        return Err(PlanError::TooLarge {
            limit: MAX_PLAN_BYTES,
            actual: input.len(),
        });
    }
    read_plan(scan(input)?)
}

fn read_plan(node: Node) -> Result<Plan, PlanError> {
    let mut fields = Fields::take(node, &PLAN_KEYS)?;
    let version = fields.unsigned("version")?;
    if version != u64::from(PLAN_VERSION) {
        return Err(PlanError::UnsupportedVersion { found: version });
    }
    let entry = fields.string("entry")?;
    check_name("entry", &entry)?;
    let states = read_states(fields.array("states")?)?;
    let steps = read_steps(fields.array("steps")?)?;
    check_references(&entry, &states, &steps)?;
    Ok(Plan {
        version: PLAN_VERSION,
        entry,
        states,
        steps,
    })
}

fn read_states(nodes: Vec<Node>) -> Result<Vec<PlanState>, PlanError> {
    if nodes.len() > MAX_PLAN_STATES {
        return Err(PlanError::TooManyStates {
            limit: MAX_PLAN_STATES,
            actual: nodes.len(),
        });
    }
    let mut states = Vec::with_capacity(nodes.len());
    let mut declared: HashSet<String> = HashSet::with_capacity(nodes.len());
    for node in nodes {
        let mut fields = Fields::take(node, &STATE_KEYS)?;
        let id = fields.string("id")?;
        check_name("id", &id)?;
        let terminal = fields.boolean("terminal")?;
        if !declared.insert(id.clone()) {
            return Err(PlanError::DuplicateState(id));
        }
        states.push(PlanState { id, terminal });
    }
    Ok(states)
}

fn read_steps(nodes: Vec<Node>) -> Result<Vec<PlanStep>, PlanError> {
    if nodes.len() > MAX_PLAN_STEPS {
        return Err(PlanError::TooManySteps {
            limit: MAX_PLAN_STEPS,
            actual: nodes.len(),
        });
    }
    let mut steps = Vec::with_capacity(nodes.len());
    for node in nodes {
        let mut fields = Fields::take(node, &STEP_KEYS)?;
        let from = fields.string("from")?;
        let tool = fields.string("tool")?;
        let to = fields.string("to")?;
        check_name("from", &from)?;
        check_name("tool", &tool)?;
        check_name("to", &to)?;
        steps.push(PlanStep { from, tool, to });
    }
    Ok(steps)
}

/// The name rule. It is `spec`'s rule with a length bound added here, and `tests/compiler.rs` pins the
/// two together by asking the table schema to judge every case this function accepts or refuses.
fn check_name(field: &'static str, value: &str) -> Result<(), PlanError> {
    let edge = value.starts_with(['.', '-']) || value.ends_with(['.', '-']);
    let bounded = !edge && !value.is_empty() && value.len() <= MAX_NAME_BYTES;
    if bounded && value.bytes().all(|byte| NAME_BYTES.contains(&byte)) {
        return Ok(());
    }
    Err(PlanError::InvalidName {
        field,
        value: value.to_string(),
    })
}

fn check_references(
    entry: &str,
    states: &[PlanState],
    steps: &[PlanStep],
) -> Result<(), PlanError> {
    let declared: HashSet<&str> = states.iter().map(PlanState::id).collect();
    if !declared.contains(entry) {
        return Err(PlanError::MissingEntry(entry.to_string()));
    }
    let mut seen: HashMap<(&str, &str), &PlanStep> = HashMap::with_capacity(steps.len());
    for step in steps {
        for state in [&step.from, &step.to] {
            if !declared.contains(state.as_str()) {
                return Err(PlanError::UnknownState(state.clone()));
            }
        }
        if let Some(previous) = seen.insert((step.from.as_str(), step.tool.as_str()), step) {
            return Err(repeated_step(previous, step));
        }
    }
    Ok(())
}

fn repeated_step(previous: &PlanStep, step: &PlanStep) -> PlanError {
    let from = step.from.clone();
    let tool = step.tool.clone();
    if previous.to == step.to {
        return PlanError::DuplicateStep { from, tool };
    }
    PlanError::AmbiguousStep { from, tool }
}
