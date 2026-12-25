use specfence::catalog::Verdict;
use specfence::compiler::{self, CompileError, PlanError};
use specfence::lock::Lock;
use specfence::spec::{self, Taint};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

const PLAN: &str = include_str!("fixtures/compiler/plan.json");
const PIN: &str = include_str!("fixtures/compiler/catalog.lock");
const PROBE: &str = "SPECFENCE_COMPILE_PROBE";
const ENTRY_ANCHOR: &str = "\"entry\": \"start\"";
const STATE_ANCHOR: &str = "\"id\": \"read\", \"terminal\": false";
const STEP_ANCHOR: &str = "\"from\": \"read\", \"tool\": \"fs.write_document\", \"to\": \"write\"";

static NEXT_SCRATCH: AtomicUsize = AtomicUsize::new(0);

/// A directory of this test's own, because the pin's only public constructor takes a path.
struct Scratch {
    path: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Self {
        let count = NEXT_SCRATCH.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "specfence-compiler-{}-{count}-{name}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("a scratch directory");
        Self { path }
    }

    fn write(&self, file: &str, contents: &str) -> PathBuf {
        let path = self.path.join(file);
        fs::write(&path, contents).expect("a fixture file");
        path
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn load(document: &str) -> Lock {
    let scratch = Scratch::new("pin");
    Lock::load(scratch.write("catalog.lock", document)).expect("the document is a valid pin")
}

fn pin() -> Lock {
    load(PIN)
}

/// The fixture with `extra` appended to `anchor`, refusing to pass when the fixture has moved on and the
/// anchor no longer exists. Without that check a fixture edit would leave a test asserting nothing.
fn with_extra(anchor: &str, extra: &str) -> String {
    let changed = PLAN.replace(anchor, &format!("{anchor}{extra}"));
    assert_ne!(changed, PLAN, "the fixture no longer carries {anchor}");
    changed
}

fn refused(document: &str) -> PlanError {
    compiler::parse(document).expect_err("the document is not a plan")
}

fn compiled(document: &str) -> Result<compiler::Compiled, CompileError> {
    let plan = compiler::parse(document).expect("the document parses");
    compiler::compile(&plan, &pin())
}

fn taint_of(compiled: &compiler::Compiled, id: &str) -> Taint {
    compiled
        .table()
        .states()
        .iter()
        .find(|state| state.id() == id)
        .expect("the id names a declared state")
        .taint()
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).expect("a name is a JSON string")
}

fn one_step_plan(tool: &str) -> String {
    let tool = json_string(tool);
    format!(
        r#"{{"version":1,"entry":"start","states":[{{"id":"start","terminal":false}},{{"id":"next","terminal":true}}],"steps":[{{"from":"start","tool":{tool},"to":"next"}}]}}"#
    )
}

fn table_naming(tool: &str) -> String {
    let tool = json_string(tool);
    format!(
        r#"{{"version":1,"entry":"start","states":[{{"id":"start","terminal":true,"taint":"pure","visit_budget":1}}],"transitions":[{{"from":"start","tool":{tool},"to":"start"}}]}}"#
    )
}

fn join_plan(first: &str, second: &str) -> String {
    format!(
        r#"{{"version":1,"entry":"start","states":[{{"id":"start","terminal":false}},{{"id":"joined","terminal":true}}],"steps":[{{"from":"start","tool":"{first}","to":"joined"}},{{"from":"start","tool":"{second}","to":"joined"}}]}}"#
    )
}

fn nested_in_a_state(count: usize) -> String {
    PLAN.replace(
        "\"id\": \"read\"",
        &format!("\"id\": {}0{}", "[".repeat(count), "]".repeat(count)),
    )
}

fn plan_with_states(count: usize) -> String {
    let states: Vec<String> = (0..count)
        .map(|index| format!("{{\"id\":\"s{index}\",\"terminal\":true}}"))
        .collect();
    format!(
        r#"{{"version":1,"entry":"s0","states":[{}],"steps":[]}}"#,
        states.join(",")
    )
}

fn plan_with_steps(count: usize) -> String {
    let steps: Vec<String> = (0..count)
        .map(|index| format!("{{\"from\":\"start\",\"tool\":\"t{index}\",\"to\":\"next\"}}"))
        .collect();
    format!(
        r#"{{"version":1,"entry":"start","states":[{{"id":"start","terminal":false}},{{"id":"next","terminal":true}}],"steps":[{}]}}"#,
        steps.join(",")
    )
}

#[test]
fn the_fixture_plan_parses_into_a_bounded_form() {
    let plan = compiler::parse(PLAN).expect("the fixture is a plan");
    assert_eq!(plan.version(), compiler::PLAN_VERSION);
    assert_eq!(plan.entry(), "start");
    let ids: Vec<&str> = plan.states().iter().map(|state| state.id()).collect();
    assert_eq!(ids, ["start", "read", "write", "done"]);
    assert!(plan.states()[3].terminal() && !plan.states()[0].terminal());
    assert_eq!(plan.steps().len(), 3);
    assert_eq!(plan.steps()[0].from_state(), "start");
    assert_eq!(plan.steps()[0].tool(), "fs.read_document");
    assert_eq!(plan.steps()[0].to_state(), "read");
}

#[test]
fn parsing_the_same_bytes_twice_yields_equal_forms() {
    assert_eq!(compiler::parse(PLAN).ok(), compiler::parse(PLAN).ok());
    assert!(compiler::parse(PLAN).is_ok());
}

/// The rule the whole design rests on: a plan composes catalogued calls and cannot say what one is. The
/// schema names its fields, so every spelling a planner might reach for is an unknown field at every
/// level of the document rather than a field the compiler would generously ignore.
#[test]
fn a_claim_about_a_label_is_refused_wherever_it_is_written() {
    let spellings = [
        "taint",
        "trusted",
        "sanitised",
        "sanitized",
        "labels",
        "pure",
        "cap",
        "budget",
        "note",
    ];
    for spelling in spellings {
        let claim = format!(", \"{spelling}\": true");
        for document in [
            with_extra(ENTRY_ANCHOR, &claim),
            with_extra(STATE_ANCHOR, &claim),
            with_extra(STEP_ANCHOR, &claim),
        ] {
            match refused(&document) {
                PlanError::UnknownField(field) => assert_eq!(field, spelling),
                other => panic!("{spelling} was refused as {other:?} rather than an unknown field"),
            }
        }
    }
}

/// A repeated key is the quiet half of the same attack: `serde_json` keeps the last value, so a step
/// writing `"tool"` twice would have one of the two obeyed and the other forgotten.
#[test]
fn a_repeated_key_is_refused_wherever_it_appears() {
    let cases = [
        (with_extra(ENTRY_ANCHOR, ", \"entry\": \"start\""), "entry"),
        (with_extra(STATE_ANCHOR, ", \"id\": \"read\""), "id"),
        (
            with_extra(STEP_ANCHOR, ", \"tool\": \"notes.read_and_send\""),
            "tool",
        ),
    ];
    for (document, field) in cases {
        match refused(&document) {
            PlanError::DuplicateKey { field: reported } => assert_eq!(reported, field),
            other => panic!("a repeated {field} was refused as {other:?}"),
        }
    }
}

#[test]
fn an_enormous_string_is_refused_by_the_bound_that_owns_it() {
    let long = "a".repeat(60_000);
    let document = PLAN.replace(
        "\"tool\": \"fs.write_document\"",
        &format!("\"tool\": \"{long}\""),
    );
    match refused(&document) {
        PlanError::InvalidName { field, value } => {
            assert_eq!(field, "tool");
            assert_eq!(value.len(), long.len());
        }
        other => panic!("an oversized name was refused as {other:?}"),
    }
}

/// A document nested past the depth bound is refused on a stack small enough that a recursive descent
/// would have overflowed it. The bound is the bound and not the shape behind it: five arrays inside a
/// state stay under it and fail as a wrong type, six cross it and fail as too deep.
#[test]
fn the_depth_bound_is_the_bound_and_not_the_shape() {
    let deep = format!("{}{}", "[".repeat(30_000), "]".repeat(30_000));
    let worker = std::thread::Builder::new()
        .stack_size(128 * 1024)
        .spawn(move || compiler::parse(&deep))
        .expect("a small-stack thread");
    assert_eq!(
        worker
            .join()
            .expect("the parse returned rather than overflowing"),
        Err(PlanError::TooDeep {
            limit: compiler::MAX_PLAN_DEPTH
        })
    );
    assert!(matches!(
        refused(&nested_in_a_state(5)),
        PlanError::WrongType { field } if field == "id"
    ));
    assert_eq!(
        refused(&nested_in_a_state(6)),
        PlanError::TooDeep {
            limit: compiler::MAX_PLAN_DEPTH
        }
    );
}

/// Hostile documents, every one of which has to be refused rather than panic, and each with the refusal
/// it is supposed to earn. The sixteen variants are all reachable here and produce sixteen distinct
/// codes, so a variant that started sharing a code with another would show up as a short set.
#[test]
fn every_refusal_is_reachable_and_every_code_is_its_own() {
    let documents = [
        (String::new(), PlanError::Malformed),
        ("null".to_string(), PlanError::Malformed),
        ("{}".to_string(), PlanError::MissingField { field: "version" }),
        ("{\"version\":1,\"entry\":\"a\",\"states\":[{\"id\":\"a\",\"terminal\":true}],".to_string(), PlanError::Malformed),
        (with_extra(ENTRY_ANCHOR, ", \"entry\": \"start\""), PlanError::DuplicateKey { field: String::new() }),
        (with_extra(STATE_ANCHOR, ", \"taint\": \"pure\""), PlanError::UnknownField(String::new())),
        ("{\"version\":1,\"entry\":\"a\",\"states\":[{\"id\":\"a\",\"terminal\":\"yes\"}],\"steps\":[]}".to_string(), PlanError::WrongType { field: "terminal" }),
        ("{\"version\":-1,\"entry\":\"a\",\"states\":[],\"steps\":[]}".to_string(), PlanError::WrongType { field: "version" }),
        ("{\"version\":1,\"entry\":\"a\",\"states\":[{\"id\":\"a\"}],\"steps\":[]}".to_string(), PlanError::MissingField { field: "terminal" }),
        ("{\"version\":1,\"entry\":\"a\",\"states\":[{\"id\":\"A\",\"terminal\":true}],\"steps\":[]}".to_string(), PlanError::InvalidName { field: "id", value: String::new() }),
        ("{\"version\":2,\"entry\":\"a\",\"states\":[],\"steps\":[]}".to_string(), PlanError::UnsupportedVersion { found: 2 }),
        ("[".repeat(compiler::MAX_PLAN_BYTES + 1), PlanError::TooLarge { limit: 0, actual: 0 }),
        (nested_in_a_state(6), PlanError::TooDeep { limit: 0 }),
        (plan_with_states(compiler::MAX_PLAN_STATES + 1), PlanError::TooManyStates { limit: 0, actual: 0 }),
        (plan_with_steps(compiler::MAX_PLAN_STEPS + 1), PlanError::TooManySteps { limit: 0, actual: 0 }),
        ("{\"version\":1,\"entry\":\"a\",\"states\":[{\"id\":\"a\",\"terminal\":true},{\"id\":\"a\",\"terminal\":true}],\"steps\":[]}".to_string(), PlanError::DuplicateState(String::new())),
        ("{\"version\":1,\"entry\":\"b\",\"states\":[{\"id\":\"a\",\"terminal\":true}],\"steps\":[]}".to_string(), PlanError::MissingEntry(String::new())),
        ("{\"version\":1,\"entry\":\"a\",\"states\":[{\"id\":\"a\",\"terminal\":true}],\"steps\":[{\"from\":\"a\",\"tool\":\"t\",\"to\":\"b\"}]}".to_string(), PlanError::UnknownState(String::new())),
        ("{\"version\":1,\"entry\":\"a\",\"states\":[{\"id\":\"a\",\"terminal\":true}],\"steps\":[{\"from\":\"a\",\"tool\":\"t\",\"to\":\"a\"},{\"from\":\"a\",\"tool\":\"t\",\"to\":\"a\"}]}".to_string(), PlanError::DuplicateStep { from: String::new(), tool: String::new() }),
        ("{\"version\":1,\"entry\":\"a\",\"states\":[{\"id\":\"a\",\"terminal\":true},{\"id\":\"b\",\"terminal\":true}],\"steps\":[{\"from\":\"a\",\"tool\":\"t\",\"to\":\"b\"},{\"from\":\"a\",\"tool\":\"t\",\"to\":\"a\"}]}".to_string(), PlanError::AmbiguousStep { from: String::new(), tool: String::new() }),
    ];
    let mut codes: HashSet<&str> = HashSet::new();
    for (document, expected) in documents {
        let error = refused(&document);
        assert_eq!(
            std::mem::discriminant(&error),
            std::mem::discriminant(&expected),
            "{} was refused as {error:?}, not {expected:?}",
            document.escape_debug()
        );
        assert!(
            error.code().starts_with("PLAN_"),
            "{} is not a plan code",
            error.code()
        );
        codes.insert(error.code());
    }
    assert_eq!(codes.len(), 16, "the corpus reaches only {codes:?}");
}

/// `spec` owns the name rule and this crate may not re-export it, so the compiler carries a copy. This
/// test keeps the copy honest by asking the table schema to judge every case the plan schema judges. The
/// length bound is the compiler's own and is checked above, which is why no long name is listed here.
#[test]
fn the_name_rule_is_the_table_schemas_rule() {
    let long = "a".repeat(compiler::MAX_NAME_BYTES);
    let cases = [
        "start",
        "fs.read_document",
        "a.b-c_d",
        "",
        "Read",
        "read.",
        "-read",
        "read ",
        "read/me",
        "re\u{0301}ad",
        "read\u{0}",
        long.as_str(),
    ];
    for name in cases {
        let accepted = compiler::parse(&one_step_plan(name)).is_ok();
        assert_eq!(
            accepted,
            spec::parse(&table_naming(name)).is_ok(),
            "{name:?} is judged two ways"
        );
    }
}

#[test]
fn an_invalid_name_is_refused_with_its_field() {
    let cases = [
        ("id", "\"id\": \"read\"", "\"id\": \"Read\""),
        (
            "tool",
            "\"tool\": \"fs.write_document\"",
            "\"tool\": \"fs.write_document.\"",
        ),
        ("to", "\"to\": \"write\"", "\"to\": \"\""),
    ];
    for (field, original, replacement) in cases {
        let document = PLAN.replace(original, replacement);
        assert_ne!(
            document, PLAN,
            "the fixture did not change for {replacement}"
        );
        match refused(&document) {
            PlanError::InvalidName {
                field: reported, ..
            } => assert_eq!(reported, field),
            other => panic!("{replacement} was refused as {other:?}"),
        }
    }
}

#[test]
fn the_fixture_compiles_to_a_table_the_schema_accepts() {
    let compiled = compiled(PLAN).expect("the fixture compiles");
    let table = compiled.table();
    assert_eq!(table.version(), compiler::TABLE_VERSION);
    assert_eq!(table.entry(), "start");
    assert_eq!(
        table
            .states()
            .iter()
            .map(|state| state.id())
            .collect::<Vec<&str>>(),
        ["done", "read", "start", "write"]
    );
    assert!(table
        .states()
        .iter()
        .all(|state| state.visit_budget() == compiler::VISIT_BUDGET));
    let tools: Vec<&str> = table.transitions().iter().map(|row| row.tool()).collect();
    assert_eq!(
        tools,
        ["fs.write_document", "fs.read_document", "task.finish"]
    );
    assert!(table
        .transitions()
        .iter()
        .all(|row| row.priority().is_none()));
    assert_eq!(taint_of(&compiled, "start"), Taint::Pure);
    assert_eq!(taint_of(&compiled, "read"), Taint::Source);
    assert_eq!(taint_of(&compiled, "write"), Taint::Sink);
    assert_eq!(taint_of(&compiled, "done"), Taint::Pure);
}

#[test]
fn the_emitted_table_round_trips_byte_identically() {
    let compiled = compiled(PLAN).expect("the fixture compiles");
    let reparsed = spec::parse(compiled.bytes()).expect("the emitted bytes are a table");
    let reemitted = serde_json::to_string(&reparsed).expect("a table serialises");
    assert_eq!(reemitted, compiled.bytes());
    assert_eq!(
        spec::table_hash(&reparsed),
        spec::table_hash(compiled.table())
    );
}

#[test]
fn the_same_inputs_compile_to_the_same_bytes_in_another_process() {
    let bytes = compiled(PLAN)
        .expect("the fixture compiles")
        .bytes()
        .to_string();
    if let Some(expected) = std::env::var_os(PROBE) {
        assert_eq!(
            bytes,
            expected.to_string_lossy(),
            "the other process compiled other bytes"
        );
        return;
    }
    let exe = std::env::current_exe().expect("the test binary");
    let output = std::process::Command::new(exe)
        .args([
            "--exact",
            "the_same_inputs_compile_to_the_same_bytes_in_another_process",
        ])
        .env(PROBE, &bytes)
        .output()
        .expect("a second process");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "the other process failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        stdout.contains("1 passed"),
        "the other process ran no test: {stdout}"
    );
}

#[test]
fn an_unknown_tool_is_refused_and_named() {
    let document = PLAN.replace("\"tool\": \"task.finish\"", "\"tool\": \"rm.rf\"");
    match compiled(&document) {
        Err(error @ CompileError::UnknownTool { .. }) => {
            assert_eq!(error.code(), "COMPILE_UNKNOWN_TOOL");
            assert!(error.to_string().contains("rm.rf"), "{error}");
        }
        other => panic!("an unknown tool was refused as {other:?}"),
    }
}

#[test]
fn a_tool_the_pin_names_twice_cannot_be_chosen_by_the_plan() {
    match compiled(&one_step_plan("fs.run_command")) {
        Err(error @ CompileError::AmbiguousTool { .. }) => {
            assert_eq!(error.code(), "COMPILE_AMBIGUOUS_TOOL");
            assert!(error.to_string().contains("fs.run_command"), "{error}");
        }
        other => panic!("a twice-pinned name was refused as {other:?}"),
    }
}

#[test]
fn a_dual_call_is_denied_where_the_catalog_denies_it() {
    match compiled(&one_step_plan("notes.read_and_send")) {
        Err(error @ CompileError::DeniedTool { .. }) => {
            assert_eq!(error.code(), "COMPILE_TOOL_DENIED");
            assert!(error.to_string().contains("notes.read_and_send"), "{error}");
        }
        other => panic!("a dual call was refused as {other:?}"),
    }
}

/// The catalog owns the verdict and the compiler maps the same two bits, so every labelled tool in the
/// fixture pin is compiled once and the answer is compared with the verdict on the labels the pin holds.
#[test]
fn every_bit_combination_maps_to_the_pins_own_verdict() {
    let pin = pin();
    let cases = [
        ("task.finish", false, false),
        ("fs.read_document", true, false),
        ("fs.write_document", false, true),
        ("notes.read_and_send", true, true),
    ];
    for (tool, reads_untrusted, carries_data_out) in cases {
        let entry = pin
            .entries()
            .iter()
            .find(|entry| entry.tool == tool)
            .expect("the fixture pin names the tool");
        assert!(entry.labels.reads_untrusted == reads_untrusted);
        assert!(entry.labels.carries_data_out == carries_data_out);
        let plan = compiler::parse(&one_step_plan(tool)).expect("the plan parses");
        assert_eq!(
            compiler::compile(&plan, &pin).is_err(),
            entry.labels.verdict() == Verdict::Deny,
            "the compiler disagrees with the catalog about {tool}"
        );
    }
}

/// The claim is refused, and the same plan without the claim still compiles to the pin's label, so an
/// injected planner has no second door to walk a source through.
#[test]
fn a_plan_cannot_relabel_a_pinned_tool_as_pure() {
    match refused(&with_extra(STATE_ANCHOR, ", \"taint\": \"pure\"")) {
        PlanError::UnknownField(field) => assert_eq!(field, "taint"),
        other => panic!("a taint claim was refused as {other:?}"),
    }
    assert_eq!(
        taint_of(&compiled(PLAN).expect("the fixture compiles"), "read"),
        Taint::Source
    );
}

#[test]
fn two_labels_arriving_in_one_state_are_refused_rather_than_joined() {
    match compiled(&join_plan("fs.read_document", "fs.write_document")) {
        Err(error @ CompileError::AmbiguousTaint { .. }) => {
            assert_eq!(error.code(), "COMPILE_AMBIGUOUS_TAINT");
            assert!(error.to_string().contains("joined"), "{error}");
        }
        other => panic!("a state with two labels was refused as {other:?}"),
    }
}

#[test]
fn two_calls_with_one_label_arriving_in_one_state_are_accepted() {
    let joined =
        compiled(&join_plan("fs.read_document", "mail.fetch_message")).expect("one label joins");
    assert_eq!(taint_of(&joined, "joined"), Taint::Source);
}

#[test]
fn two_steps_for_one_call_are_refused_rather_than_ordered() {
    let ambiguous = r#"{"version":1,"entry":"start","states":[{"id":"start","terminal":false},{"id":"joined","terminal":true},{"id":"elsewhere","terminal":true}],"steps":[{"from":"start","tool":"fs.read_document","to":"joined"},{"from":"start","tool":"fs.read_document","to":"elsewhere"}]}"#;
    match refused(ambiguous) {
        PlanError::AmbiguousStep { tool, .. } => assert_eq!(tool, "fs.read_document"),
        other => panic!("two successors for one call were refused as {other:?}"),
    }
    match refused(&join_plan("fs.read_document", "fs.read_document")) {
        PlanError::DuplicateStep { tool, .. } => assert_eq!(tool, "fs.read_document"),
        other => panic!("two identical steps were refused as {other:?}"),
    }
}

/// The plan cannot state a successor's priority or a guard either: both resolve which successor a call
/// takes, so a plan that could write them would decide its own ambiguity.
#[test]
fn a_step_cannot_state_a_priority_or_a_guard() {
    for (field, value) in [("priority", "0"), ("guard", "\"approved\"")] {
        match refused(&with_extra(STEP_ANCHOR, &format!(", \"{field}\": {value}"))) {
            PlanError::UnknownField(reported) => assert_eq!(reported, field),
            other => panic!("a step's {field} was refused as {other:?}"),
        }
    }
    let bytes = compiled(PLAN)
        .expect("the fixture compiles")
        .bytes()
        .to_string();
    assert!(!bytes.contains("priority"), "{bytes}");
    assert!(!bytes.contains("guard"), "{bytes}");
    assert!(bytes.contains("\"visit_budget\":1"), "{bytes}");
}

/// The pin and the plan are the only artefacts read, and both are read before compiling, so removing
/// them changes nothing: the compile step is a function of two values that are already in memory.
#[test]
fn compiling_opens_no_file_but_its_two_inputs() {
    let scratch = Scratch::new("inputs");
    let pin_path = scratch.write("catalog.lock", PIN);
    let plan_path = scratch.write("plan.json", PLAN);
    let pin = Lock::load(&pin_path).expect("the pin document is a pin");
    let plan = compiler::parse(&fs::read_to_string(&plan_path).expect("the fixture plan reads"))
        .expect("the plan parses");
    fs::remove_dir_all(scratch.path()).expect("the inputs are gone");
    let compiled = compiler::compile(&plan, &pin).expect("compiling needs no file");
    assert!(compiled.bytes().contains("\"entry\":\"start\""));
}
