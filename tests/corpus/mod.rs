//! The machinery the render tests share: the corpus, the Rust decision procedure, and the checker.
//!
//! It lives in a directory rather than in a test file because Cargo treats every `tests/*.rs` as a test
//! binary and every `tests/*/mod.rs` as something a test file includes. The manifest is read from disk
//! rather than embedded so that a chart added without a manifest entry is a failure rather than a table
//! nobody checks.

use serde::Deserialize;
use sha2::{Digest, Sha256};
use specfence::render::{self, Rendered};
use specfence::spec::{self, State, Taint, ValidatedTable};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The corpus, relative to the crate root.
pub const CORPUS: &str = "spec/model/corpus";

/// The switch that makes a missing checker a failure instead of a report.
pub const REQUIRE_ENV: &str = "SPECFENCE_CORPUS";

/// The switch a child process is started with, so that one test can render the corpus twice.
pub const CHILD_ENV: &str = "SPECFENCE_RENDER_CHILD";

/// The line the child prints so the parent can compare digests without parsing a test report.
pub const CHILD_MARKER: &str = "rendered-corpus-digest: ";

/// What running a rendered model can end in.
///
/// The three the issue names, plus the outcome the rendered configuration makes reachable: a table can
/// explore forever without ever reaching a terminal node, and the checker reports that as a violated
/// temporal property with its own exit status rather than as a deadlock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Verdict {
    #[serde(rename = "holds")]
    Holds,
    #[serde(rename = "violated")]
    Violated,
    #[serde(rename = "deadlocked")]
    Deadlocked,
    #[serde(rename = "livelocked")]
    Livelocked,
}

impl Verdict {
    fn label(self) -> &'static str {
        match self {
            Verdict::Holds => "holds",
            Verdict::Violated => "violated",
            Verdict::Deadlocked => "deadlocked",
            Verdict::Livelocked => "livelocked",
        }
    }
}

impl std::fmt::Display for Verdict {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.label())
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Chart {
    pub chart: String,
    pub table: String,
    pub rust: Verdict,
    pub model: Verdict,
    #[serde(default)]
    pub note: Option<String>,
}

impl Chart {
    /// The chart's name and the note the manifest records with it, so a failure message says why the
    /// chart exists as well as which one it is.
    pub fn describe(&self) -> String {
        match &self.note {
            Some(note) => format!("{} ({note})", self.chart),
            None => self.chart.clone(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct Manifest {
    pub schema: u32,
    pub render_digest: String,
    pub charts: Vec<Chart>,
}

/// One row of the table as the exploration reads it: where it goes and what entering that node sets.
#[derive(Debug, Clone, Copy)]
struct Edge {
    to: usize,
    tainted: bool,
    approved: bool,
}

/// A node of the explored graph: where the run is and what it is carrying.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Node {
    state: usize,
    tainted: bool,
    approved: bool,
}

pub fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

pub fn corpus() -> PathBuf {
    root().join(CORPUS)
}

pub fn corpus_file(name: &str) -> PathBuf {
    corpus().join(name)
}

pub fn manifest() -> Manifest {
    let path = corpus_file("corpus.json");
    let text = fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{} is not readable: {error}", path.display()));
    serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("{} is not a manifest: {error}", path.display()))
}

pub fn chart_named(name: &str) -> Chart {
    manifest()
        .charts
        .into_iter()
        .find(|chart| chart.chart == name)
        .unwrap_or_else(|| panic!("the corpus carries no {name} chart"))
}

pub fn table_of(chart: &Chart) -> ValidatedTable {
    let path = corpus().join("tables").join(&chart.table);
    let text = fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{} is not readable: {error}", path.display()));
    spec::parse(&text).unwrap_or_else(|error| {
        panic!(
            "{} is not a valid table: {} ({})",
            path.display(),
            error,
            error.code()
        )
    })
}

pub fn render_of(chart: &Chart) -> Rendered {
    render::render(&table_of(chart), &chart.chart)
        .unwrap_or_else(|error| panic!("chart {} does not render: {error}", chart.describe()))
}

pub fn render_corpus(charts: &[Chart]) -> Vec<(String, Rendered)> {
    charts
        .iter()
        .map(|chart| (chart.chart.clone(), render_of(chart)))
        .collect()
}

/// One digest over every rendered module and configuration, in chart-name order.
///
/// Chart name, then source, then config, each followed by a NUL, so that moving a byte from one field into
/// the next cannot leave the digest unchanged.
pub fn corpus_digest(rendered: &[(String, Rendered)]) -> String {
    let mut ordered: Vec<&(String, Rendered)> = rendered.iter().collect();
    ordered.sort_by(|left, right| left.0.cmp(&right.0));
    let mut hasher = Sha256::new();
    for (chart, rendered) in ordered {
        for part in [chart.as_str(), rendered.source(), rendered.config()] {
            hasher.update(part.as_bytes());
            hasher.update([0u8]);
        }
    }
    specfence::hex(&hasher.finalize())
}

/// The verdict the Rust side reaches over a table.
///
/// This stands in for the verifier that issues #11 to #15 own: it reads the table the way
/// [`specfence::render`] documents, explores every reachable (node, tainted, approved) triple, and asks
/// three questions in the order the checker asks them. Safety and dead ends are found during the search,
/// so they come first; the temporal property is decided at the end of the search, so it comes last. A chart
/// that could reach two of the three would make the reported verdict depend on the checker's search order,
/// so the corpus keeps them apart and a test enforces it.
///
/// The ceiling is the corpus: this walks a handful of states, models no visit budget, no guard and no
/// depth cap, and it is not the verifier.
pub fn rust_verdict(table: &ValidatedTable) -> Verdict {
    let states = table.states();
    let index = state_index(table);
    let mut successors: Vec<Vec<Edge>> = vec![Vec::new(); states.len()];
    for transition in table.transitions() {
        let to = index[transition.to_state()];
        let taint = states[to].taint();
        successors[index[transition.from_state()]].push(Edge {
            to,
            tainted: taint == Taint::Source,
            approved: taint == Taint::Approval,
        });
    }
    let entry_taint = states[index[table.entry()]].taint();
    let start = Node {
        state: index[table.entry()],
        tainted: entry_taint == Taint::Source,
        approved: entry_taint == Taint::Approval,
    };
    let mut reached: HashSet<Node> = HashSet::new();
    let mut queue: VecDeque<Node> = VecDeque::new();
    reached.insert(start);
    queue.push_back(start);
    let mut violated = false;
    let mut deadlocked = false;
    while let Some(node) = queue.pop_front() {
        let state = &states[node.state];
        violated |= state.taint() == Taint::Sink && node.tainted && !node.approved;
        deadlocked |= !state.terminal() && successors[node.state].is_empty();
        for edge in &successors[node.state] {
            let next = advance(node, edge);
            if reached.insert(next) {
                queue.push_back(next);
            }
        }
    }
    if violated {
        return Verdict::Violated;
    }
    if deadlocked {
        return Verdict::Deadlocked;
    }
    let reachable: BTreeSet<usize> = reached.iter().map(|node| node.state).collect();
    if reaches_a_cycle(states, &state_edges(table), &reachable) {
        return Verdict::Livelocked;
    }
    Verdict::Holds
}

fn advance(node: Node, edge: &Edge) -> Node {
    Node {
        state: edge.to,
        tainted: node.tainted || edge.tainted,
        approved: node.approved || edge.approved,
    }
}

fn state_index(table: &ValidatedTable) -> HashMap<&str, usize> {
    table
        .states()
        .iter()
        .enumerate()
        .map(|(position, state)| (state.id(), position))
        .collect()
}

/// The table read as a graph, for the questions that do not depend on what a run carries.
fn state_edges(table: &ValidatedTable) -> Vec<Vec<usize>> {
    let index = state_index(table);
    let mut edges: Vec<Vec<usize>> = vec![Vec::new(); table.states().len()];
    for row in table.transitions() {
        edges[index[row.from_state()]].push(index[row.to_state()]);
    }
    edges
}

fn reachable_states(table: &ValidatedTable) -> BTreeSet<usize> {
    let edges = state_edges(table);
    let entry = state_index(table)[table.entry()];
    let mut reachable: BTreeSet<usize> = BTreeSet::from([entry]);
    let mut queue: VecDeque<usize> = VecDeque::from([entry]);
    while let Some(state) = queue.pop_front() {
        for &next in &edges[state] {
            if reachable.insert(next) {
                queue.push_back(next);
            }
        }
    }
    reachable
}

/// Whether a non-terminal state can reach itself.
///
/// A cycle that runs entirely through terminal states keeps the property true, so it is not a liveness
/// failure; a cycle that touches a non-terminal one is, because the run can go round it forever and never
/// settle. A dead end is not a cycle, and it is reported as a deadlock instead.
fn reaches_a_cycle(states: &[State], edges: &[Vec<usize>], reachable: &BTreeSet<usize>) -> bool {
    reachable
        .iter()
        .filter(|&&state| !states[state].terminal())
        .any(|&origin| can_return_to(edges, origin))
}

fn can_return_to(edges: &[Vec<usize>], origin: usize) -> bool {
    let mut stack: Vec<usize> = edges[origin].clone();
    let mut visited: HashSet<usize> = HashSet::new();
    while let Some(state) = stack.pop() {
        if state == origin {
            return true;
        }
        if visited.insert(state) {
            stack.extend(edges[state].iter().copied());
        }
    }
    false
}

pub fn has_a_dead_end(table: &ValidatedTable) -> bool {
    let edges = state_edges(table);
    let reachable = reachable_states(table);
    table.states().iter().enumerate().any(|(position, state)| {
        !state.terminal() && edges[position].is_empty() && reachable.contains(&position)
    })
}

pub fn has_a_cycle_of_non_terminals(table: &ValidatedTable) -> bool {
    reaches_a_cycle(
        table.states(),
        &state_edges(table),
        &reachable_states(table),
    )
}

/// The states that match, as the TLA+ set literal a rendered module should carry for them.
pub fn set_of(table: &ValidatedTable, keep: impl Fn(&State) -> bool) -> String {
    let members: Vec<String> = table
        .states()
        .iter()
        .filter(|state| keep(state))
        .map(|state| format!("\"{}\"", state.id()))
        .collect();
    format!("{{{}}}", members.join(", "))
}

/// The model checker, as the module `node` runs from.
pub struct Checker {
    module: PathBuf,
}

/// Find the checker, or say why it is not there.
///
/// This is the one place the corpus reaches for a tool the crate does not depend on.
/// `SPECFENCE_EVERYSTATE` points at the module directly, for a machine that installed it elsewhere.
fn checker() -> Result<Checker, String> {
    let module = match std::env::var("SPECFENCE_EVERYSTATE") {
        Ok(path) => PathBuf::from(path),
        Err(_) => root().join("node_modules/everystate/bin/everystate.mjs"),
    };
    if !module.is_file() {
        return Err(format!("{} is not a file", module.display()));
    }
    match Command::new("node").arg("--version").output() {
        Ok(output) if output.status.success() => Ok(Checker { module }),
        Ok(output) => Err(format!(
            "node --version exited {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )),
        Err(error) => Err(format!("node is not on PATH: {error}")),
    }
}

/// The checker, or a report that the tests which need it did not run.
pub fn checker_or_report() -> Option<Checker> {
    match checker() {
        Ok(found) => Some(found),
        Err(reason) => {
            report_missing(&reason);
            None
        }
    }
}

fn report_missing(reason: &str) {
    let message = format!(
        "not run: the differential corpus needs a model checker and {reason}. Install it with `npm ci`, \
         or point SPECFENCE_EVERYSTATE at everystate's module."
    );
    if std::env::var(REQUIRE_ENV).is_ok_and(|value| value == "require") {
        panic!("{message} ({REQUIRE_ENV}=require)");
    }
    eprintln!("{message}");
}

pub fn scratch_dir(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("specfence-render-{}-{test}", std::process::id()));
    fs::create_dir_all(&dir)
        .unwrap_or_else(|error| panic!("{} is not writable: {error}", dir.display()));
    dir
}

pub fn clean(dir: &Path) {
    if let Err(error) = fs::remove_dir_all(dir) {
        eprintln!("{} was left behind: {error}", dir.display());
    }
}

/// Write one rendered model and run it, mapping the run to a verdict.
pub fn check(checker: &Checker, rendered: &Rendered, dir: &Path) -> Result<Verdict, String> {
    let module = dir.join(rendered.module_file());
    let config = dir.join(rendered.config_file());
    fs::write(&module, rendered.source())
        .map_err(|error| format!("{} is not writable: {error}", module.display()))?;
    fs::write(&config, rendered.config())
        .map_err(|error| format!("{} is not writable: {error}", config.display()))?;
    let output = Command::new("node")
        .arg(&checker.module)
        .arg(&module)
        .arg("-config")
        .arg(&config)
        .output()
        .map_err(|error| format!("the checker did not start: {error}"))?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    verdict_of(output.status.code(), &text).map_err(|reason| format!("{reason}\n{text}"))
}

/// Read a checker run's exit status and output as the verdict it reports.
///
/// The statuses are the ones the checker documents and the ones the `spec model` job already asserts: 0 for
/// a completed exploration, 12 for a violated invariant, 11 for a deadlock and 13 for a violated temporal
/// property. Each is confirmed against the text too, because a status alone would let a spec that failed to
/// parse pass as one that held.
fn verdict_of(code: Option<i32>, text: &str) -> Result<Verdict, String> {
    match code {
        Some(0) if text.contains("No error has been found") => Ok(Verdict::Holds),
        Some(11) if text.contains("Deadlock reached") => Ok(Verdict::Deadlocked),
        Some(12) if violated(text, render::INVARIANT) && text.contains("State 1:") => {
            Ok(Verdict::Violated)
        }
        Some(13) if violated(text, render::PROPERTY) => Ok(Verdict::Livelocked),
        Some(other) => Err(format!(
            "the checker exited {other}, which is not an outcome the corpus knows"
        )),
        None => Err("the checker printed no exit status".to_string()),
    }
}

fn violated(text: &str, name: &str) -> bool {
    text.contains(name) && text.contains("violated")
}
