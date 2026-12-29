//! The one pack the catalog tests and the pin tests both label against.
//!
//! It lives here rather than in each test file because the same tool names written twice have room to
//! drift apart, and a fixture that disagrees with itself tests nothing.
//!
//! Every binary that declares it says `pub mod support;`. An integration test is its own crate, so a
//! member only one of them reads is unreachable from the others, and the `dead_code` lint counts that as
//! dead. The declaration states what the module is — a fixture library every suite shares — rather than
//! silencing the lint with an `allow`.

use specfence::catalog::{ArtifactDigest, Pack, PackEntry, Packs, ToolDescriptor, ToolLabels};

pub const ARTIFACT_FS: &[u8] = b"filesystem-server 1.0.0, tools: fs.read, fs.write, fs.exec";
pub const ARTIFACT_NOTES: &[u8] = b"notes-server 1.0.1, tools: notes.lookup";
pub const TOOL_READ: &str = "fs.read";
pub const TOOL_WRITE: &str = "fs.write";
pub const TOOL_NOTES: &str = "notes.lookup";
pub const PACK_ID: &str = "filesystem";
pub const PACK_VERSION: &str = "1.0.0";

/// Where the pin the suite decides against lives, addressed from the package root, which is the working
/// directory cargo gives an integration test binary.
///
/// It is named here for the same reason the tool names are: three test binaries reading one fixture by
/// spelling its path three times is three places for the fixture to move out of step with.
pub const CATALOG_LOCK: &str = "tests/fixtures/catalog.lock";

pub fn digest_of(bytes: &[u8]) -> ArtifactDigest {
    ArtifactDigest::of_bytes(bytes)
}

pub fn entry(
    artifact: &[u8],
    tool: &str,
    reads_untrusted: bool,
    carries_data_out: bool,
) -> PackEntry {
    PackEntry {
        artifact_digest: digest_of(artifact),
        tool: tool.to_string(),
        labels: ToolLabels {
            reads_untrusted,
            carries_data_out,
        },
    }
}

pub fn pack(id: &str, version: &str, entries: Vec<PackEntry>) -> Pack {
    Pack {
        id: id.to_string(),
        version: version.to_string(),
        entries,
    }
}

pub fn descriptor(artifact: &[u8], tool: &str) -> ToolDescriptor {
    ToolDescriptor::of_artifact(artifact, tool)
}

pub fn filesystem_pack() -> Pack {
    pack(
        PACK_ID,
        PACK_VERSION,
        vec![
            entry(ARTIFACT_FS, TOOL_READ, false, false),
            entry(ARTIFACT_FS, TOOL_WRITE, false, true),
        ],
    )
}

pub fn packs_of(packs: &[Pack]) -> Packs {
    Packs::try_from_packs(packs).expect("a pack set with distinct keys is well formed")
}

pub fn packs() -> Packs {
    packs_of(&[filesystem_pack()])
}

// The monitor harness the document-driven suites share.
//
// `tests/rollout.rs` drives relaxed guardrails and `tests/escalation.rs` drives the ledger, and they build the
// same monitor from the same pin and the same clock. Copying this much harness into a second binary is how the
// two copies drift apart, which is the reason `tests/support` exists at all.

use serde_json::{json, Value};
use specfence::flags::RolloutConfig;
use specfence::lock::Lock;
use specfence::monitor::{
    Clock, Config, Credential, Deny, Limits, MemorySink, Monitor, SessionToken, ToolCall, Unavailable,
    Upstream,
};
use specfence::spec;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;

pub const TABLE: &str = include_str!("../fixtures/monitor.json");
pub const SECRETS: [(&str, &str); 2] = [(TOOL_READ, "seed-for-read-1"), (TOOL_WRITE, "seed-for-write-1")];
pub const DENIED: &str = "DENIED";
pub const LOGGED: &str = "LOGGED";

/// A clock a test moves: an expired deadline is arithmetic, not a sleep.
#[derive(Default)]
pub struct ManualClock(AtomicU64);

impl Clock for ManualClock {
    fn now_ms(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
}

impl ManualClock {
    pub fn advance(&self, millis: u64) {
        self.0.fetch_add(millis, Ordering::SeqCst);
    }
}

pub struct Recorder {
    calls: AtomicUsize,
}

impl Upstream for Recorder {
    fn call(&self, _credential: &Credential, call: &ToolCall) -> Result<String, Unavailable> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(format!("ran {}", call.tool()))
    }
}

pub struct Harness {
    pub monitor: Monitor,
    pub sink: Arc<MemorySink>,
    pub clock: Arc<ManualClock>,
    pub calls: Arc<Recorder>,
}

/// A document naming exactly the modes a test gives it, and nothing else.
pub fn document(modes: &[(&str, &str)]) -> String {
    let guardrails: Vec<Value> = modes
        .iter()
        .map(|(id, mode)| json!({ "id": id, "mode": mode }))
        .collect();
    json!({ "version": 1, "guardrails": guardrails }).to_string()
}

pub fn harness(table: &str, modes: &[(&str, &str)]) -> Harness {
    let pin = Lock::load(CATALOG_LOCK).expect("the pin this suite decides against");
    let table = spec::parse(table).expect("the monitor fixture parses");
    let sink = Arc::new(MemorySink::new());
    let clock = Arc::new(ManualClock::default());
    let calls = Arc::new(Recorder {
        calls: AtomicUsize::new(0),
    });
    let mut config = Config::new(calls.clone());
    config.sink = sink.clone();
    config.clock = clock.clone();
    config.rollout = if modes.is_empty() {
        RolloutConfig::default()
    } else {
        RolloutConfig::parse(&document(modes)).expect("the rollout document parses")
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
    pub fn open(&self) -> SessionToken {
        self.monitor.open_session().expect("a fresh session").1
    }

    pub fn open_with_id(&self) -> (specfence::monitor::SessionId, SessionToken) {
        self.monitor.open_session().expect("a session and its id")
    }

    /// Move the clock past the deadline the monitor was built with.
    pub fn expire(&self) {
        self.clock.advance(Limits::default().state_ttl_ms + 1);
    }

    pub fn log(&self) -> String {
        self.sink.text()
    }

    pub fn calls(&self) -> usize {
        self.calls.calls.load(Ordering::SeqCst)
    }
}

pub fn frame(token: &SessionToken, state: &str, tool: &str, args: &str) -> String {
    format!(
        r#"{{"token":"{}","state":"{state}","tool":"{tool}","args":{args}}}"#,
        token.reveal()
    )
}

/// The one place an audit line's verdict word is spelled, so a test cannot drift from the log.
pub fn word(outcome: &str, deny: Deny) -> String {
    format!("{outcome}:{}", deny.code())
}

/// The word a completed call is answered with, taken from the engine rather than spelled here.
///
/// One call the monitor admits with nothing relaxed is the baseline, so a rename on the wire fails this suite
/// instead of passing against a copy of the old word.
pub fn completion_word() -> String {
    let h = harness(TABLE, &[]);
    let token = h.open();
    let reply = h.monitor.serve(&frame(&token, "start", TOOL_READ, "{}"));
    field(&reply, "reply")
}

/// A call the monitor admitted and saw through: the completion word, and not a denial.
pub fn completed(reply: &str) {
    assert_eq!(field(reply, "reply"), completion_word(), "{reply}");
}

pub fn field(reply: &str, name: &str) -> String {
    let parsed: Value = serde_json::from_str(reply).expect("a reply is JSON");
    parsed[name].as_str().expect("a string field").to_string()
}
