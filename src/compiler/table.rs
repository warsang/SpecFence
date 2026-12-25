//! The candidate table: the pinned catalog joined to a parsed plan.
//!
//! Every label here comes from the [`Lock`], never from the [`Plan`]: the plan names tools and orders
//! calls, and the pin says what those calls are. What this module refuses is as load-bearing as what it
//! emits — a tool the pin does not name, a name the pin gives two artifacts, a call the catalog denies,
//! and a state two labels arrive in are all refusals, because each of them would otherwise make the
//! emitted table say something no reviewed artifact says.

use super::{Plan, PlanStep, TABLE_VERSION, VISIT_BUDGET};
use crate::catalog::ToolLabels;
use crate::lock::{Lock, LockEntry};
use crate::spec::{self, Taint, ValidatedTable};
use serde::Serialize;
use std::collections::HashMap;
use std::fmt;

/// A compiled plan: the emitted bytes and the validated table those bytes are.
///
/// Both are carried because the verifier reads the table and the monitor executes the bytes, and
/// deriving one from the other at the call site is the step where they could stop being the same
/// artifact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Compiled {
    text: String,
    table: ValidatedTable,
}

impl Compiled {
    /// The emitted JSON, in the canonical order `spec` sorts into, so the plan's own step order cannot
    /// change the bytes.
    pub fn bytes(&self) -> &str {
        &self.text
    }

    /// The same bytes, parsed under the `spec` schema.
    pub fn table(&self) -> &ValidatedTable {
        &self.table
    }
}

/// Every way a plan can fail to become a table. These are the refusals that need the pin as well as the
/// plan, which is why they are separate from [`PlanError`](super::PlanError): nothing here can be discovered
/// by reading
/// the plan alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompileError {
    /// The pin does not name the tool, so no reviewed label exists for it. The pin is an allowlist.
    UnknownTool { tool: String },
    /// The pin names the tool under more than one artifact, so which label applies is undecidable.
    AmbiguousTool { tool: String },
    /// The catalogued call both reads untrusted bytes and carries bytes out. No node fits inside one
    /// call, so no table can mediate it and the catalog's own verdict is denial.
    DeniedTool { tool: String },
    /// Two calls with different labels arrive in one state, and one state carries one taint.
    AmbiguousTaint { state: String },
    /// The compiler emitted bytes the table schema refuses. Unreachable while the plan's own checks
    /// hold, and present so this function cannot claim a table it did not validate.
    Unrepresentable,
}

impl CompileError {
    pub fn code(&self) -> &'static str {
        match self {
            CompileError::UnknownTool { .. } => "COMPILE_UNKNOWN_TOOL",
            CompileError::AmbiguousTool { .. } => "COMPILE_AMBIGUOUS_TOOL",
            CompileError::DeniedTool { .. } => "COMPILE_TOOL_DENIED",
            CompileError::AmbiguousTaint { .. } => "COMPILE_AMBIGUOUS_TAINT",
            CompileError::Unrepresentable => "COMPILE_UNREPRESENTABLE",
        }
    }

    fn describe(&self) -> String {
        match self {
            CompileError::UnknownTool { tool } => format!(
                "no pinned tool is named {tool}: the plan composes the pin and cannot add to it"
            ),
            CompileError::AmbiguousTool { tool } => format!(
                "{tool} is pinned under more than one artifact, so the plan cannot say which label applies"
            ),
            CompileError::DeniedTool { tool } => format!(
                "{tool} reads untrusted bytes and carries data out in the same call, so it is denied and no node mediates it"
            ),
            CompileError::AmbiguousTaint { state } => format!(
                "state {state} is reached by calls with different labels, and a state carries one taint"
            ),
            CompileError::Unrepresentable => {
                "the compiler emitted a table the schema refuses, which is a defect here rather than in the plan"
                    .to_string()
            }
        }
    }
}

impl fmt::Display for CompileError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.describe())
    }
}

impl std::error::Error for CompileError {}

/// One step with the label the pin gave its tool.
struct Row<'a> {
    step: &'a PlanStep,
    taint: Taint,
}

/// Build the candidate table from a parsed plan and a pinned catalog.
///
/// Nothing here reads a label from the plan, because the plan has nowhere to write one: the taint of
/// every state is the pin's label for the call that arrives in it, and the entry state and any state no
/// call arrives in are pure. Two calls with different labels arriving in one state are refused rather
/// than joined, because one state carries one taint and picking either would let the plan's composition
/// decide a label.
///
/// No I/O: both inputs are already in memory, and the function has no path to open.
pub fn compile(plan: &Plan, pin: &Lock) -> Result<Compiled, CompileError> {
    let pinned = index(pin);
    let mut rows: Vec<Row> = Vec::with_capacity(plan.steps().len());
    for step in plan.steps() {
        let entry = resolve(&pinned, step)?;
        rows.push(Row {
            step,
            taint: taint_of(&step.tool, entry.labels)?,
        });
    }
    let taints = derive(&rows)?;
    let text = emit(plan, &taints)?;
    let table = spec::parse(&text).map_err(|_| CompileError::Unrepresentable)?;
    Ok(Compiled { text, table })
}

/// The pin's entries by tool name. A name is how a plan reaches a label, and a name under two artifacts
/// is two labels, which is why the map holds every entry rather than one.
fn index(pin: &Lock) -> HashMap<&str, Vec<&LockEntry>> {
    let mut by_name: HashMap<&str, Vec<&LockEntry>> = HashMap::new();
    for entry in pin.entries() {
        by_name.entry(entry.tool.as_str()).or_default().push(entry);
    }
    by_name
}

fn resolve<'a>(
    pinned: &HashMap<&str, Vec<&'a LockEntry>>,
    step: &PlanStep,
) -> Result<&'a LockEntry, CompileError> {
    let tool = step.tool();
    match pinned.get(tool).map(Vec::as_slice).unwrap_or_default() {
        [only] => Ok(only),
        [] => Err(CompileError::UnknownTool {
            tool: tool.to_string(),
        }),
        _ => Err(CompileError::AmbiguousTool {
            tool: tool.to_string(),
        }),
    }
}

/// The table's vocabulary for the catalog's two bits.
///
/// The dual case is a refusal here as well as in the catalog, and `tests/compiler.rs` pins the two
/// together by compiling one plan per bit combination and comparing this answer with the pin's verdict.
fn taint_of(tool: &str, labels: ToolLabels) -> Result<Taint, CompileError> {
    match (labels.reads_untrusted, labels.carries_data_out) {
        (false, false) => Ok(Taint::Pure),
        (true, false) => Ok(Taint::Source),
        (false, true) => Ok(Taint::Sink),
        (true, true) => Err(CompileError::DeniedTool {
            tool: tool.to_string(),
        }),
    }
}

fn derive<'a>(rows: &[Row<'a>]) -> Result<HashMap<&'a str, Taint>, CompileError> {
    let mut taints: HashMap<&str, Taint> = HashMap::with_capacity(rows.len());
    for row in rows {
        let merged = merge(taints.get(row.step.to_state()).copied(), row)?;
        taints.insert(row.step.to_state(), merged);
    }
    Ok(taints)
}

/// The taint a state carries once this row has arrived in it: the row's own taint the first time, and the
/// combination rule's answer every time after, which is a refusal unless both sides agree.
fn merge(known: Option<Taint>, row: &Row<'_>) -> Result<Taint, CompileError> {
    let Some(known) = known else {
        return Ok(row.taint);
    };
    known
        .join(row.taint)
        .ok_or_else(|| CompileError::AmbiguousTaint {
            state: row.step.to_state().to_string(),
        })
}

/// The table as it is written. The field names and their order are `spec`'s serialisation of a
/// validated table, so the bytes this produces and the bytes `spec` re-emits are the same bytes.
#[derive(Serialize)]
struct EmittedTable<'a> {
    version: u8,
    entry: &'a str,
    states: Vec<EmittedState<'a>>,
    transitions: Vec<EmittedTransition<'a>>,
}

#[derive(Serialize)]
struct EmittedState<'a> {
    id: &'a str,
    terminal: bool,
    taint: Taint,
    visit_budget: u32,
}

#[derive(Serialize)]
struct EmittedTransition<'a> {
    from: &'a str,
    tool: &'a str,
    to: &'a str,
}

fn emit(plan: &Plan, taints: &HashMap<&str, Taint>) -> Result<String, CompileError> {
    let mut states: Vec<EmittedState> = plan
        .states()
        .iter()
        .map(|state| EmittedState {
            id: state.id(),
            terminal: state.terminal(),
            taint: taints.get(state.id()).copied().unwrap_or(Taint::Pure),
            visit_budget: VISIT_BUDGET,
        })
        .collect();
    states.sort_by(|left, right| left.id.cmp(right.id));
    let mut transitions: Vec<EmittedTransition> = plan
        .steps()
        .iter()
        .map(|step| EmittedTransition {
            from: step.from_state(),
            tool: step.tool(),
            to: step.to_state(),
        })
        .collect();
    transitions.sort_by(|left, right| {
        (left.from, left.tool, left.to).cmp(&(right.from, right.tool, right.to))
    });
    let table = EmittedTable {
        version: TABLE_VERSION,
        entry: plan.entry(),
        states,
        transitions,
    };
    serde_json::to_string(&table).map_err(|_| CompileError::Unrepresentable)
}
