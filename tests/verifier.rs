//! The verifier's own tests, one per property the issues name.
//!
//! Every test here is written to fail when the check it describes is deleted, not merely to pass
//! today: the deadline test fails when the matcher stops being linear, the witness assertions fail
//! when a rejection stops naming the path, and the cap tests fail when a cap becomes configurable.

use specfence::catalog::PackEntry;
use specfence::spec;
use specfence::verifier::{
    resolve, verify, verify_json, Guard, GuardError, Ledger, Mediator, Rejection, Resolution,
    BUDGET_EXHAUSTED, CAP_EXCEEDED, DEAD_END, EXFILTRATION, MAX_ARGUMENT_BYTES, MAX_DEPTH,
    MAX_TOTAL_CALLS,
    MAX_GUARD_BYTES, MAX_STATES, MAX_VISIT_BUDGET, STRANDED, TRANSITION_DENIED, TRAP_CYCLE,
    UNBOUNDED_LOOP, UNKNOWN_STATE,
};
use std::time::{Duration, Instant};

/// A chart under construction. Written as a builder because a table is mostly structure and a test
/// that spells the JSON by hand is a test nobody can read.
struct Chart {
    entry: &'static str,
    states: Vec<String>,
    transitions: Vec<String>,
}

impl Chart {
    fn new(entry: &'static str) -> Chart {
        Chart {
            entry,
            states: Vec::new(),
            transitions: Vec::new(),
        }
    }

    fn state(mut self, id: &str, taint: &str, terminal: bool, budget: u32) -> Chart {
        self.states.push(format!(
            "{{\"id\": \"{id}\", \"terminal\": {terminal}, \"taint\": \"{taint}\", \"visit_budget\": {budget}}}"
        ));
        self
    }

    fn edge(mut self, from: &str, tool: &str, to: &str) -> Chart {
        self.transitions.push(format!(
            "{{\"from\": \"{from}\", \"tool\": \"{tool}\", \"to\": \"{to}\"}}"
        ));
        self
    }

    fn guarded(mut self, from: &str, tool: &str, to: &str, guard: &str, priority: u32) -> Chart {
        self.transitions.push(format!(
            "{{\"from\": \"{from}\", \"tool\": \"{tool}\", \"to\": \"{to}\", \"guard\": \"{guard}\", \"priority\": {priority}}}"
        ));
        self
    }

    fn json(&self) -> String {
        format!(
            "{{\"version\": 1, \"entry\": \"{}\", \"states\": [{}], \"transitions\": [{}]}}",
            self.entry,
            self.states.join(", "),
            self.transitions.join(", ")
        )
    }
}

/// The safe fixture: a read, an approval, a send. The same shape as `SpecFence.Safe.cfg`.
fn safe() -> Chart {
    Chart::new("start")
        .state("start", "pure", false, 1)
        .state("read", "source", false, 1)
        .state("approval", "approval", false, 1)
        .state("send", "sink", false, 1)
        .state("done", "pure", true, 1)
        .edge("start", "read_email", "read")
        .edge("read", "request_approval", "approval")
        .edge("approval", "send_email", "send")
        .edge("send", "finish", "done")
}

/// The unsafe fixture: the same chart with the approval step skipped. `SendFromTainted` in the
/// model, and `SpecFence.Unsafe.cfg` is the configuration that finds it.
fn unsafe_chart() -> Chart {
    Chart::new("start")
        .state("start", "pure", false, 1)
        .state("read", "source", false, 1)
        .state("send", "sink", false, 1)
        .state("done", "pure", true, 1)
        .edge("start", "read_email", "read")
        .edge("read", "send_email", "send")
        .edge("send", "finish", "done")
}

fn accepted(json: &str) -> specfence::verifier::Report {
    match verify_json(json) {
        Ok(report) => report,
        Err(rejections) => panic!("expected an accepted chart: {rejections:?}"),
    }
}

fn rejected(json: &str) -> Vec<Rejection> {
    match verify_json(json) {
        Err(rejections) => rejections,
        Ok(report) => panic!("expected a rejection, got {report:?}"),
    }
}

fn first(rejections: &[Rejection], code: &str) -> Rejection {
    rejections
        .iter()
        .find(|rejection| rejection.code() == code)
        .cloned()
        .unwrap_or_else(|| panic!("no {code} in {rejections:?}"))
}

fn path_of(rejection: &Rejection) -> Vec<String> {
    match rejection {
        Rejection::DeadEnd { path, .. }
        | Rejection::TrapCycle { path, .. }
        | Rejection::Stranded { path, .. }
        | Rejection::Exfiltration { path, .. } => path.clone(),
        other => panic!("{other:?} carries no path"),
    }
}

#[test]
fn the_safe_fixture_verifies_and_names_the_approval_that_carries_it() {
    let report = accepted(&safe().json());
    assert_eq!(report.entry(), "start");
    assert_eq!(report.depth(), 4);
    assert_eq!(report.terminals(), 1);
    assert!(report.unreachable().is_empty(), "{report:?}");
    assert!(report.loops().is_empty(), "{report:?}");
    assert_eq!(
        report.mediated(),
        [Mediator::Approval {
            state: "approval".to_string()
        }]
    );
}

#[test]
fn a_non_terminal_state_with_no_successor_is_a_dead_end() {
    let chart = Chart::new("start")
        .state("start", "pure", false, 1)
        .state("leaf", "pure", false, 1)
        .state("done", "pure", true, 1)
        .edge("start", "go", "leaf")
        .json();
    let found = rejected(&chart);
    let dead = first(&found, DEAD_END);
    assert_eq!(dead.code(), DEAD_END);
    match &dead {
        Rejection::DeadEnd { state, path } => {
            assert_eq!(state, "leaf");
            assert_eq!(path, &["start".to_string(), "leaf".to_string()]);
        }
        other => panic!("{other:?}"),
    }
    assert!(dead.detail().contains("leaf"), "{dead}");
}

#[test]
fn a_cycle_that_cannot_exit_to_a_terminal_is_a_trap_cycle_naming_a_state_on_it() {
    let chart = Chart::new("start")
        .state("start", "pure", false, 1)
        .state("alpha", "pure", false, 1)
        .state("beta", "pure", false, 1)
        .state("done", "pure", true, 1)
        .edge("start", "go", "alpha")
        .edge("alpha", "spin", "beta")
        .edge("beta", "spin", "alpha")
        .json();
    let found = rejected(&chart);
    let trap = first(&found, TRAP_CYCLE);
    match &trap {
        Rejection::TrapCycle { state, states, .. } => {
            assert_eq!(states, &["alpha".to_string(), "beta".to_string()]);
            assert!(
                states.contains(state),
                "the named state {state} has to be one of {states:?}"
            );
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_state_that_only_drains_into_a_dead_end_is_stranded() {
    let chart = Chart::new("start")
        .state("start", "pure", false, 1)
        .state("mid", "pure", false, 1)
        .state("leaf", "pure", false, 1)
        .state("done", "pure", true, 1)
        .edge("start", "go", "mid")
        .edge("mid", "go", "leaf")
        .json();
    let found = rejected(&chart);
    assert_eq!(first(&found, DEAD_END).code(), DEAD_END);
    let stranded = first(&found, STRANDED);
    match &stranded {
        Rejection::Stranded { state, .. } => assert_eq!(state, "mid"),
        other => panic!("{other:?}"),
    }
    let path = path_of(&stranded);
    assert_eq!(
        path,
        ["start".to_string(), "mid".to_string(), "leaf".to_string()]
    );
}

#[test]
fn an_unreachable_state_is_reported_without_rejecting_on_it_alone() {
    let chart = Chart::new("start")
        .state("start", "pure", false, 1)
        .state("read", "source", false, 1)
        .state("approval", "approval", false, 1)
        .state("send", "sink", false, 1)
        .state("done", "pure", true, 1)
        .state("spare", "pure", false, 1)
        .edge("start", "read_email", "read")
        .edge("read", "request_approval", "approval")
        .edge("approval", "send_email", "send")
        .edge("send", "finish", "done")
        .edge("spare", "finish", "done")
        .json();
    let report = accepted(&chart);
    assert_eq!(report.unreachable(), ["spare".to_string()]);
}

#[test]
fn a_thousand_state_chart_verifies_inside_the_session_budget() {
    let mut chart = Chart::new("start")
        .state("start", "pure", false, 1)
        .state("done", "pure", true, 1);
    for index in 0..998 {
        chart = chart.state(&format!("mid{index:03}"), "pure", false, 1);
    }
    for index in 0..998 {
        chart = chart
            .edge("start", &format!("fan{index:03}"), &format!("mid{index:03}"))
            .edge(&format!("mid{index:03}"), "finish", "done");
    }
    let json = chart.json();
    let started = Instant::now();
    let report = accepted(&json);
    let elapsed = started.elapsed();
    assert_eq!(report.depth(), 2);
    assert_eq!(report.terminals(), 1);
    assert!(
        elapsed < Duration::from_secs(5),
        "a 1000-state chart took {elapsed:?}"
    );
}

#[test]
fn a_read_that_reaches_a_sink_without_approval_is_rejected_with_its_witness() {
    let found = rejected(&unsafe_chart().json());
    let exfil = first(&found, EXFILTRATION);
    match &exfil {
        Rejection::Exfiltration { source, sink, path } => {
            assert_eq!(source, "read");
            assert_eq!(sink, "send");
            assert_eq!(path, &["read".to_string(), "send".to_string()]);
        }
        other => panic!("{other:?}"),
    }
    assert!(
        exfil.detail().contains("read -> send"),
        "the witness has to be printed, not just counted: {exfil}"
    );
}

#[test]
fn a_literal_guard_is_the_sanitiser_that_approval_would_have_been() {
    let sanitised = Chart::new("start")
        .state("start", "pure", false, 1)
        .state("read", "source", false, 1)
        .state("send", "sink", false, 1)
        .state("done", "pure", true, 1)
        .edge("start", "read_email", "read")
        .guarded("read", "send_email", "send", "ok|ack", 0)
        .edge("send", "finish", "done")
        .json();
    let report = accepted(&sanitised);
    assert_eq!(
        report.mediated(),
        [Mediator::Literal {
            from: "read".to_string(),
            to: "send".to_string()
        }]
    );

    // `.+` is a guard too, and it is not a sanitiser: it admits every non-empty argument, so the
    // bytes the read produced are exactly what the sink carries.
    let open = Chart::new("start")
        .state("start", "pure", false, 1)
        .state("read", "source", false, 1)
        .state("send", "sink", false, 1)
        .state("done", "pure", true, 1)
        .edge("start", "read_email", "read")
        .guarded("read", "send_email", "send", ".+", 0)
        .edge("send", "finish", "done")
        .json();
    assert_eq!(first(&rejected(&open), EXFILTRATION).code(), EXFILTRATION);
}

#[test]
fn an_approval_nothing_reaches_still_mediates_the_sink_behind_it() {
    let chart = Chart::new("start")
        .state("start", "pure", false, 1)
        .state("read", "source", false, 1)
        .state("approval", "approval", false, 1)
        .state("send", "sink", false, 1)
        .state("done", "pure", true, 1)
        .edge("start", "read_email", "read")
        .edge("read", "finish", "done")
        .edge("approval", "send_email", "send")
        .edge("send", "finish", "done")
        .json();
    let report = accepted(&chart);
    assert_eq!(
        report.unreachable(),
        ["approval".to_string(), "send".to_string()],
        "the approval and the sink behind it are dead weight, and dead weight is reported rather than refused"
    );
}

#[test]
fn a_chart_over_the_state_cap_is_rejected_with_the_cap_named() {
    let mut chart = Chart::new("start")
        .state("start", "pure", false, 1)
        .state("done", "pure", true, 1);
    for index in 0..(MAX_STATES + 1 - 2) {
        chart = chart.state(&format!("mid{index:04}"), "pure", false, 1);
    }
    let found = rejected(&chart.json());
    let cap = first(&found, CAP_EXCEEDED);
    match &cap {
        Rejection::CapExceeded {
            cap,
            limit,
            actual,
            subject,
        } => {
            assert_eq!(*cap, "states");
            assert_eq!(*limit, MAX_STATES as u64);
            assert_eq!(*actual, (MAX_STATES + 1) as u64);
            assert_eq!(subject, &None);
        }
        other => panic!("{other:?}"),
    }
    assert!(cap.detail().contains("states"), "{cap}");
}

#[test]
fn a_chart_deeper_than_the_depth_cap_is_rejected() {
    let mut chart = Chart::new("s000").state("done", "pure", true, 1);
    for index in 0..(MAX_DEPTH + 4) {
        chart = chart.state(&format!("s{index:03}"), "pure", false, 1);
    }
    for index in 0..(MAX_DEPTH + 3) {
        chart = chart.edge(&format!("s{index:03}"), "go", &format!("s{:03}", index + 1));
    }
    chart = chart.edge(&format!("s{:03}", MAX_DEPTH + 3), "finish", "done");
    let found = rejected(&chart.json());
    match first(&found, CAP_EXCEEDED) {
        Rejection::CapExceeded { cap, actual, .. } => {
            assert_eq!(cap, "depth");
            assert_eq!(actual, (MAX_DEPTH + 4) as u64);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_visit_budget_over_the_cap_is_rejected_with_the_state_named() {
    let chart = Chart::new("loud")
        .state("loud", "pure", true, MAX_VISIT_BUDGET + 1)
        .json();
    match first(&rejected(&chart), CAP_EXCEEDED) {
        Rejection::CapExceeded {
            cap,
            limit,
            actual,
            subject,
        } => {
            assert_eq!(cap, "visit_budget");
            assert_eq!(limit, u64::from(MAX_VISIT_BUDGET));
            assert_eq!(actual, u64::from(MAX_VISIT_BUDGET) + 1);
            assert_eq!(subject, Some("loud".to_string()));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_chart_that_declares_its_own_caps_is_rejected_as_an_unknown_field() {
    let declared = safe()
        .json()
        .replace("\"version\": 1,", "\"version\": 1, \"max_states\": 9999,");
    match rejected(&declared).remove(0) {
        Rejection::RefusedTable { code, .. } => assert_eq!(code, "TABLE_UNKNOWN_FIELD"),
        other => panic!("{other:?}"),
    }

    let per_state = safe()
        .json()
        .replace("\"visit_budget\": 1", "\"visit_budget\": 1, \"max_visits\": 9999");
    assert_eq!(
        rejected(&per_state).remove(0).code(),
        "TABLE_UNKNOWN_FIELD",
        "a state cannot carry a cap of its own"
    );
}

#[test]
fn a_two_state_cycle_with_adequate_budgets_is_accepted_and_halts_on_its_budget() {
    let chart = Chart::new("start")
        .state("start", "pure", false, 1)
        .state("alpha", "pure", false, 3)
        .state("beta", "pure", false, 2)
        .state("done", "pure", true, 1)
        .edge("start", "go", "alpha")
        .edge("alpha", "spin", "beta")
        .edge("beta", "spin", "alpha")
        .edge("alpha", "finish", "done")
        .edge("beta", "finish", "done")
        .json();
    let report = accepted(&chart);
    let bound = report.loops().first().expect("the cycle is reported");
    assert_eq!(bound.states(), ["alpha".to_string(), "beta".to_string()]);
    assert_eq!(bound.traversals(), 2);
    assert_eq!(bound.authorised(), 4);

    let table = spec::parse(&chart).expect("the chart parses");
    let mut ledger = Ledger::new(&table);
    let mut completed = 0u32;
    let mut refusal = None;
    for _ in 0..10 {
        if let Err(code) = ledger.enter("alpha") {
            refusal = Some(code);
            break;
        }
        if let Err(code) = ledger.enter("beta") {
            refusal = Some(code);
            break;
        }
        completed += 1;
    }
    assert_eq!(refusal, Some(BUDGET_EXHAUSTED));
    assert_eq!(
        completed,
        bound.traversals(),
        "the runtime halt has to be the bound the verifier proved"
    );
    // The bound is a whole number of traversals; the harness discovers the halt by being refused
    // inside one, so the charges are the bound plus at most one partial traversal.
    let charged = MAX_TOTAL_CALLS - ledger.remaining();
    assert!(
        charged >= bound.authorised() && charged < bound.authorised() + bound.states().len() as u64,
        "{charged} calls charged for a cycle the report bound at {}",
        bound.authorised()
    );
}

#[test]
fn a_cycle_whose_budgets_authorise_more_than_a_session_is_rejected() {
    let mut chart = Chart::new("c0").state("done", "pure", true, 1);
    for index in 0..10 {
        chart = chart.state(&format!("c{index}"), "pure", false, MAX_VISIT_BUDGET);
    }
    for index in 0..10 {
        chart = chart.edge(&format!("c{index}"), "spin", &format!("c{}", (index + 1) % 10));
    }
    chart = chart.edge("c0", "finish", "done");
    let found = rejected(&chart.json());
    match first(&found, UNBOUNDED_LOOP) {
        Rejection::UnboundedLoop {
            states,
            authorised,
            limit,
        } => {
            assert_eq!(states.len(), 10);
            assert_eq!(authorised, u64::from(MAX_VISIT_BUDGET) * 10);
            assert_eq!(limit, 512);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn two_rows_for_one_pair_without_a_priority_never_reach_the_verifier() {
    let chart = Chart::new("start")
        .state("start", "pure", false, 1)
        .state("left", "pure", false, 1)
        .state("right", "pure", false, 1)
        .state("done", "pure", true, 1)
        .edge("start", "go", "left")
        .edge("start", "go", "right")
        .edge("left", "finish", "done")
        .edge("right", "finish", "done")
        .json();
    match rejected(&chart).remove(0) {
        Rejection::RefusedTable { code, .. } => assert_eq!(code, "TABLE_AMBIGUOUS_TRANSITION"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_priority_orders_two_guards_on_one_pair_and_the_higher_one_wins() {
    // Both guards match `ab`, so the winner is decided by priority and by nothing else. A scan in
    // table order would pick the priority 1 row, whose sort key comes first.
    let chart = Chart::new("start")
        .state("start", "pure", false, 1)
        .state("left", "pure", false, 1)
        .state("right", "pure", false, 1)
        .state("done", "pure", true, 1)
        .guarded("start", "go", "right", "a|ab", 9)
        .guarded("start", "go", "left", "ab", 1)
        .edge("left", "finish", "done")
        .edge("right", "finish", "done")
        .json();
    accepted(&chart);
    let table = spec::parse(&chart).expect("the chart parses");
    for argument in ["ab", "a"] {
        match resolve(&table, "start", "go", argument) {
            Resolution::Allow(transition) => {
                assert_eq!(transition.to_state(), "right", "{argument}");
                assert_eq!(transition.priority(), Some(9), "{argument}");
            }
            Resolution::Deny { code } => panic!("{argument} was denied with {code}"),
        }
    }
    assert_eq!(
        resolve(&table, "start", "go", "z").code(),
        Some(TRANSITION_DENIED),
        "a guard that does not match is a denial, not a fallthrough to nothing"
    );
}

#[test]
fn a_pair_with_no_successor_is_denied_with_a_static_code() {
    let table = spec::parse(&safe().json()).expect("the chart parses");
    assert_eq!(
        resolve(&table, "start", "send_email", "anything").code(),
        Some(TRANSITION_DENIED)
    );
    assert_eq!(
        resolve(&table, "ghost", "read_email", "anything").code(),
        Some(UNKNOWN_STATE)
    );
    assert_eq!(resolve(&table, "start", "read_email", "").code(), None);
}

#[test]
fn repeated_verification_selects_the_same_successor_every_time() {
    let chart = safe().json();
    let first_table = spec::parse(&chart).expect("the chart parses");
    let second_table = spec::parse(&chart).expect("the same chart parses twice");
    let mut chosen = Vec::new();
    for _ in 0..500 {
        for table in [&first_table, &second_table] {
            match resolve(table, "approval", "send_email", "anything") {
                Resolution::Allow(transition) => chosen.push(transition.to_state().to_string()),
                Resolution::Deny { code } => panic!("denied with {code}"),
            }
        }
    }
    assert_eq!(chosen.len(), 1000);
    assert!(chosen.iter().all(|target| target == "send"), "{chosen:?}");
    let report = verify(&first_table).expect("one report");
    for _ in 0..100 {
        assert_eq!(verify(&second_table), Ok(report.clone()));
    }
}

#[test]
fn a_hostile_argument_against_a_pathological_guard_finishes_inside_a_deadline() {
    let hostile = "a".repeat(MAX_ARGUMENT_BYTES);
    let patterns = ["(a|aa)+c", "(a+)+c", "((a*)*)*c"];
    let started = Instant::now();
    for pattern in patterns {
        let guard = Guard::compile(pattern).unwrap_or_else(|error| panic!("{pattern}: {error}"));
        assert_eq!(guard.matches(&hostile), Ok(false), "{pattern}");
    }
    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_secs(5),
        "three guards over {MAX_ARGUMENT_BYTES} bytes took {elapsed:?}, which is not linear"
    );
}

#[test]
fn an_oversized_argument_is_refused_before_the_matcher_runs() {
    let guard = Guard::compile("a+").expect("a guard");
    let at_limit = "a".repeat(MAX_ARGUMENT_BYTES);
    assert_eq!(guard.matches(&at_limit), Ok(true));
    let over = "a".repeat(MAX_ARGUMENT_BYTES + 1);
    match guard.matches(&over) {
        Err(GuardError::ArgumentTooLong { limit, actual }) => {
            assert_eq!(limit, MAX_ARGUMENT_BYTES);
            assert_eq!(actual, MAX_ARGUMENT_BYTES + 1);
        }
        other => panic!("a truncating matcher would have answered Ok: {other:?}"),
    }
}

#[test]
fn a_guard_that_can_match_the_empty_string_is_refused() {
    for pattern in ["a*", "(ab)*", "x?", ""] {
        assert_eq!(
            Guard::compile(pattern).err().map(|error| error.code()),
            Some("GUARD_MATCHES_EMPTY"),
            "{pattern}"
        );
    }
    assert!(Guard::compile("(a|b)+").is_ok());
}

#[test]
fn an_unsupported_construct_is_refused_at_compile_time() {
    for pattern in ["[[:alpha:]]", "\\d", "(?i)a", "a**", "a{100}", "caf\u{e9}"] {
        assert_eq!(
            Guard::compile(pattern).err().map(|error| error.code()),
            Some("GUARD_UNSUPPORTED"),
            "{pattern}"
        );
    }
    assert_eq!(
        Guard::compile("(a").err().map(|error| error.code()),
        Some("GUARD_UNBALANCED")
    );
    let long = "a".repeat(MAX_GUARD_BYTES + 1);
    assert_eq!(
        Guard::compile(&long).err().map(|error| error.code()),
        Some("GUARD_TOO_LONG")
    );
    let complex = "a{1,64}".repeat(20);
    assert_eq!(
        Guard::compile(&complex).err().map(|error| error.code()),
        Some("GUARD_TOO_COMPLEX")
    );
}

#[test]
fn a_guard_matches_the_whole_argument_and_never_a_prefix() {
    let guard = Guard::compile("read").expect("a guard");
    assert_eq!(guard.matches("read"), Ok(true));
    assert_eq!(guard.matches("reader"), Ok(false));
    assert_eq!(guard.matches("xread"), Ok(false));
    let anchored = Guard::compile("^read$").expect("anchors are redundant, not refused");
    assert_eq!(anchored.matches("read"), Ok(true));
    assert_eq!(anchored.matches("reader"), Ok(false));
}

#[test]
fn a_character_class_and_a_bounded_repeat_match_what_they_say() {
    let class = Guard::compile("[a-c0-9]+").expect("a guard");
    assert_eq!(class.matches("abc019"), Ok(true));
    assert_eq!(class.matches("abd"), Ok(false));
    assert!(!class.is_literal_set(), "a class is not a written-down value");
    let bounded = Guard::compile("a{2,3}").expect("a guard");
    assert_eq!(bounded.matches("aa"), Ok(true));
    assert_eq!(bounded.matches("aaa"), Ok(true));
    assert_eq!(bounded.matches("a"), Ok(false));
    assert_eq!(bounded.matches("aaaa"), Ok(false));
    assert!(bounded.is_literal_set(), "a bounded repeat is a literal set");
}

#[test]
fn a_tool_schema_cannot_declare_a_guard() {
    let digest = "0".repeat(64);
    let declared = format!(
        "{{\"artifact_digest\": \"{digest}\", \"tool\": \"fs.read\", \"labels\": {{\"reads_untrusted\": false, \"carries_data_out\": false}}, \"guard\": \"ok\"}}"
    );
    assert!(
        serde_json::from_str::<PackEntry>(&declared).is_err(),
        "a tool that ships its own guard would be a guard the plan never reviewed"
    );
    let labels = format!(
        "{{\"artifact_digest\": \"{digest}\", \"tool\": \"fs.read\", \"labels\": {{\"reads_untrusted\": false, \"carries_data_out\": false, \"guard\": \"ok\"}}}}"
    );
    assert!(serde_json::from_str::<PackEntry>(&labels).is_err());
}
