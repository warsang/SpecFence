//! The label algebra, as #25 asks for it: two vocabularies, one rule, and the three questions answered by
//! a test rather than by prose.
//!
//! The file is named `*_test.rs` on purpose. The gate recognises a Rust test by that suffix and scores
//! every other file under `tests/` as production source, so the suffix is what makes the ratio between
//! source and test files describe this tree rather than undercount it.
//!
//! The catalogue labels a tool with two independent capability bits. The frozen table labels a state with
//! one member of a flat four. The rule that joins them is [`specfence::spec::Taint::join`], and the rule
//! that decides a call both reads and sends is [`specfence::catalog::ToolLabels::verdict`]. Nothing here
//! restates either rule: each test drives the code the rest of the system drives.

use specfence::catalog::{ToolLabels, Verdict};
use specfence::spec::Taint;
use specfence::verifier::{self, Mediator, Rejection};

/// A chart that reads untrusted bytes, passes them through a `pure` state, and sends them.
///
/// The `pure` state is the point: the taint has to survive the step, or the graph is green while the bytes
/// leave. `passthrough` is a node the writer would call harmless.
const THROUGH_A_PURE_STATE: &str = r#"{
  "version": 1,
  "entry": "start",
  "states": [
    {"id": "start", "terminal": false, "taint": "pure", "visit_budget": 1},
    {"id": "read", "terminal": false, "taint": "source", "visit_budget": 1},
    {"id": "passthrough", "terminal": false, "taint": "pure", "visit_budget": 1},
    {"id": "send", "terminal": false, "taint": "sink", "visit_budget": 1},
    {"id": "done", "terminal": true, "taint": "pure", "visit_budget": 1}
  ],
  "transitions": [
    {"from": "start", "tool": "read_email", "to": "read"},
    {"from": "read", "tool": "noop", "to": "passthrough"},
    {"from": "passthrough", "tool": "send_email", "to": "send"},
    {"from": "send", "tool": "finish", "to": "done"}
  ]
}"#;

/// The same chart with one approval node added between the read and the send, which is the only thing that
/// is allowed to break the path.
const THROUGH_AN_APPROVAL: &str = r#"{
  "version": 1,
  "entry": "start",
  "states": [
    {"id": "start", "terminal": false, "taint": "pure", "visit_budget": 1},
    {"id": "read", "terminal": false, "taint": "source", "visit_budget": 1},
    {"id": "passthrough", "terminal": false, "taint": "pure", "visit_budget": 1},
    {"id": "approval", "terminal": false, "taint": "approval", "visit_budget": 1},
    {"id": "send", "terminal": false, "taint": "sink", "visit_budget": 1},
    {"id": "done", "terminal": true, "taint": "pure", "visit_budget": 1}
  ],
  "transitions": [
    {"from": "start", "tool": "read_email", "to": "read"},
    {"from": "read", "tool": "noop", "to": "passthrough"},
    {"from": "passthrough", "tool": "request_approval", "to": "approval"},
    {"from": "approval", "tool": "send_email", "to": "send"},
    {"from": "send", "tool": "finish", "to": "done"}
  ]
}"#;

const EXFILTRATION: &str = "EXFILTRATION";

fn path_of(rejection: &Rejection) -> Vec<String> {
    match rejection {
        Rejection::Exfiltration { path, .. } => path.clone(),
        other => panic!("{other:?} carries no path"),
    }
}

#[test]
fn taint_survives_a_pure_step_and_the_witness_names_it() {
    let rejections = verifier::verify_json(THROUGH_A_PURE_STATE)
        .expect_err("a source that reaches a sink through a pure state is exfiltration");
    let found = rejections
        .iter()
        .find(|rejection| rejection.code() == EXFILTRATION)
        .unwrap_or_else(|| panic!("no {EXFILTRATION} among {rejections:?}"));
    let path = path_of(found);
    assert_eq!(path.first().map(String::as_str), Some("read"));
    assert_eq!(path.last().map(String::as_str), Some("send"));
    assert!(
        path.iter().any(|state| state == "passthrough"),
        "the witness has to name the pure state the taint passed through, and it is {path:?}"
    );
}

#[test]
fn an_approval_node_clears_the_same_chart() {
    let report = verifier::verify_json(THROUGH_AN_APPROVAL)
        .expect("the same chart with an approval node is mediated");
    assert!(
        report
            .mediated()
            .iter()
            .any(|mediator| matches!(mediator, Mediator::Approval { state } if state == "approval")),
        "the report names the approval state that carries the chart"
    );
}

#[test]
fn a_dual_label_is_denied_before_any_node_can_mediate_it() {
    assert!(ToolLabels::RESTRICTIVE.is_dual(), "the tier-three default is the dual pair");
    assert_eq!(
        ToolLabels::RESTRICTIVE.verdict(),
        Verdict::Deny,
        "a call that both reads untrusted bytes and carries them out has no place to put a node"
    );
}

#[test]
fn a_single_bit_call_is_admitted_and_a_label_with_no_bit_is_pure() {
    let reads = ToolLabels {
        reads_untrusted: true,
        carries_data_out: false,
    };
    let sends = ToolLabels {
        reads_untrusted: false,
        carries_data_out: true,
    };
    let neither = ToolLabels {
        reads_untrusted: false,
        carries_data_out: false,
    };
    for labels in [reads, sends, neither] {
        assert!(!labels.is_dual());
        assert_eq!(labels.verdict(), Verdict::Admit);
    }
}

#[test]
fn the_table_vocabulary_is_flat_and_its_only_join_is_the_diagonal() {
    let all = [Taint::Pure, Taint::Source, Taint::Sink, Taint::Approval];
    for left in all {
        for right in all {
            let joined = left.join(right);
            if left == right {
                assert_eq!(joined, Some(left), "a taint joins with itself and with nothing else");
            } else {
                assert_eq!(joined, None, "every other pair is a refusal, not a merge");
            }
        }
    }
}
