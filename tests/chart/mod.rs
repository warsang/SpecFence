//! The chart under construction, and the questions every verifier test asks of one.
//!
//! These live here rather than in the test file for the reason `tests/support/mod.rs` gives: a
//! fixture written twice has room to drift. They are also why `tests/verifier.rs` stays short
//! enough to read: the builders are a page of code no test is about.

use crate::tools::{READ_EMAIL, REQUEST_APPROVAL, SEND_EMAIL};
use specfence::spec;
use specfence::verifier::{verify_json, Rejection, Report};

/// A chart under construction. Written as a builder because a table is mostly structure and a test
/// that spells the JSON by hand is a test nobody can read.
pub struct Chart {
    entry: &'static str,
    states: Vec<String>,
    transitions: Vec<String>,
}

impl Chart {
    pub fn new(entry: &'static str) -> Chart {
        Chart {
            entry,
            states: Vec::new(),
            transitions: Vec::new(),
        }
    }

    pub fn state(mut self, id: &str, taint: &str, terminal: bool, budget: u32) -> Chart {
        self.states.push(format!(
            "{{\"id\": \"{id}\", \"terminal\": {terminal}, \"taint\": \"{taint}\", \"visit_budget\": {budget}}}"
        ));
        self
    }

    pub fn edge(mut self, from: &str, tool: &str, to: &str) -> Chart {
        self.transitions.push(format!(
            "{{\"from\": \"{from}\", \"tool\": \"{tool}\", \"to\": \"{to}\"}}"
        ));
        self
    }

    pub fn guarded(mut self, from: &str, tool: &str, to: &str, guard: &str, priority: u32) -> Chart {
        self.transitions.push(format!(
            "{{\"from\": \"{from}\", \"tool\": \"{tool}\", \"to\": \"{to}\", \"guard\": \"{guard}\", \"priority\": {priority}}}"
        ));
        self
    }

    pub fn json(&self) -> String {
        format!(
            "{{\"version\": 1, \"entry\": \"{}\", \"states\": [{}], \"transitions\": [{}]}}",
            self.entry,
            self.states.join(", "),
            self.transitions.join(", ")
        )
    }
}

/// The safe fixture: a read, an approval, a send. The same shape as `SpecFence.Safe.cfg`.
pub fn safe() -> Chart {
    Chart::new("start")
        .state("start", "pure", false, 1)
        .state("read", "source", false, 1)
        .state("approval", "approval", false, 1)
        .state("send", "sink", false, 1)
        .state("done", "pure", true, 1)
        .edge("start", READ_EMAIL, "read")
        .edge("read", REQUEST_APPROVAL, "approval")
        .edge("approval", SEND_EMAIL, "send")
        .edge("send", "finish", "done")
}

/// The unsafe fixture: the same chart with the approval step skipped. `SendFromTainted` in the
/// model, and `SpecFence.Unsafe.cfg` is the configuration that finds it.
pub fn unsafe_chart() -> Chart {
    Chart::new("start")
        .state("start", "pure", false, 1)
        .state("read", "source", false, 1)
        .state("send", "sink", false, 1)
        .state("done", "pure", true, 1)
        .edge("start", READ_EMAIL, "read")
        .edge("read", SEND_EMAIL, "send")
        .edge("send", "finish", "done")
}

/// The report a chart has to earn.
pub fn accepted(json: &str) -> Report {
    match verify_json(json) {
        Ok(report) => report,
        Err(rejections) => panic!("expected an accepted chart: {rejections:?}"),
    }
}

/// The rejections a chart has to earn.
pub fn rejected(json: &str) -> Vec<Rejection> {
    match verify_json(json) {
        Err(rejections) => rejections,
        Ok(report) => panic!("expected a rejection, got {report:?}"),
    }
}

pub fn first(rejections: &[Rejection], code: &str) -> Rejection {
    rejections
        .iter()
        .find(|rejection| rejection.code() == code)
        .cloned()
        .unwrap_or_else(|| panic!("no {code} in {rejections:?}"))
}

pub fn path_of(rejection: &Rejection) -> Vec<String> {
    match rejection {
        Rejection::DeadEnd { path, .. }
        | Rejection::TrapCycle { path, .. }
        | Rejection::Stranded { path, .. }
        | Rejection::Exfiltration { path, .. } => path.clone(),
        other => panic!("{other:?} carries no path"),
    }
}

/// The code the schema itself reports for a table it refuses, so a test asserts that the verifier
/// repeats the schema rather than that it repeats a second copy of the schema's vocabulary.
pub fn schema_code(json: &str) -> &'static str {
    match spec::parse(json) {
        Err(error) => error.code(),
        Ok(_) => panic!("expected the schema to refuse this table"),
    }
}
