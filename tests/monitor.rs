//! The monitor's four claims, driven through the only surface a worker has.
//!
//! Every test here except the two measurements goes through [`Monitor::serve`] or [`Monitor::prepare`]
//! with a frame string, because a frame is what a worker can produce. The credentials, the entropy and
//! the clock are the deployment's seams, so they are this fixture's too.

pub mod support;

use serde_json::{json, Value};
use specfence::verifier;
use specfence::lock::Lock;
use specfence::monitor::{
    verify, ApprovalId, BreakReason, Clock, Config, Credential, Deny, Guards, Limits, MemorySink,
    Monitor, OpaqueGuards, Prepared, Refusal, SessionId, SessionToken, Sink, ToolCall, Unavailable,
    Upstream, SESSION_HELD,
};
use specfence::spec;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;
use support::{CATALOG_LOCK, TOOL_NOTES};

const TABLE: &str = include_str!("fixtures/monitor.json");
const BUDGET: &str = include_str!("fixtures/budget.json");

/// A table whose entry state is terminal and still carries a row, so the terminal rule is exercised
/// rather than skipped by a lookup that would have failed anyway.
const OPEN_END: &str = include_str!("fixtures/open_end.json");

/// One state in the shape the parser accepts. The benchmark below names the states it generates, so the
/// only thing this fixture carries is the field set.
const STATE: &str = include_str!("fixtures/state.json");

const READ: &str = "fs.read";
const WRITE: &str = "fs.write";
const HELD_READ: &str = "seed-for-read-1";
const HELD_WRITE: &str = "seed-for-write-1";
const SECRETS: [(&str, &str); 2] = [(READ, HELD_READ), (WRITE, HELD_WRITE)];

/// The word a completion is answered with. The monitor's own copy is private to its wire module, so the
/// suite states the literal once: a rename on either side has to fail a test rather than reach a worker.
const COMPLETED: &str = "COMPLETED";

/// The word the audit log writes for a call whose executor returned. Named once for the same reason: the
/// tamper test below has to rewrite the exact token the log holds.
const COMPLETE: &str = "COMPLETE";

/// A clock a test can move: an approval past its TTL is arithmetic, not a sleep.
#[derive(Default)]
struct ManualClock(AtomicU64);

impl Clock for ManualClock {
    fn now_ms(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
}

impl ManualClock {
    fn advance(&self, millis: u64) {
        self.0.fetch_add(millis, Ordering::SeqCst);
    }
}

/// The upstream the monitor calls, standing in for tool servers the worker cannot reach.
#[derive(Default)]
struct Recorder {
    calls: AtomicUsize,
    seen: std::sync::Mutex<Vec<String>>,
}

impl Upstream for Recorder {
    fn call(&self, credential: &Credential, call: &ToolCall) -> Result<String, Unavailable> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.seen
            .lock()
            .expect("the recorder")
            .push(format!("{credential:?}"));
        Ok(format!("ran {}", call.tool()))
    }
}

/// A sink that keeps nothing: the benchmark measures a decision, not the trail.
struct Discard;

impl Sink for Discard {
    fn append(&self, _line: &str) -> Result<(), Unavailable> {
        Ok(())
    }
}

struct Harness {
    monitor: Arc<Monitor>,
    sink: Arc<MemorySink>,
    clock: Arc<ManualClock>,
    upstream: Arc<Recorder>,
}

fn harness(table: &str, secrets: &[(&str, &str)]) -> Harness {
    harness_of(table, secrets, Arc::new(OpaqueGuards))
}

/// The one place this suite turns table JSON into a table the monitor accepts.
fn table_of(source: &str) -> spec::ValidatedTable {
    spec::parse(source).expect("the monitor fixture parses")
}

fn harness_of(table: &str, secrets: &[(&str, &str)], guards: Arc<dyn Guards>) -> Harness {
    let pin = Lock::load(CATALOG_LOCK).expect("the pinned catalog");
    let parsed = table_of(table);
    let sink = Arc::new(MemorySink::new());
    let clock = Arc::new(ManualClock::default());
    let upstream = Arc::new(Recorder::default());
    let mut config = Config::new(upstream.clone());
    config.sink = sink.clone();
    config.clock = clock.clone();
    config.guards = guards;
    let monitor = Monitor::new(&parsed, &pin, secrets, config).expect("a monitor");
    Harness {
        monitor: Arc::new(monitor),
        sink,
        clock,
        upstream,
    }
}

impl Harness {
    fn open(&self) -> (SessionId, SessionToken) {
        self.monitor.open_session().expect("a session")
    }

    fn text(&self) -> String {
        self.sink.text()
    }

    /// Walk a fresh session to the approval state: read from `start`, then write from `read`.
    fn to_approval(&self, token: &SessionToken) {
        completed(&self.monitor.serve(&frame(token, "start", READ, "{}")));
        completed(&self.monitor.serve(&frame(token, "read", WRITE, "{}")));
    }

    fn grant(&self, session: &SessionId, path: &str) -> ApprovalId {
        let args = json!({ "path": path });
        let call = ToolCall::decode("approval", WRITE, args).expect("a call");
        self.monitor.grant(session, &call).expect("a grant")
    }
}

fn frame(token: &SessionToken, state: &str, tool: &str, args: &str) -> String {
    format!(
        r#"{{"token":"{}","state":"{state}","tool":"{tool}","args":{args}}}"#,
        token.reveal()
    )
}

fn with_approval(
    token: &SessionToken,
    state: &str,
    tool: &str,
    args: &str,
    approval: &ApprovalId,
) -> String {
    let mut framed = frame(token, state, tool, args);
    framed.insert_str(
        framed.len() - 1,
        &format!(r#","approval":"{}""#, approval.reveal()),
    );
    framed
}

fn call_of(tool: &str, args: &str) -> ToolCall {
    let parsed: Value = serde_json::from_str(args).expect("args are JSON");
    ToolCall::decode("approval", tool, parsed).expect("a call")
}

fn tools() -> Arc<Recorder> {
    Arc::new(Recorder::default())
}

fn field(reply: &str, name: &str) -> String {
    let parsed: Value = serde_json::from_str(reply).expect("a reply is JSON");
    parsed[name].as_str().expect("a string field").to_string()
}

fn rejected(reply: &str) -> String {
    assert_ne!(field(reply, "reply"), COMPLETED, "{reply}");
    field(reply, "code")
}

fn completed(reply: &str) {
    assert_eq!(field(reply, "reply"), COMPLETED, "{reply}");
}

fn lines(text: &str) -> Vec<String> {
    text.lines().map(str::to_string).collect()
}

#[test]
fn every_unrecognised_input_denies() {
    let h = harness(TABLE, &SECRETS);
    let denied = Deny::TransitionDenied.code();
    // One session per refusal: three refusals for one guardrail from one session is a hold, which is what
    // `tests/rollout.rs` asserts. This test is about the code each unrecognised input answers with.
    for (state, tool) in [("start", "fs.exec"), ("start", WRITE), ("nowhere", READ)] {
        let (_, token) = h.open();
        assert_eq!(rejected(&h.monitor.serve(&frame(&token, state, tool, "{}"))), denied);
    }
    let (_, token) = h.open();
    assert_eq!(
        rejected(&h.monitor.serve(&frame(&token, "start", READ, "[1]"))),
        Deny::ArgumentInvalid.code()
    );
    completed(&h.monitor.serve(&frame(&token, "start", READ, r#"{"path":"a.txt"}"#)));
    assert_eq!(rejected(&h.monitor.serve(&frame(&token, "read", READ, "{}"))), denied);
}

#[test]
fn a_terminal_state_denies_even_with_a_row() {
    let h = harness(OPEN_END, &SECRETS);
    let (_, token) = h.open();
    assert_eq!(
        rejected(&h.monitor.serve(&frame(&token, "end", READ, "{}"))),
        Deny::TransitionDenied.code()
    );
}

#[test]
fn the_higher_priority_successor_wins() {
    let h = harness(TABLE, &SECRETS);
    let (_, token) = h.open();
    completed(&h.monitor.serve(&frame(&token, "start", READ, "{}")));
    // `start` carries two rows for fs.read: priority 1 to `read` and priority 0 to the terminal `done`.
    // Only the first is real, and only from `read` does fs.write route at all.
    completed(&h.monitor.serve(&frame(&token, "read", WRITE, "{}")));
}

struct Panicking;

impl Guards for Panicking {
    fn admits(&self, _guard: Option<&str>, _call: &ToolCall) -> bool {
        panic!("the injected fault");
    }
}

#[test]
fn a_panicking_guard_denies_and_the_monitor_stays_up() {
    let h = harness_of(TABLE, &SECRETS, Arc::new(Panicking));
    let (_, token) = h.open();
    let reply = h.monitor.serve(&frame(&token, "start", READ, "{}"));
    assert_eq!(rejected(&reply), Deny::InternalDeny.code());
    assert_eq!(h.upstream.calls.load(Ordering::SeqCst), 0);
    // the process is still here and still refusing: a second call answers the same way
    let again = h.monitor.serve(&frame(&token, "start", READ, "{}"));
    assert_eq!(rejected(&again), Deny::InternalDeny.code());
    assert_eq!(verify(&h.text()).expect("the chain holds").entries(), 2);
}

#[test]
fn the_closed_enums_keep_their_codes() {
    let denies = [
        (Deny::TransitionDenied, verifier::TRANSITION_DENIED),
        (Deny::StateTimeout, "STATE_TIMEOUT"),
        (Deny::BudgetExhausted, verifier::BUDGET_EXHAUSTED),
        (Deny::ArgumentInvalid, "ARGUMENT_INVALID"),
        (Deny::CatalogMismatch, "CATALOG_MISMATCH"),
        (Deny::InternalDeny, "INTERNAL_DENY"),
        (Deny::SessionHeld, SESSION_HELD),
    ];
    for (deny, code) in denies {
        assert_eq!(deny.code(), code);
    }
    assert_eq!(Deny::ALL.len(), denies.len());
    let refusals = [
        (Refusal::NoToken, "SESSION_NO_TOKEN"),
        (Refusal::WrongToken, "SESSION_WRONG_TOKEN"),
        (Refusal::EndedSession, "SESSION_ENDED"),
        (Refusal::MalformedFrame, "SESSION_MALFORMED"),
    ];
    for (refusal, code) in refusals {
        assert_eq!(refusal.code(), code);
    }
    assert_eq!(Refusal::ALL.len(), refusals.len());
}

#[test]
fn a_state_that_outlives_its_deadline_denies() {
    let h = harness(TABLE, &SECRETS);
    let (_, token) = h.open();
    h.clock.advance(Limits::DEFAULT.state_ttl_ms + 1);
    assert_eq!(
        rejected(&h.monitor.serve(&frame(&token, "start", READ, "{}"))),
        Deny::StateTimeout.code()
    );
}

#[test]
fn a_state_past_its_visit_budget_denies() {
    let h = harness(BUDGET, &SECRETS);
    let (_, token) = h.open();
    completed(&h.monitor.serve(&frame(&token, "start", READ, "{}")));
    completed(&h.monitor.serve(&frame(&token, "spin", WRITE, "{}")));
    assert_eq!(
        rejected(&h.monitor.serve(&frame(&token, "start", READ, "{}"))),
        Deny::BudgetExhausted.code()
    );
}

#[test]
fn a_tool_the_monitor_cannot_reach_denies() {
    let h = harness(TABLE, &[(READ, HELD_READ)]);
    let (_, token) = h.open();
    completed(&h.monitor.serve(&frame(&token, "start", READ, "{}")));
    assert_eq!(
        rejected(&h.monitor.serve(&frame(&token, "read", WRITE, "{}"))),
        Deny::CatalogMismatch.code()
    );
    assert_eq!(h.upstream.calls.load(Ordering::SeqCst), 1);
}

#[test]
fn a_credential_the_pin_refuses_is_refused_at_construction() {
    let pin = Lock::load(CATALOG_LOCK).expect("the pin");
    let table = spec::parse(TABLE).expect("a table");
    let dual = Monitor::new(&table, &pin, &[(TOOL_NOTES, HELD_READ)], Config::new(tools()));
    assert_eq!(dual.err(), Some(Deny::CatalogMismatch));
    let unpinned = Monitor::new(&table, &pin, &[("fs.exec", HELD_READ)], Config::new(tools()));
    assert_eq!(unpinned.err(), Some(Deny::CatalogMismatch));
}

#[test]
fn a_broken_chain_names_the_first_bad_index() {
    let h = harness(TABLE, &SECRETS);
    let (_, token) = h.open();
    completed(&h.monitor.serve(&frame(&token, "start", READ, "{}")));
    completed(&h.monitor.serve(&frame(&token, "read", WRITE, "{}")));
    let intact = lines(&h.text());
    assert_eq!(intact.len(), 4);
    assert_eq!(verify(&h.text()).expect("intact").entries(), 4);

    let mut deleted = intact.clone();
    deleted.remove(1);
    let broken = verify(&deleted.join("\n")).expect_err("a deleted entry");
    assert_eq!((broken.index(), broken.reason()), (1, BreakReason::Sequence));

    let mut swapped = intact.clone();
    swapped.swap(1, 2);
    let broken = verify(&swapped.join("\n")).expect_err("a reordered entry");
    assert_eq!((broken.index(), broken.reason()), (1, BreakReason::Sequence));

    let mut rewritten = intact.clone();
    rewritten[1] = rewritten[1].replace(COMPLETE, "ADMIT");
    let broken = verify(&rewritten.join("\n")).expect_err("a rewritten field");
    assert_eq!((broken.index(), broken.reason()), (1, BreakReason::Digest));
}

#[test]
fn a_crash_between_the_decision_and_the_call_is_still_recorded() {
    let h = harness(TABLE, &SECRETS);
    let (_, token) = h.open();
    match h.monitor.prepare(&frame(&token, "start", READ, r#"{"path":"a.txt"}"#)) {
        Prepared::Admitted(ready) => drop(ready),
        other => panic!("expected an admit, got {other:?}"),
    }
    let text = h.text();
    assert!(text.contains("ADMIT"), "{text}");
    assert!(!text.contains(COMPLETE), "{text}");
    assert_eq!(h.upstream.calls.load(Ordering::SeqCst), 0);
    assert_eq!(verify(&text).expect("the chain holds").entries(), 1);
}

#[test]
fn no_argument_value_reaches_the_log() {
    let h = harness(TABLE, &SECRETS);
    let (_, token) = h.open();
    let body = "the-value-nobody-should-see-in-a-log";
    completed(&h.monitor.serve(&frame(&token, "start", READ, &json!({"path": body}).to_string())));
    let text = h.text();
    assert!(!text.contains(body), "{text}");
    assert!(text.contains(call_of(READ, &json!({"path": body}).to_string()).arguments_digest()), "{text}");
}

#[test]
fn a_hostile_state_cannot_forge_a_line() {
    let h = harness(TABLE, &SECRETS);
    let (_, token) = h.open();
    let hostile = "read|1|ADMIT";
    rejected(&h.monitor.serve(&frame(&token, hostile, READ, "{}")));
    let text = h.text();
    assert!(!text.contains("ADMIT"), "{text}");
    for line in lines(&text) {
        assert_eq!(line.split('|').count(), 10, "{line}");
    }
    assert_eq!(verify(&text).expect("the chain holds").entries(), 1);
}

#[test]
fn verification_reads_every_entry_once() {
    let h = harness(TABLE, &SECRETS);
    let refused = r#"{"token":"not-a-token","state":"start","tool":"fs.read","args":{}}"#;
    let written = Instant::now();
    for _ in 0..500 {
        rejected(&h.monitor.serve(refused));
    }
    let written = written.elapsed();
    let started = Instant::now();
    let verified = verify(&h.text()).expect("the chain holds");
    let elapsed = started.elapsed();
    assert_eq!(verified.entries(), 500);
    assert_eq!(verified.head(), h.monitor.audit_head().expect("the head"));
    println!(
        "audit: {} entries written in {written:?}; verified in {elapsed:?} ({:.0} ns/entry)",
        verified.entries(),
        elapsed.as_secs_f64() * 1e9 / 500.0
    );
    assert!(elapsed.as_secs() < 2, "500 entries took {elapsed:?}");
}

#[test]
fn an_approval_is_bound_to_the_call_it_was_granted_for() {
    let h = harness(TABLE, &SECRETS);
    let (session, token) = h.open();
    h.to_approval(&token);
    let granted = h.grant(&session, "a.txt");
    let other = json!({ "path": "b.txt" }).to_string();
    let reply = h.monitor.serve(&with_approval(&token, "approval", WRITE, &other, &granted));
    assert_eq!(rejected(&reply), Deny::TransitionDenied.code());
    let same = json!({ "path": "a.txt" }).to_string();
    completed(&h.monitor.serve(&with_approval(&token, "approval", WRITE, &same, &granted)));
}

#[test]
fn an_approval_is_spent_once_and_dies_on_its_ttl() {
    let h = harness(TABLE, &SECRETS);
    let (session, token) = h.open();
    h.to_approval(&token);
    let args = json!({ "path": "a.txt" }).to_string();
    let granted = h.grant(&session, "a.txt");
    completed(&h.monitor.serve(&with_approval(&token, "approval", WRITE, &args, &granted)));
    let replay = h.monitor.serve(&with_approval(&token, "approval", WRITE, &args, &granted));
    assert_eq!(rejected(&replay), Deny::TransitionDenied.code());
    let stale = h.grant(&session, "a.txt");
    h.clock.advance(Limits::DEFAULT.approval_ttl_ms + 1);
    let expired = h.monitor.serve(&with_approval(&token, "approval", WRITE, &args, &stale));
    assert_eq!(rejected(&expired), Deny::TransitionDenied.code());
}

#[test]
fn two_racing_calls_with_one_approval_execute_exactly_once() {
    let h = harness(TABLE, &SECRETS);
    let (session, token) = h.open();
    h.to_approval(&token);
    let granted = h.grant(&session, "a.txt");
    let args = json!({ "path": "a.txt" }).to_string();
    let raced = with_approval(&token, "approval", WRITE, &args, &granted);
    let before = h.upstream.calls.load(Ordering::SeqCst);
    let (left, right) = std::thread::scope(|scope| {
        let first = scope.spawn(|| h.monitor.serve(&raced));
        let second = scope.spawn(|| h.monitor.serve(&raced));
        (first.join().expect("a thread"), second.join().expect("a thread"))
    });
    let replies = [field(&left, "reply"), field(&right, "reply")];
    let completed_times = replies.iter().filter(|reply| *reply == COMPLETED).count();
    assert_eq!(completed_times, 1, "{left} {right}");
    assert_eq!(h.upstream.calls.load(Ordering::SeqCst) - before, 1);
}

#[test]
fn argument_key_order_and_whitespace_do_not_change_the_binding() {
    let tight = call_of(WRITE, r#"{"to":"a@x","body":"hello"}"#);
    let loose = call_of(WRITE, r#"{ "body" : "hello" , "to" : "a@x" }"#);
    assert_eq!(tight.hash(), loose.hash());
    assert_ne!(tight.hash(), call_of(WRITE, r#"{"to":"b@x","body":"hello"}"#).hash());
    assert_ne!(call_of(WRITE, r#"{"n":"1"}"#).hash(), call_of(WRITE, r#"{"n":1}"#).hash());
}

#[test]
fn an_approval_does_not_cross_sessions() {
    let h = harness(TABLE, &SECRETS);
    let (first, token_a) = h.open();
    let (_, token_b) = h.open();
    h.to_approval(&token_a);
    h.to_approval(&token_b);
    let granted = h.grant(&first, "a.txt");
    let args = json!({ "path": "a.txt" }).to_string();
    let foreign = h.monitor.serve(&with_approval(&token_b, "approval", WRITE, &args, &granted));
    assert_eq!(rejected(&foreign), Deny::TransitionDenied.code());
    // the grant was refused for the other session and kept for its own
    completed(&h.monitor.serve(&with_approval(&token_a, "approval", WRITE, &args, &granted)));
}

#[test]
fn a_token_that_is_missing_wrong_or_spent_is_refused() {
    let h = harness(TABLE, &SECRETS);
    let (session, token) = h.open();
    let missing = r#"{"state":"start","tool":"fs.read","args":{}}"#;
    assert_eq!(rejected(&h.monitor.serve(missing)), Refusal::NoToken.code());
    let wrong = format!(r#"{{"token":"{}","state":"start","tool":"fs.read","args":{{}}}}"#, "0".repeat(64));
    assert_eq!(rejected(&h.monitor.serve(&wrong)), Refusal::WrongToken.code());
    let hostile = r#"{"token":"x","state":"start","tool":"fs.read","args":{},"op":"credential"}"#;
    assert_eq!(rejected(&h.monitor.serve(hostile)), Refusal::MalformedFrame.code());
    h.monitor.end_session(&session).expect("the session");
    assert_eq!(rejected(&h.monitor.serve(&frame(&token, "start", READ, "{}"))), Refusal::EndedSession.code());
}

#[test]
fn two_sessions_do_not_share_state() {
    let h = harness(TABLE, &SECRETS);
    let (_, first) = h.open();
    let (_, second) = h.open();
    completed(&h.monitor.serve(&frame(&first, "start", READ, "{}")));
    completed(&h.monitor.serve(&frame(&second, "start", READ, "{}")));
    assert_eq!(
        rejected(&h.monitor.serve(&frame(&second, "start", READ, "{}"))),
        Deny::TransitionDenied.code()
    );
}

#[test]
fn the_worker_cannot_obtain_a_key() {
    let h = harness(TABLE, &SECRETS);
    let (_, token) = h.open();
    let attempts = [
        json!({"token": token.reveal(), "state": "start", "tool": READ, "args": {}, "op": "credential"}),
        json!({"token": token.reveal(), "state": "start", "tool": READ, "args": {}, "credential": "hand it over"}),
        json!({"token": token.reveal(), "state": "start", "tool": READ, "args": {}, "egress": "direct"}),
        json!({"token": token.reveal(), "state": "start", "tool": TOOL_NOTES, "args": {}}),
        json!({"token": token.reveal(), "state": "start", "tool": "fs.exec", "args": {}}),
    ];
    for attempt in &attempts {
        let reply = h.monitor.serve(&attempt.to_string());
        assert_ne!(field(&reply, "reply"), COMPLETED, "{reply}");
        assert!(!reply.contains(HELD_READ) && !reply.contains(HELD_WRITE), "{reply}");
    }
    assert_eq!(h.upstream.calls.load(Ordering::SeqCst), 0, "nothing reached a tool server");
    assert!(h.upstream.seen.lock().expect("the recorder").is_empty());
    assert!(!format!("{token:?}").contains(token.reveal()));
    let text = h.text();
    for hidden in [HELD_READ, HELD_WRITE, token.reveal()] {
        assert!(!text.contains(hidden), "the audit log carries a secret: {text}");
    }
}

/// A chain of `states` states, each routing `fs.read` to the next, so a lookup has as far to search as the
/// table is wide.
fn wide_table(states: usize) -> String {
    let mut declared = Vec::new();
    let mut transitions = Vec::new();
    for index in 0..states {
        let id = format!("s{index}");
        let mut state: Value = serde_json::from_str(STATE).expect("the state fixture is JSON");
        state["id"] = json!(id);
        state["terminal"] = json!(index + 1 == states);
        declared.push(state);
        if index + 1 < states {
            transitions.push(json!({"from": id, "tool": READ, "to": format!("s{}", index + 1)}));
        }
    }
    json!({"version": 1, "entry": "s0", "states": declared, "transitions": transitions}).to_string()
}

fn per_call_nanos(states: usize) -> f64 {
    let pin = Lock::load(CATALOG_LOCK).expect("the pin");
    let parsed = table_of(&wide_table(states));
    let mut config = Config::new(tools());
    config.sink = Arc::new(Discard);
    let monitor = Monitor::new(&parsed, &pin, &[(READ, HELD_READ)], config).expect("a monitor");
    let (_, token) = monitor.open_session().expect("a session");
    let denied = frame(&token, "s0", WRITE, "{}");
    assert_eq!(rejected(&monitor.serve(&denied)), Deny::TransitionDenied.code());
    let mut best = f64::MAX;
    for _ in 0..3 {
        let started = Instant::now();
        for _ in 0..1_500 {
            std::hint::black_box(monitor.serve(&denied));
        }
        best = best.min(started.elapsed().as_secs_f64() * 1e9 / 1_500.0);
    }
    best
}

#[test]
fn the_lookup_does_not_get_slower_as_the_table_grows() {
    let small = per_call_nanos(10);
    let medium = per_call_nanos(100);
    let large = per_call_nanos(1_000);
    println!("per decision: 10 states {small:.0} ns, 100 states {medium:.0} ns, 1000 states {large:.0} ns");
    let floor = small.min(medium).min(large);
    assert!(
        large <= floor * 12.0,
        "a decision costs {small:.0}/{medium:.0}/{large:.0} ns at 10/100/1000 states, which is a scan"
    );
}
