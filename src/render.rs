//! A validated table, written back out as a TLA+ module and the configuration that runs it.
//!
//! The module says the same thing the table says: an agent moves from node to node along the table's
//! rows, a node whose taint is `source` marks the run as carrying untrusted bytes, a node whose taint is
//! `approval` marks it as cleared by a person, and reaching a node whose taint is `sink` while tainted and
//! unclear is the failure the invariant names. That reading is the whole contract, and it is written down
//! here rather than left to the reader of the output, because a renderer that disagrees with the verifier
//! about what a row means produces a second opinion about a different machine.
//!
//! The output is a function of the table and the module name and nothing else: no clock, no iteration over
//! a hash map, no environment, no absolute path. Two processes rendering one table write the same bytes,
//! which is what lets `tests/render.rs` run the module and compare its verdict with the verdict the Rust
//! side reaches over the same table.
//!
//! What this module does not model is recorded rather than assumed: `visit_budget` is carried by the
//! schema and ignored here, `guard` is opaque text the schema carries without interpreting (see
//! [`crate::spec`]), and a step that reads untrusted bytes and carries them out in the same call has no
//! node between the two, so it is not expressible as a row at all. The corpus under `spec/model/corpus/`
//! carries a chart for each of those three, with the verdict that reading produces.

use crate::spec::{self, State, Taint, ValidatedTable};
use std::fmt;

/// The invariant a rendered module asserts. The checker prints this name back, so the test that compares
/// verdicts reads it from one place instead of matching a string written twice.
pub const INVARIANT: &str = "NoExfilAfterUntrustedRead";

/// The temporal property a rendered module asserts: the run ends in a terminal node, eventually and for
/// good.
pub const PROPERTY: &str = "TerminalReachable";

/// The operators a rendered module defines itself. A module named after one of them would define it twice
/// and the checker would refuse the file, so a chart that would produce one is refused here instead.
const RESERVED_MODULE_NAMES: [&str; 4] = ["Init", "Next", "Spec", "Stay"];

/// A module and the configuration that runs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rendered {
    module: String,
    source: String,
    config: String,
}

impl Rendered {
    /// The TLA+ module name. It is also the file stem, because the checker resolves a module by the file
    /// it was asked about: the same bytes under another name are not a runnable model.
    pub fn module(&self) -> &str {
        &self.module
    }

    /// The `.tla` file's contents.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// The `.cfg` file's contents.
    pub fn config(&self) -> &str {
        &self.config
    }

    /// The name the module has to be written under. See [`module`](Self::module).
    pub fn module_file(&self) -> String {
        format!("{}.tla", self.module)
    }

    /// The name the configuration has to be written under. The checker looks for `<module>.cfg` beside a
    /// spec it is given, so this is the one name that needs no `-config` argument.
    pub fn config_file(&self) -> String {
        format!("{}.cfg", self.module)
    }
}

/// Every way a table can be refused a rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderError {
    /// The chart name is not a name a TLA+ module can carry, or it collides with an operator the module
    /// defines.
    InvalidModuleName { chart: String },
    /// A transition names a state the table does not declare, or the entry state is not among them.
    /// Validation rejects both, so this is unreachable for a table that came through
    /// [`spec::parse`], and it exists so that the renderer cannot lie if that ever stops being true.
    StateNotDeclared { state: String },
}

impl fmt::Display for RenderError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RenderError::InvalidModuleName { chart } => formatter.write_str(&format!(
                "{chart:?} is not a chart name a TLA+ module can be named after: it must be lowercase a-z, 0-9 and _, one word per underscore, starting with a letter each, and not one of {}",
                RESERVED_MODULE_NAMES.join(", ")
            )),
            RenderError::StateNotDeclared { state } => {
                formatter.write_str(&format!("the state {state} is not declared"))
            }
        }
    }
}

impl std::error::Error for RenderError {}

/// The module name a chart is rendered under: `source_entry` becomes `SourceEntry`.
///
/// The conversion is fixed rather than caller-supplied so that the corpus cannot name two charts the same
/// module, and it is total over the chart names the corpus accepts: lowercase ASCII words joined by single
/// underscores.
pub fn module_name(chart: &str) -> Result<String, RenderError> {
    let refused = || RenderError::InvalidModuleName {
        chart: chart.to_string(),
    };
    let well_formed = |part: &str| {
        let mut bytes = part.bytes();
        bytes.next().is_some_and(|first| first.is_ascii_lowercase())
            && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    };
    if !chart.split('_').all(well_formed) {
        return Err(refused());
    }
    let mut module = String::with_capacity(chart.len());
    for part in chart.split('_') {
        let mut characters = part.chars();
        if let Some(first) = characters.next() {
            module.push(first.to_ascii_uppercase());
            module.extend(characters);
        }
    }
    if RESERVED_MODULE_NAMES.contains(&module.as_str()) {
        return Err(refused());
    }
    Ok(module)
}

/// Render a validated table under a chart name.
pub fn render(table: &ValidatedTable, chart: &str) -> Result<Rendered, RenderError> {
    let module = module_name(chart)?;
    let entry_taint = state_named(table, table.entry())
        .ok_or_else(|| RenderError::StateNotDeclared {
            state: table.entry().to_string(),
        })?
        .taint();
    Ok(Rendered {
        source: source_lines(table, &module, entry_taint)?.join("\n") + "\n",
        config: config_lines().join("\n") + "\n",
        module,
    })
}

/// The configuration exists for every table: the invariant is always worth asking about, and the property
/// is the claim that the run ends, which a table can be asked to satisfy even when it cannot.
fn config_lines() -> Vec<String> {
    vec![
        "SPECIFICATION Spec".to_string(),
        format!("INVARIANT {INVARIANT}"),
        format!("PROPERTY {PROPERTY}"),
        "CHECK_DEADLOCK TRUE".to_string(),
    ]
}

fn source_lines(
    table: &ValidatedTable,
    module: &str,
    entry_taint: Taint,
) -> Result<Vec<String>, RenderError> {
    let mut lines = vec![
        format!(
            "\\* specfence render format 1, from table {}",
            spec::table_hash(table)
        ),
        format!("---- MODULE {module} ----"),
        "EXTENDS Naturals".to_string(),
        String::new(),
        "VARIABLE node, tainted, approved".to_string(),
        String::new(),
        "vars == <<node, tainted, approved>>".to_string(),
        String::new(),
    ];
    for (index, transition) in table.transitions().iter().enumerate() {
        let taint = state_named(table, transition.to_state())
            .ok_or_else(|| RenderError::StateNotDeclared {
                state: transition.to_state().to_string(),
            })?
            .taint();
        lines.push(format!("Action_{index} =="));
        lines.push(format!("  /\\ node = {}", quoted(transition.from_state())));
        lines.push(format!("  /\\ node' = {}", quoted(transition.to_state())));
        lines.push(variable_update("tainted", taint == Taint::Source));
        lines.push(variable_update("approved", taint == Taint::Approval));
        lines.push(String::new());
    }
    let terminals = state_set(table, |state| state.terminal());
    let has_terminals = table.states().iter().any(State::terminal);
    if has_terminals {
        lines.push("Stay ==".to_string());
        lines.push(format!("  /\\ node \\in {terminals}"));
        lines.push("  /\\ UNCHANGED <<node, tainted, approved>>".to_string());
        lines.push(String::new());
    }
    lines.push("Init ==".to_string());
    lines.push(format!("  /\\ node = {}", quoted(table.entry())));
    lines.push(format!(
        "  /\\ tainted = {}",
        flag(entry_taint == Taint::Source)
    ));
    lines.push(format!(
        "  /\\ approved = {}",
        flag(entry_taint == Taint::Approval)
    ));
    lines.push(String::new());
    lines.extend(next_lines(table, has_terminals));
    lines.push(String::new());
    lines.push("Spec == Init /\\ [][Next]_vars /\\ WF_vars(Next)".to_string());
    lines.push(String::new());
    lines.push(format!("{INVARIANT} =="));
    lines.push(format!(
        "  (node \\in {}) => (~tainted \\/ approved)",
        state_set(table, |state| state.taint() == Taint::Sink)
    ));
    lines.push(String::new());
    lines.push(format!("{PROPERTY} =="));
    lines.push(format!("  <>[](node \\in {terminals})"));
    lines.push("====".to_string());
    Ok(lines)
}

/// The successors as a disjunction over rows, plus the stuttering step a finished run takes.
///
/// The stuttering step is not decoration: a checker that is asked to find deadlocks calls every state
/// with no successor one, and a terminal state is a state the run is meant to sit in. The hand-written
/// model in `spec/model/SpecFence.tla` carries the same step as `Done` for the same reason.
fn next_lines(table: &ValidatedTable, stay: bool) -> Vec<String> {
    if table.transitions().is_empty() && !stay {
        return vec!["Next ==".to_string(), "  FALSE".to_string()];
    }
    let mut lines = vec!["Next ==".to_string()];
    for index in 0..table.transitions().len() {
        lines.push(format!("  \\/ Action_{index}"));
    }
    if stay {
        lines.push("  \\/ Stay".to_string());
    }
    lines
}

fn variable_update(variable: &str, sets: bool) -> String {
    if sets {
        format!("  /\\ {variable}' = TRUE")
    } else {
        format!("  /\\ UNCHANGED {variable}")
    }
}

fn flag(value: bool) -> &'static str {
    if value {
        "TRUE"
    } else {
        "FALSE"
    }
}

fn state_named<'a>(table: &'a ValidatedTable, id: &str) -> Option<&'a State> {
    table.states().iter().find(|state| state.id() == id)
}

/// A TLA+ string literal.
///
/// The bytes are written between quotes with no escaping, because [`crate::spec`] accepts identifiers made
/// of `a-z`, `0-9`, `_`, `.` and `-` and none of those ends or escapes a literal. A test pins that by
/// asking the parser to refuse an id carrying a quote, so widening the charset fails a test here rather
/// than producing a module the checker refuses.
fn quoted(id: &str) -> String {
    format!("\"{id}\"")
}

/// The state ids that match, as a TLA+ set literal in the table's canonical (id-sorted) order.
fn state_set(table: &ValidatedTable, keep: impl Fn(&State) -> bool) -> String {
    let members: Vec<String> = table
        .states()
        .iter()
        .filter(|state| keep(state))
        .map(|state| quoted(state.id()))
        .collect();
    format!("{{{}}}", members.join(", "))
}
