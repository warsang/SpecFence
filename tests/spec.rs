use specfence::spec::{self, SpecError, Taint};

const SAFE: &str = r#"{
  "version": 1,
  "entry": "start",
  "states": [
    {"id": "start", "terminal": false, "taint": "pure", "visit_budget": 1},
    {"id": "read", "terminal": false, "taint": "source", "visit_budget": 1},
    {"id": "approval", "terminal": false, "taint": "approval", "visit_budget": 1},
    {"id": "send", "terminal": false, "taint": "sink", "visit_budget": 1},
    {"id": "done", "terminal": true, "taint": "pure", "visit_budget": 1}
  ],
  "transitions": [
    {"from": "start", "tool": "read_email", "to": "read"},
    {"from": "read", "tool": "request_approval", "to": "approval"},
    {"from": "approval", "tool": "send_email", "to": "send", "priority": 0},
    {"from": "send", "tool": "finish", "to": "done"}
  ]
}"#;

const REORDERED: &str = r#"{
  "transitions": [
    {"to": "read", "tool": "read_email", "from": "start"},
    {"to": "approval", "tool": "request_approval", "from": "read"},
    {"priority": 0, "to": "send", "tool": "send_email", "from": "approval"},
    {"to": "done", "tool": "finish", "from": "send"}
  ],
  "states": [
    {"visit_budget": 1, "taint": "pure", "terminal": false, "id": "start"},
    {"visit_budget": 1, "taint": "source", "terminal": false, "id": "read"},
    {"visit_budget": 1, "taint": "approval", "terminal": false, "id": "approval"},
    {"visit_budget": 1, "taint": "sink", "terminal": false, "id": "send"},
    {"visit_budget": 1, "taint": "pure", "terminal": true, "id": "done"}
  ],
  "entry": "start",
  "version": 1
}"#;

const GOLDEN_HASH: &str = "aefa848a3f4d67605286b44cf201e878b61a9af214fc6e586ddcd70bb82bbda0";

#[test]
fn parses_the_safe_fixture() {
    let table = spec::parse(SAFE).expect("safe fixture parses");
    assert_eq!(table.entry, "start");
    assert_eq!(table.states.len(), 5);
    assert_eq!(table.transitions.len(), 4);
    assert_eq!(table.states[1].taint, Taint::Source);
}

#[test]
fn round_trip_is_byte_identical() {
    let first = spec::parse(SAFE).expect("parses");
    let serialised = serde_json::to_string(&first).expect("serialises");
    let second = spec::parse(&serialised).expect("reparses");
    assert_eq!(spec::canonical_bytes(&first), spec::canonical_bytes(&second));
    assert_eq!(spec::table_hash(&first), spec::table_hash(&second));
}

#[test]
fn key_order_does_not_change_the_hash() {
    let a = spec::parse(SAFE).expect("parses");
    let b = spec::parse(REORDERED).expect("parses");
    assert_eq!(spec::table_hash(&a), spec::table_hash(&b));
}

#[test]
fn hash_is_stable_across_processes() {
    let table = spec::parse(SAFE).expect("parses");
    assert_eq!(spec::table_hash(&table), GOLDEN_HASH);
}

#[test]
fn a_chart_that_declares_its_own_caps_is_rejected() {
    let with_caps = SAFE.replace("\"version\": 1,", "\"version\": 1, \"maxStates\": 999,");
    match spec::parse(&with_caps) {
        Err(SpecError::UnknownField(field)) => assert_eq!(field, "maxStates"),
        other => panic!("expected an unknown-field rejection, got {other:?}"),
    }
}

#[test]
fn a_chart_that_declares_taint_on_a_transition_is_rejected() {
    let poisoned = SAFE.replace(
        "{\"from\": \"read\", \"tool\": \"request_approval\", \"to\": \"approval\"}",
        "{\"from\": \"read\", \"tool\": \"request_approval\", \"to\": \"approval\", \"trusted\": true}",
    );
    match spec::parse(&poisoned) {
        Err(SpecError::UnknownField(field)) => assert_eq!(field, "trusted"),
        other => panic!("expected an unknown-field rejection, got {other:?}"),
    }
}

#[test]
fn duplicate_state_is_rejected() {
    let duplicate = SAFE.replace(
        "{\"id\": \"done\", \"terminal\": true, \"taint\": \"pure\", \"visit_budget\": 1}",
        "{\"id\": \"read\", \"terminal\": true, \"taint\": \"pure\", \"visit_budget\": 1}",
    );
    match spec::parse(&duplicate) {
        Err(SpecError::DuplicateState(id)) => assert_eq!(id, "read"),
        other => panic!("expected a duplicate-state rejection, got {other:?}"),
    }
}

#[test]
fn undeclared_entry_is_rejected() {
    let missing = SAFE.replace("\"entry\": \"start\"", "\"entry\": \"nowhere\"");
    match spec::parse(&missing) {
        Err(SpecError::MissingEntry(id)) => assert_eq!(id, "nowhere"),
        other => panic!("expected a missing-entry rejection, got {other:?}"),
    }
}

#[test]
fn a_transition_naming_an_undeclared_state_is_rejected() {
    let dangling = SAFE.replace("\"to\": \"done\"", "\"to\": \"elsewhere\"");
    match spec::parse(&dangling) {
        Err(SpecError::UnknownState(id)) => assert_eq!(id, "elsewhere"),
        other => panic!("expected an unknown-state rejection, got {other:?}"),
    }
}

#[test]
fn an_oversized_table_is_rejected_before_parsing() {
    let huge = "x".repeat(spec::MAX_TABLE_BYTES + 1);
    match spec::parse(&huge) {
        Err(SpecError::TooLarge { actual, .. }) => assert_eq!(actual, spec::MAX_TABLE_BYTES + 1),
        other => panic!("expected a too-large rejection, got {other:?}"),
    }
}

#[test]
fn every_error_maps_to_a_stable_code() {
    let codes = [
        (SpecError::TooLarge { limit: 1, actual: 2 }, "TABLE_TOO_LARGE"),
        (SpecError::Malformed(String::new()), "TABLE_MALFORMED"),
        (SpecError::UnknownField(String::new()), "TABLE_UNKNOWN_FIELD"),
        (SpecError::DuplicateState(String::new()), "TABLE_DUPLICATE_STATE"),
        (SpecError::MissingEntry(String::new()), "TABLE_MISSING_ENTRY"),
        (SpecError::UnknownState(String::new()), "TABLE_UNKNOWN_STATE"),
    ];
    for (error, expected) in codes {
        assert_eq!(error.code(), expected);
    }
}
