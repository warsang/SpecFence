use sha2::{Digest, Sha256};
use specfence::spec::{self, SpecError, Taint};
use std::collections::HashMap;

mod tools;

use tools::{READ_EMAIL, REQUEST_APPROVAL, SEND_EMAIL};

const SAFE: &str = include_str!("fixtures/safe.json");

const REORDERED: &str = include_str!("fixtures/reordered.json");

// The same table as `safe.json` with every array reversed, and every object's keys permuted. Reversing
// the arrays is the half `reordered.json` cannot test: the encoder sorts states and transitions, and a
// fixture that keeps their order cannot see whether it does.
const REVERSED: &str = include_str!("fixtures/reversed.json");

const GOLDEN_HASH: &str = "52cf9c5fd26e9ce750f9de61786993adefd0341ab974cb56382448b779656661";

fn hex(bytes: &[u8]) -> String {
    specfence::hex(bytes)
}

#[test]
fn parses_the_safe_fixture() {
    let table = spec::parse(SAFE).expect("safe fixture parses");
    assert_eq!(table.version(), 1);
    assert_eq!(table.entry(), "start");
    assert_eq!(table.states().len(), 5);
    assert_eq!(table.transitions().len(), 4);
    let read = table
        .states()
        .iter()
        .find(|candidate| candidate.id() == "read")
        .expect("the read state is declared");
    assert_eq!(read.taint(), Taint::Source);
    assert!(!read.terminal());
    assert_eq!(read.visit_budget(), 1);
}

#[test]
fn round_trip_is_byte_identical() {
    let first = spec::parse(SAFE).expect("parses");
    let serialised = serde_json::to_string(&first).expect("serialises");
    let second = spec::parse(&serialised).expect("reparses");
    assert_eq!(
        spec::canonical_bytes(&first),
        spec::canonical_bytes(&second)
    );
    assert_eq!(spec::table_hash(&first), spec::table_hash(&second));
}

#[test]
fn key_order_does_not_change_the_hash() {
    let a = spec::parse(SAFE).expect("parses");
    let b = spec::parse(REORDERED).expect("parses");
    assert_eq!(spec::table_hash(&a), spec::table_hash(&b));
}

#[test]
fn array_order_does_not_change_the_hash() {
    let reversed_done = REVERSED
        .find("\"id\": \"done\"")
        .expect("done is in the fixture");
    let reversed_start = REVERSED
        .find("\"id\": \"start\"")
        .expect("start is in the fixture");
    assert!(
        reversed_done < reversed_start,
        "the fixture no longer reverses the states, so this test proves nothing"
    );

    let in_order = spec::parse(SAFE).expect("parses");
    let reversed = spec::parse(REVERSED).expect("parses");
    assert_eq!(
        spec::canonical_bytes(&in_order),
        spec::canonical_bytes(&reversed)
    );
    assert_eq!(spec::table_hash(&in_order), spec::table_hash(&reversed));
}

#[test]
fn states_and_transitions_are_stored_in_canonical_order() {
    let table = spec::parse(REVERSED).expect("parses");
    let ids: Vec<&str> = table.states().iter().map(|state| state.id()).collect();
    assert_eq!(ids, ["approval", "done", "read", "send", "start"]);
    let rows: Vec<(&str, &str)> = table
        .transitions()
        .iter()
        .map(|transition| (transition.from_state(), transition.tool()))
        .collect();
    assert_eq!(
        rows,
        [
            ("approval", SEND_EMAIL),
            ("read", REQUEST_APPROVAL),
            ("send", "finish"),
            ("start", READ_EMAIL),
        ]
    );
}

#[test]
fn hash_is_stable_across_processes() {
    let table = spec::parse(SAFE).expect("parses");
    assert_eq!(spec::table_hash(&table), GOLDEN_HASH);
}

#[test]
fn canonical_bytes_start_with_the_domain_tag() {
    let table = spec::parse(SAFE).expect("parses");
    assert!(spec::canonical_bytes(&table).starts_with(spec::CANONICAL_TAG));
}

#[test]
fn the_domain_tag_participates_in_the_hash() {
    let table = spec::parse(SAFE).expect("parses");
    let bytes = spec::canonical_bytes(&table);
    let untagged = &bytes[spec::CANONICAL_TAG.len()..];
    let digest = Sha256::digest(untagged);
    assert_ne!(
        hex(&digest[..]),
        spec::table_hash(&table),
        "the hash of the untagged bytes is the table hash, so the tag is not in the digest"
    );
}

#[test]
fn a_ghost_entry_never_reaches_a_hashed_table() {
    let ghost = SAFE.replace("\"entry\": \"start\"", "\"entry\": \"ghost\"");
    match spec::parse(&ghost) {
        Err(SpecError::MissingEntry(id)) => assert_eq!(id, "ghost"),
        other => panic!("expected a missing-entry rejection, got {other:?}"),
    }
}

#[test]
fn a_hash_takes_a_validated_table_and_nothing_else() {
    // This line is what keeps the compile-fail doctests on `ValidatedTable` honest: they name the type,
    // so a rename or a deleted type has to be answered here rather than silently turning them into
    // doctests that pass because nothing resolves.
    let table: spec::ValidatedTable = spec::parse(SAFE).expect("parses");
    assert_eq!(spec::table_hash(&table).len(), 64);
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
fn an_unknown_field_is_reported_exactly_as_written() {
    let with_key = SAFE.replace("\"version\": 1,", "\"version\": 1, \"x`y\": 1,");
    match spec::parse(&with_key) {
        Err(SpecError::UnknownField(field)) => assert_eq!(field, "x`y"),
        other => panic!("expected an unknown-field rejection naming x`y, got {other:?}"),
    }
}

#[test]
fn a_table_that_is_not_a_json_object_is_malformed() {
    match spec::parse("[]") {
        Err(SpecError::Malformed(_)) => {}
        other => panic!("expected a malformed rejection, got {other:?}"),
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
fn one_successor_per_state_tool_and_priority() {
    let table = spec::parse(SAFE).expect("parses");
    let mut keys: Vec<(&str, &str, Option<u32>)> = table
        .transitions()
        .iter()
        .map(|transition| {
            (
                transition.from_state(),
                transition.tool(),
                transition.priority(),
            )
        })
        .collect();
    let rows = keys.len();
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), rows, "two rows share (from, tool, priority)");
}

#[test]
fn two_successors_for_one_state_and_tool_are_rejected() {
    let ambiguous = SAFE.replace(
        "{\"from\": \"start\", \"tool\": \"read_email\", \"to\": \"read\"}",
        "{\"from\": \"start\", \"tool\": \"read_email\", \"to\": \"read\"}, \
         {\"from\": \"start\", \"tool\": \"read_email\", \"to\": \"approval\"}",
    );
    match spec::parse(&ambiguous) {
        Err(SpecError::AmbiguousTransition {
            from,
            tool,
            priority,
        }) => {
            assert_eq!(from, "start");
            assert_eq!(tool, READ_EMAIL);
            assert_eq!(priority, None);
        }
        other => panic!("expected an ambiguous-transition rejection, got {other:?}"),
    }
}

#[test]
fn an_identical_row_written_twice_is_rejected() {
    let duplicated = SAFE.replace(
        "{\"from\": \"start\", \"tool\": \"read_email\", \"to\": \"read\"}",
        "{\"from\": \"start\", \"tool\": \"read_email\", \"to\": \"read\"}, \
         {\"from\": \"start\", \"tool\": \"read_email\", \"to\": \"read\"}",
    );
    match spec::parse(&duplicated) {
        Err(SpecError::DuplicateTransition {
            from,
            tool,
            priority,
        }) => {
            assert_eq!(from, "start");
            assert_eq!(tool, READ_EMAIL);
            assert_eq!(priority, None);
        }
        other => panic!("expected a duplicate-transition rejection, got {other:?}"),
    }
}

#[test]
fn one_successor_and_two_guards_is_rejected() {
    let guarded = SAFE.replace(
        "{\"from\": \"start\", \"tool\": \"read_email\", \"to\": \"read\"}",
        "{\"from\": \"start\", \"tool\": \"read_email\", \"to\": \"read\", \"guard\": \"first\"}, \
         {\"from\": \"start\", \"tool\": \"read_email\", \"to\": \"read\", \"guard\": \"second\"}",
    );
    match spec::parse(&guarded) {
        Err(SpecError::AmbiguousTransition { from, tool, .. }) => {
            assert_eq!(from, "start");
            assert_eq!(tool, READ_EMAIL);
        }
        other => panic!("expected an ambiguous-transition rejection, got {other:?}"),
    }
}

#[test]
fn separate_priorities_are_still_one_row_each() {
    let prioritised = SAFE.replace(
        "{\"from\": \"start\", \"tool\": \"read_email\", \"to\": \"read\"}",
        "{\"from\": \"start\", \"tool\": \"read_email\", \"to\": \"read\", \"priority\": 0}, \
         {\"from\": \"start\", \"tool\": \"read_email\", \"to\": \"approval\", \"priority\": 1}",
    );
    let table = spec::parse(&prioritised).expect("a priority per row is what the column is for");
    let rows: Vec<Option<u32>> = table
        .transitions()
        .iter()
        .filter(|transition| transition.from_state() == "start")
        .map(|transition| transition.priority())
        .collect();
    assert_eq!(rows, [Some(0), Some(1)]);
}

#[test]
fn identifiers_are_a_non_empty_ascii_name() {
    let cases: [(&str, &str, &str); 7] = [
        ("\"entry\": \"start\"", "\"entry\": \"\"", "entry"),
        ("\"id\": \"read\"", "\"id\": \"\"", "state.id"),
        (
            "\"tool\": \"finish\"",
            "\"tool\": \" a\"",
            "transition.tool",
        ),
        (
            "\"from\": \"read\"",
            "\"from\": \"Read\"",
            "transition.from",
        ),
        (
            "\"from\": \"read\"",
            "\"from\": \"re\u{0301}ad\"",
            "transition.from",
        ),
        (
            "\"from\": \"read\"",
            "\"from\": \"re\\u0301ad\"",
            "transition.from",
        ),
        ("\"to\": \"done\"", "\"to\": \"done.\"", "transition.to"),
    ];
    for (original, replacement, field) in cases {
        let broken = SAFE.replace(original, replacement);
        assert_ne!(broken, SAFE, "the fixture did not change for {replacement}");
        match spec::parse(&broken) {
            Err(SpecError::InvalidName {
                field: reported, ..
            }) => {
                assert_eq!(reported, field, "for {replacement}");
            }
            other => panic!("expected an invalid-name rejection for {replacement}, got {other:?}"),
        }
    }
}

#[test]
fn a_dotted_or_hyphenated_tool_name_parses() {
    for name in ["fs.read_text", "gmail-send", "a.b-c_d"] {
        let renamed = SAFE.replace("\"tool\": \"read_email\"", &format!("\"tool\": \"{name}\""));
        assert_ne!(renamed, SAFE, "the fixture did not change for {name}");
        let table =
            spec::parse(&renamed).unwrap_or_else(|error| panic!("{name} should parse: {error:?}"));
        assert!(
            table.transitions().iter().any(|row| row.tool() == name),
            "{name} should be the tool on a row"
        );
    }
}

#[test]
fn every_error_maps_to_a_stable_code() {
    let codes = [
        (
            SpecError::TooLarge {
                limit: 1,
                actual: 2,
            },
            "TABLE_TOO_LARGE",
        ),
        (SpecError::Malformed(String::new()), "TABLE_MALFORMED"),
        (
            SpecError::UnknownField(String::new()),
            "TABLE_UNKNOWN_FIELD",
        ),
        (
            SpecError::InvalidName {
                field: "entry",
                value: String::new(),
            },
            "TABLE_INVALID_NAME",
        ),
        (
            SpecError::DuplicateState(String::new()),
            "TABLE_DUPLICATE_STATE",
        ),
        (
            SpecError::MissingEntry(String::new()),
            "TABLE_MISSING_ENTRY",
        ),
        (
            SpecError::UnknownState(String::new()),
            "TABLE_UNKNOWN_STATE",
        ),
        (
            SpecError::DuplicateTransition {
                from: String::new(),
                tool: String::new(),
                priority: None,
            },
            "TABLE_DUPLICATE_TRANSITION",
        ),
        (
            SpecError::AmbiguousTransition {
                from: String::new(),
                tool: String::new(),
                priority: None,
            },
            "TABLE_AMBIGUOUS_TRANSITION",
        ),
        (
            SpecError::Unencodable {
                limit: 1,
                actual: 2,
            },
            "TABLE_UNENCODABLE",
        ),
    ];
    let mut seen: HashMap<&str, usize> = HashMap::new();
    for (error, expected) in codes {
        assert_eq!(error.code(), expected);
        *seen.entry(expected).or_default() += 1;
    }
    assert_eq!(seen.len(), 10, "two variants share a code");
}

#[test]
fn a_taint_joins_only_with_itself() {
    let all = [Taint::Pure, Taint::Source, Taint::Sink, Taint::Approval];
    for left in all {
        assert_eq!(left.join(left), Some(left), "a taint joins with itself");
        for right in all {
            if right == left {
                continue;
            }
            assert_eq!(
                left.join(right),
                None,
                "two different taints are refused rather than merged"
            );
            assert_eq!(
                right.join(left),
                None,
                "the refusal does not depend on which side is written first"
            );
        }
    }
}
