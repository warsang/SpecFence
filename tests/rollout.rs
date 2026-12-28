//! The rollout document at the monitor: what a relaxed guardrail does to a real call.
//!
//! These four cases live in their own binary because `tests/monitor.rs` is at its size limit and does not need
//! a second harness for four tests. The document is the only variable: every test here builds the same table,
//! the same pin and the same clock as that suite, and changes nothing but the modes.

pub mod support;

use serde_json::{json, Value};
use specfence::flags::{Guardrail, RolloutConfig};
use specfence::lock::Lock;
use specfence::monitor::{
    verify, Clock, Config, Credential, Deny, Limits, MemorySink, Monitor, SessionToken, ToolCall,
    Unavailable, Upstream,
};
use specfence::spec;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use support::{CATALOG_LOCK, TOOL_READ, TOOL_WRITE};

const TABLE: &str = include_str!("fixtures/monitor.json");
const SECRETS: [(&str, &str); 2] = [(TOOL_READ, "seed-for-read-1"), (TOOL_WRITE, "seed-for-write-1")];
const DENIED: &str = "DENIED";
const LOGGED: &str = "LOGGED";

/// A clock a test moves: an expired deadline is arithmetic, not a sleep.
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

struct Recorder {
    calls: AtomicUsize,
}

impl Upstream for Recorder {
    fn call(&self, _credential: &Credential, call: &ToolCall) -> Result<String, Unavailable> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(format!("ran {}", call.tool()))
    }
}

struct Harness {
    monitor: Monitor,
    sink: Arc<MemorySink>,
    clock: Arc<ManualClock>,
    calls: Arc<Recorder>,
}

/// A document relaxing the state deadline, and one switching it off. Nothing else is named.
fn document(mode: &str) -> String {
    json!({
        "version": 1,
        "guardrails": [{ "id": Guardrail::StateTimeout.code(), "mode": mode }],
    })
    .to_string()
}

fn harness(mode: Option<&str>) -> Harness {
    let pin = Lock::load(CATALOG_LOCK).expect("the pin this suite decides against");
    let table = spec::parse(TABLE).expect("the monitor fixture parses");
    let sink = Arc::new(MemorySink::new());
    let clock = Arc::new(ManualClock::default());
    let calls = Arc::new(Recorder {
        calls: AtomicUsize::new(0),
    });
    let mut config = Config::new(calls.clone());
    config.sink = sink.clone();
    config.clock = clock.clone();
    config.rollout = match mode {
        Some(mode) => RolloutConfig::parse(&document(mode)).expect("the rollout document parses"),
        None => RolloutConfig::default(),
    };
    let monitor = Monitor::new(&table, &pin, &SECRETS, config).expect("a monitor over the fixture table");
    Harness {
        monitor,
        sink,
        clock,
        calls,
    }
}

impl Harness {
    fn open(&self) -> SessionToken {
        self.monitor.open_session().expect("a fresh session").1
    }

    /// Move the clock past the deadline the monitor was built with.
    fn expire(&self) {
        self.clock.advance(Limits::default().state_ttl_ms + 1);
    }

    fn log(&self) -> String {
        self.sink.text()
    }

    fn calls(&self) -> usize {
        self.calls.calls.load(Ordering::SeqCst)
    }
}

fn frame(token: &SessionToken, state: &str, tool: &str, args: &str) -> String {
    format!(
        r#"{{"token":"{}","state":"{state}","tool":"{tool}","args":{args}}}"#,
        token.reveal()
    )
}

/// The one place an audit line's verdict word is spelled, so a test cannot drift from the log.
fn word(outcome: &str, deny: Deny) -> String {
    format!("{outcome}:{}", deny.code())
}

/// The word a completed call is answered with, taken from the engine rather than spelled here.
///
/// One call the monitor admits with nothing relaxed is the baseline, so a rename on the wire fails this suite
/// instead of passing against a copy of the old word.
fn completion_word() -> String {
    let h = harness(None);
    let token = h.open();
    let reply = h.monitor.serve(&frame(&token, "start", TOOL_READ, "{}"));
    field(&reply, "reply")
}

fn field(reply: &str, name: &str) -> String {
    let parsed: Value = serde_json::from_str(reply).expect("a reply is JSON");
    parsed[name].as_str().expect("a string field").to_string()
}

#[test]
fn the_state_deadline_denies_by_default() {
    let h = harness(None);
    let token = h.open();
    h.expire();
    let reply = h.monitor.serve(&frame(&token, "start", TOOL_READ, "{}"));
    assert_eq!(field(&reply, "code"), Deny::StateTimeout.code());
    assert_eq!(h.calls(), 0, "an enforced deadline stops the call");
    assert!(h.log().contains(&word(DENIED, Deny::StateTimeout)));
}

#[test]
fn a_logged_timeout_admits_and_says_so() {
    let h = harness(Some("log-only"));
    let token = h.open();
    h.expire();
    let reply = h.monitor.serve(&frame(&token, "start", TOOL_READ, "{}"));
    assert_eq!(field(&reply, "reply"), completion_word(), "{reply}");
    assert_eq!(h.calls(), 1);
    let log = h.log();
    assert!(log.contains(&word(LOGGED, Deny::StateTimeout)), "{log}");
    assert!(
        !log.contains(&word(DENIED, Deny::StateTimeout)),
        "a relaxed guardrail must not also read as enforced: {log}"
    );
    assert_eq!(verify(&log).expect("the chain verifies").entries(), log.lines().count());
}

#[test]
fn an_off_timeout_admits_without_a_logged_entry() {
    let h = harness(Some("off"));
    let token = h.open();
    h.expire();
    let reply = h.monitor.serve(&frame(&token, "start", TOOL_READ, "{}"));
    assert_eq!(field(&reply, "reply"), completion_word(), "{reply}");
    let log = h.log();
    assert!(!log.contains(LOGGED), "off writes no relaxed line: {log}");
    assert!(!log.contains(&word(DENIED, Deny::StateTimeout)));
    assert_eq!(verify(&log).expect("the chain verifies").entries(), log.lines().count());
}

/// Relaxing the clock relaxes the clock: the pair the table does not hold still denies.
///
/// The relaxed deadline is recorded when it fires, which is before the pair lookup runs, so this call carries
/// both lines. That order is the monitor's: the session's state is answered before the table is read, so a
/// worker cannot learn which pairs exist by letting its state expire.
#[test]
fn a_relaxed_timeout_still_refuses_an_unknown_pair() {
    let h = harness(Some("log-only"));
    let token = h.open();
    h.expire();
    let reply = h.monitor.serve(&frame(&token, "start", TOOL_WRITE, "{}"));
    assert_eq!(field(&reply, "code"), Deny::TransitionDenied.code());
    assert_eq!(h.calls(), 0, "the confinement still holds");
    let written: Vec<String> = h.log().lines().map(str::to_string).collect();
    assert_eq!(written.len(), 2, "{written:?}");
    assert!(written[0].ends_with(&word(LOGGED, Deny::StateTimeout)), "{written:?}");
    assert!(
        written[1].ends_with(&word(DENIED, Deny::TransitionDenied)),
        "{written:?}"
    );
}
