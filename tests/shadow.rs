//! The shadow pass is only worth its cost if a disagreement changes something. Every test here follows
//! the same shape: a re-check double answers, the fast path has already answered, and the assertion is
//! about what happened after the two were compared — an alarm, a hold, or nothing.

use specfence::catalog::Pack;
use specfence::lock::Lock;
use specfence::shadow::{
    Alarm, Decision, Mode, Recheck, RecheckRequest, SampleRate, ShadowConfig, ShadowPass,
    SessionFacts, DEFAULT_ONE_IN,
};
use specfence::spec::{self, SpecError, ValidatedTable};
use std::cell::{Cell, RefCell};

const SAFE: &str = include_str!("fixtures/safe.json");

/// The pin the suite decides against, addressed from the package root, which is the working
/// directory cargo gives an integration test binary.
const PIN: &str = "tests/fixtures/catalog.lock";

/// A session id that falls inside a one-in-a-thousand sample, and one that does not. Both are fixed by the
/// digest of the id, so neither can drift with the order a test runs in.
const SAMPLED: &str = "shadow-66";
const UNSAMPLED: &str = "quiet-session";

/// What one re-check was handed, kept so a test can assert the alarm names the same artifacts the
/// implementation saw.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Asked {
    session: String,
    table_hash: String,
    catalog_hash: String,
    fast: Decision,
}

/// The stand-in for the renderer of issue #16.
///
/// It answers with whatever it was last told, so a test can corrupt it exactly as a wrong renderer is
/// wrong — it renders a table that is not the one the fast path read, and reaches the other decision —
/// then repair it and watch the pass answer the repaired verdict. It counts its calls, because the whole
/// latency claim of the off and sampled modes is a count of zero.
struct Renderer {
    answer: RefCell<Result<Decision, String>>,
    calls: Cell<usize>,
    asked: RefCell<Vec<Asked>>,
}

impl Renderer {
    fn answering(answer: Result<Decision, String>) -> Renderer {
        Renderer {
            answer: RefCell::new(answer),
            calls: Cell::new(0),
            asked: RefCell::new(Vec::new()),
        }
    }

    /// A renderer that reaches the opposite of `fast`, which is what a corrupted renderer does when the
    /// bytes it renders are not the bytes the fast path decided on.
    fn contradicting(fast: Decision) -> Renderer {
        Renderer::answering(Ok(other(fast)))
    }

    fn calls(&self) -> usize {
        self.calls.get()
    }

    fn repair(&self, answer: Result<Decision, String>) {
        *self.answer.borrow_mut() = answer;
    }

    fn asked(&self) -> Vec<Asked> {
        self.asked.borrow().clone()
    }
}

impl Recheck for Renderer {
    type Failure = String;

    fn recheck(&self, request: &RecheckRequest<'_>) -> Result<Decision, Self::Failure> {
        self.calls.set(self.calls.get() + 1);
        self.asked.borrow_mut().push(Asked {
            session: request.session().to_string(),
            table_hash: request.table_hash().to_string(),
            catalog_hash: request.catalog_hash().to_string(),
            fast: request.fast(),
        });
        self.answer.borrow().clone()
    }
}

fn other(decision: Decision) -> Decision {
    match decision {
        Decision::Allow => Decision::Deny,
        Decision::Deny => Decision::Allow,
    }
}

/// The two artifacts a session is decided under: one frozen table and one pin, both real.
struct Fixture {
    table: ValidatedTable,
    catalog: String,
}

impl Fixture {
    fn new() -> Fixture {
        Fixture::around(SAFE)
    }

    fn around(source: &str) -> Fixture {
        let table = spec::parse(source).expect("the fixture is a valid table");
        let catalog = Lock::load(PIN)
            .expect("the pin fixture parses")
            .hash()
            .expect("the pin fixture hashes");
        Fixture { table, catalog }
    }

    /// One observation, so a test says what the fast path decided and what came back.
    fn observe<R: Recheck>(
        &self,
        pass: &mut ShadowPass<R>,
        session: &str,
        fast: Decision,
    ) -> Option<Alarm> {
        let facts = SessionFacts::new(session, &self.table, &self.catalog, fast);
        pass.observe(&facts)
    }
}

/// A table with the same shape as the safe fixture and a different visit budget, so it has a different
/// hash and escalation on one cannot leak to the other.
fn other_table() -> ValidatedTable {
    spec::parse(&SAFE.replace("\"visit_budget\": 1}", "\"visit_budget\": 2}"))
        .expect("the modified fixture is still a valid table")
}

#[test]
fn the_default_rate_is_one_session_in_a_thousand() {
    assert_eq!(DEFAULT_ONE_IN, 1000);
    assert_eq!(SampleRate::DEFAULT.one_in(), DEFAULT_ONE_IN);
    assert_eq!(
        ShadowConfig::default().mode(),
        Mode::Sampled(SampleRate::DEFAULT),
        "a deployment that never reads the setting still samples"
    );
    assert_eq!(ShadowConfig::DEFAULT, ShadowConfig::default());
}

#[test]
fn a_rate_of_zero_is_refused() {
    assert_eq!(SampleRate::new(0), None, "zero is a mode, not a rate");
    assert!(SampleRate::new(1).is_some());
}

#[test]
fn the_reported_codes_are_stable() {
    assert_eq!(
        Alarm::DISAGREEMENT,
        "SHADOW_DISAGREEMENT",
        "a log filter names this one string, so the value is the owner's and nothing else's"
    );
    assert_eq!(Alarm::UNAVAILABLE, "SHADOW_RECHECK_UNAVAILABLE");
}

#[test]
fn off_re_checks_nothing() {
    let fixture = Fixture::new();
    let mut pass = ShadowPass::new(ShadowConfig::off(), Renderer::contradicting(Decision::Allow));
    for index in 0..500 {
        let session = format!("session-{index}");
        assert_eq!(fixture.observe(&mut pass, &session, Decision::Allow), None);
    }
    assert_eq!(
        pass.recheck().calls(),
        0,
        "with sampling off the session path pays no re-check, which is the whole latency claim"
    );
    assert!(pass.alarms().is_empty());
}

#[test]
fn strict_re_checks_every_session() {
    let fixture = Fixture::new();
    let mut pass = ShadowPass::new(ShadowConfig::strict(), Renderer::answering(Ok(Decision::Allow)));
    for index in 0..50 {
        let session = format!("session-{index}");
        assert_eq!(fixture.observe(&mut pass, &session, Decision::Allow), None);
    }
    assert_eq!(pass.recheck().calls(), 50, "strict mode re-checks all of them");
}

#[test]
fn the_sample_is_the_documented_fraction() {
    let rate = SampleRate::new(10).expect("ten is a rate");
    let fixture = Fixture::new();
    let mut pass = ShadowPass::new(
        ShadowConfig::sampled(rate),
        Renderer::answering(Ok(Decision::Allow)),
    );
    let mut selected = 0;
    for index in 0..20_000 {
        let session = format!("session-{index}");
        if rate.samples(&session) {
            selected += 1;
        }
        assert_eq!(fixture.observe(&mut pass, &session, Decision::Allow), None);
    }
    assert_eq!(
        pass.recheck().calls(),
        selected,
        "the pass re-checks exactly the sessions the configured rate selects"
    );
    assert!(
        (1_800..=2_200).contains(&selected),
        "one in ten of twenty thousand sessions is about two thousand, got {selected}"
    );
}

#[test]
fn the_same_session_is_sampled_in_every_run() {
    let rate = SampleRate::new(3).expect("three is a rate");
    let golden: Vec<bool> = (1..=6)
        .map(|index| rate.samples(&format!("session-{index}")))
        .collect();
    assert_eq!(
        golden,
        vec![false, false, true, true, false, false],
        "the sample is a digest of the session id, so it is the same in every process and in the replay \
         of any alarm"
    );
}

#[test]
fn a_corrupted_renderer_raises_an_alarm_naming_both_decisions() {
    let fixture = Fixture::new();
    let mut pass = ShadowPass::new(ShadowConfig::strict(), Renderer::contradicting(Decision::Allow));
    let alarm = fixture
        .observe(&mut pass, "session-1", Decision::Allow)
        .expect("a renderer that reaches the other decision must raise an alarm; none was raised");
    assert_eq!(alarm.code(), Alarm::DISAGREEMENT);
    assert_eq!(
        alarm.decisions(),
        Some((Decision::Allow, Decision::Deny)),
        "the alarm carries both decisions, not just the one that surprised it"
    );
    let line = alarm.describe();
    assert!(
        line.contains("allow") && line.contains("deny"),
        "the operator is told which two decisions disagree: {line}"
    );
    assert_eq!(alarm.session(), "session-1");
    assert_eq!(alarm.table_hash(), spec::table_hash(&fixture.table));
    assert_eq!(alarm.catalog_hash(), fixture.catalog);
    assert_eq!(pass.alarms().len(), 1);
}

#[test]
fn a_corrupted_renderer_that_admits_is_caught_too() {
    let fixture = Fixture::new();
    let mut pass = ShadowPass::new(ShadowConfig::strict(), Renderer::contradicting(Decision::Deny));
    let alarm = fixture
        .observe(&mut pass, "session-2", Decision::Deny)
        .expect("a renderer that admits what the fast path denied is a disagreement too");
    assert_eq!(alarm.decisions(), Some((Decision::Deny, Decision::Allow)));
    assert_eq!(pass.quarantine().len(), 1);
}

#[test]
fn an_agreeing_re_check_raises_nothing() {
    let fixture = Fixture::new();
    let mut pass = ShadowPass::new(ShadowConfig::strict(), Renderer::answering(Ok(Decision::Deny)));
    assert_eq!(fixture.observe(&mut pass, "session-3", Decision::Deny), None);
    assert_eq!(pass.recheck().calls(), 1, "the re-check did run");
    assert!(pass.alarms().is_empty());
    assert!(pass.quarantine().is_empty());
}

#[test]
fn a_re_check_that_cannot_run_alarms_and_quarantines_nothing() {
    let fixture = Fixture::new();
    let mut pass = ShadowPass::new(
        ShadowConfig::strict(),
        Renderer::answering(Err("everystate exited 3".to_string())),
    );
    let alarm = fixture
        .observe(&mut pass, "session-4", Decision::Allow)
        .expect("a re-check with no verdict must be reported; silence reads as agreement");
    assert_eq!(alarm.code(), Alarm::UNAVAILABLE);
    assert_eq!(alarm.decisions(), None, "there was no second decision to compare");
    assert!(alarm.describe().contains("everystate exited 3"));
    assert!(
        !pass.quarantine().holds("session-4"),
        "a checker that could not run is not evidence against the session"
    );
    assert_eq!(pass.alarms().len(), 1);
}

#[test]
fn a_disagreement_quarantines_and_release_lifts_it() {
    let fixture = Fixture::new();
    let mut pass = ShadowPass::new(ShadowConfig::strict(), Renderer::contradicting(Decision::Allow));
    fixture
        .observe(&mut pass, "session-5", Decision::Allow)
        .expect("the disagreement is the reason for the hold");
    assert!(pass.quarantine().holds("session-5"));
    assert_eq!(pass.quarantine().len(), 1);
    assert!(pass.release("session-5"), "release reports the hold it lifted");
    assert!(
        !pass.quarantine().holds("session-5"),
        "the hold is reversible in one step"
    );
    assert!(pass.quarantine().is_empty());
    assert!(
        !pass.release("session-5"),
        "releasing a session nobody holds changes nothing"
    );
    fixture
        .observe(&mut pass, "session-5", Decision::Allow)
        .expect("the next disagreement holds it again");
    assert!(
        pass.quarantine().holds("session-5"),
        "a released session can be quarantined again, so the release is not a permanent amnesty"
    );
}

#[test]
fn releasing_one_session_leaves_the_others_held() {
    let fixture = Fixture::new();
    let mut pass = ShadowPass::new(ShadowConfig::strict(), Renderer::contradicting(Decision::Allow));
    for session in ["session-6", "session-7"] {
        fixture
            .observe(&mut pass, session, Decision::Allow)
            .expect("both sessions disagree");
    }
    assert_eq!(pass.quarantine().len(), 2);
    assert!(pass.release("session-6"));
    assert!(pass.quarantine().holds("session-7"));
    let held: Vec<&str> = pass.quarantine().sessions().collect();
    assert_eq!(held, vec!["session-7"], "the operator sees who is still held");
}

#[test]
fn a_table_that_disagreed_is_checked_on_every_later_session() {
    let fixture = Fixture::new();
    let rate = SampleRate::new(1000).expect("a thousand is a rate");
    let mut pass = ShadowPass::new(
        ShadowConfig::sampled(rate),
        Renderer::answering(Ok(other(Decision::Allow))),
    );
    assert!(pass.config().samples(SAMPLED), "the fixture id is in the sample");
    assert!(!pass.config().samples(UNSAMPLED), "the fixture id is outside it");
    fixture
        .observe(&mut pass, SAMPLED, Decision::Allow)
        .expect("the sampled session disagrees");
    assert_eq!(pass.recheck().calls(), 1);
    pass.recheck().repair(Ok(Decision::Allow));
    assert_eq!(fixture.observe(&mut pass, UNSAMPLED, Decision::Allow), None);
    assert_eq!(
        pass.recheck().calls(),
        2,
        "a table that disagreed once is re-checked on every later session, whatever the rate says"
    );
}

#[test]
fn escalation_is_per_table_not_global() {
    let first = Fixture::new();
    let second = Fixture {
        table: other_table(),
        catalog: first.catalog.clone(),
    };
    assert_ne!(
        spec::table_hash(&first.table),
        spec::table_hash(&second.table),
        "the second fixture is a different table, or escalation would be untested"
    );
    let rate = SampleRate::new(1000).expect("a thousand is a rate");
    let mut pass = ShadowPass::new(
        ShadowConfig::sampled(rate),
        Renderer::answering(Ok(other(Decision::Allow))),
    );
    first
        .observe(&mut pass, SAMPLED, Decision::Allow)
        .expect("the first table disagrees");
    assert_eq!(
        second.observe(&mut pass, UNSAMPLED, Decision::Allow),
        None,
        "a table that has never disagreed is still sampled, or escalation would be strict mode"
    );
    assert_eq!(pass.recheck().calls(), 1);
}

#[test]
fn the_alarm_names_the_table_the_re_checker_saw() {
    let fixture = Fixture::new();
    let mut pass = ShadowPass::new(ShadowConfig::strict(), Renderer::contradicting(Decision::Allow));
    let alarm = fixture
        .observe(&mut pass, "session-8", Decision::Allow)
        .expect("the disagreement is reported");
    let asked = pass.recheck().asked();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].session, alarm.session());
    assert_eq!(asked[0].table_hash, alarm.table_hash());
    assert_eq!(asked[0].catalog_hash, alarm.catalog_hash());
    assert_eq!(asked[0].fast, Decision::Allow);
    assert_eq!(
        alarm.table_hash(),
        spec::table_hash(&fixture.table),
        "the name in the alarm is the hash of the table that was re-checked"
    );
}

#[test]
fn an_alarm_serialises_with_both_decisions_and_both_hashes() {
    let fixture = Fixture::new();
    let mut pass = ShadowPass::new(ShadowConfig::strict(), Renderer::contradicting(Decision::Allow));
    let alarm = fixture
        .observe(&mut pass, "session-9", Decision::Allow)
        .expect("the disagreement is reported");
    let record = serde_json::to_value(&alarm).expect("an alarm is a record a log can carry");
    assert_eq!(record["session"], "session-9");
    assert_eq!(record["table_hash"], spec::table_hash(&fixture.table));
    assert_eq!(record["catalog_hash"], fixture.catalog.as_str());
    assert_eq!(
        record["kind"],
        serde_json::json!({"disagreement": {"fast": "allow", "shadow": "deny"}}),
        "the record carries both decisions, which is what makes it reproducible offline"
    );
}

#[test]
fn taking_the_alarms_empties_the_record() {
    let fixture = Fixture::new();
    let mut pass = ShadowPass::new(ShadowConfig::strict(), Renderer::contradicting(Decision::Allow));
    fixture
        .observe(&mut pass, "session-10", Decision::Allow)
        .expect("the disagreement is reported");
    let drained = pass.take_alarms();
    assert_eq!(drained.len(), 1);
    assert!(
        pass.alarms().is_empty(),
        "a deployment drains the record rather than growing it for the life of the process"
    );
}

#[test]
fn the_rate_cannot_arrive_in_a_chart() {
    let at_table = SAFE.replace("\"version\": 1,", "\"version\": 1, \"sample_rate\": 0,");
    match spec::parse(&at_table) {
        Err(SpecError::UnknownField(field)) => assert_eq!(field, "sample_rate"),
        other => panic!("a chart that carries a sample rate must be refused, got {other:?}"),
    }
    let at_row = SAFE.replace("\"terminal\": false,", "\"terminal\": false, \"sample_rate\": 0,");
    match spec::parse(&at_row) {
        Err(SpecError::UnknownField(field)) => assert_eq!(field, "sample_rate"),
        other => panic!("a state row that carries a sample rate must be refused, got {other:?}"),
    }
}

#[test]
fn the_rate_cannot_arrive_in_a_catalog() {
    let document = r#"{"id": "filesystem", "version": "1.0.0", "entries": [], "sample_rate": 1000}"#;
    assert!(
        serde_json::from_str::<Pack>(document).is_err(),
        "a pack that carries a sample rate is not a pack"
    );
}
