//! The audit trail: one hash-chained line per decision, written before the effect it describes.
//!
//! Three properties are the whole point of this module.
//!
//! **Before, not after.** A decision is appended to the log before the call is executed, so a process that
//! dies mid-call still leaves the record that the call was admitted. The admit line and the complete line
//! are separate, so an admit with nothing after it is a call that may have escaped.
//!
//! **A chain, not rows.** Each line carries the hash of the line before it and the recomputed hash of its
//! own payload. Deleting a line breaks the link at the first line after it, swapping two breaks it at the
//! first one moved, and rewriting a field breaks the digest. Verification names the first bad index rather
//! than saying "somewhere", because an operator's next question is always where.
//!
//! **Not a copy of the data.** The arguments are recorded as their digest and never in clear, so the log
//! cannot become a second, un-guarded copy of the untrusted bytes it exists to trace. A state or tool name
//! is written only if every byte of it is in this module's own field alphabet, which is what stops a
//! worker-supplied name from forging a line.

use crate::monitor::deny::{Deny, Refusal};
use crate::monitor::Unavailable;
use sha2::{Digest, Sha256};
use std::sync::Mutex;

/// Domain tag for a line's digest.
pub(crate) const AUDIT_TAG: &[u8] = b"specfence.monitor.audit.v1\0";

/// The head of a log with no entries. [`verify`] returns it for empty text, which is why a caller that
/// needs to rule out a wholesale truncation compares the head it kept against the head it read.
pub const GENESIS: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// What a line carries where a field has no value, or where the value it was given is not one this module
/// writes.
pub(crate) const ABSENT: &str = "-";

/// The separator between fields.
const SEPARATOR: char = '|';

/// How many fields one line carries: sequence, previous hash, hash, table, catalog, session, state, tool,
/// call, outcome.
const FIELDS: usize = 10;

/// The longest field this module will write. Anything longer is replaced rather than truncated, because a
/// truncated identifier reads as a different identifier.
const MAX_FIELD: usize = 128;

/// The longest reason a [`ChainBreak`] carries, so a refusal to name an index is not itself an allocation
/// proportional to a tampered log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BreakReason {
    /// The line's sequence number is not its position in the log.
    Sequence,
    /// The line's previous hash is not the hash of the line before it.
    Previous,
    /// The line's own hash is not the digest of its payload.
    Digest,
    /// The line does not have the shape this module writes.
    Malformed,
}

/// Where a chain first stops verifying.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChainBreak {
    index: usize,
    reason: BreakReason,
}

impl ChainBreak {
    /// The zero-based line number of the first entry that did not verify.
    pub fn index(&self) -> usize {
        self.index
    }

    pub fn reason(&self) -> BreakReason {
        self.reason
    }
}

impl std::fmt::Display for ChainBreak {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "entry {} is {:?}", self.index, self.reason)
    }
}

impl std::error::Error for ChainBreak {}

/// What a decision was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// Written before the call is executed. A call with an admit and no complete behind it may have
    /// escaped.
    Admit,
    /// Written after the executor returned with a result.
    Complete,
    /// Written after the executor failed. The effect may or may not have happened.
    Failed,
    Denied(Deny),
    Refused(Refusal),
    /// A guardrail that fired and was relaxed by the deployment's rollout config: the call ran, and this
    /// line says which guardrail would have stopped it. It is never written as an admit, so a relaxed
    /// decision cannot be read as one the engine allowed.
    Logged(Deny),
}

impl Outcome {
    fn field(self) -> String {
        match self {
            Outcome::Admit => "ADMIT".to_string(),
            Outcome::Complete => "COMPLETE".to_string(),
            Outcome::Failed => "FAILED".to_string(),
            Outcome::Denied(deny) => format!("DENIED:{}", deny.code()),
            Outcome::Refused(refusal) => format!("REFUSED:{}", refusal.code()),
            Outcome::Logged(deny) => format!("LOGGED:{}", deny.code()),
        }
    }
}

/// Where lines go.
///
/// An implementation must not return `Ok(())` until the line is durable, for the same reason the log is
/// written before the call: a decision recorded in a buffer that a crash discards is a decision that never
/// happened. [`MemorySink`] is the exception and says so.
pub trait Sink: Send + Sync {
    fn append(&self, line: &str) -> Result<(), Unavailable>;
}

/// A sink that keeps lines in memory. For tests, and for a deployment that has its durable copy elsewhere.
///
/// A monitor wired to this sink records decisions it does not survive, which is exactly the guarantee the
/// log exists to give. It is named for what it is rather than for what a caller hopes it does.
#[derive(Debug, Default)]
pub struct MemorySink {
    text: Mutex<String>,
}

impl MemorySink {
    pub fn new() -> MemorySink {
        MemorySink::default()
    }

    /// Everything written so far, as the text a verifier reads back.
    pub fn text(&self) -> String {
        match self.text.lock() {
            Ok(text) => text.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    pub fn entries(&self) -> usize {
        self.text().lines().count()
    }
}

impl Sink for MemorySink {
    fn append(&self, line: &str) -> Result<(), Unavailable> {
        let mut text = self.text.lock().map_err(|_| Unavailable)?;
        text.push_str(line);
        text.push('\n');
        Ok(())
    }
}

/// An append-only chain over one sink.
///
/// The chain head and the sequence number are advanced only after the sink accepted the line, so a failed
/// write leaves the log exactly as it was rather than leaving a gap the next line would hide.
pub(crate) struct AuditLog {
    sink: std::sync::Arc<dyn Sink>,
    table: String,
    catalog: String,
    seq: u64,
    head: String,
}

impl AuditLog {
    pub(crate) fn new(sink: std::sync::Arc<dyn Sink>, table: &str, catalog: &str) -> AuditLog {
        AuditLog {
            sink,
            table: field(table).to_string(),
            catalog: field(catalog).to_string(),
            seq: 0,
            head: GENESIS.to_string(),
        }
    }

    /// Append one decision. `state`, `tool` and `call` are the *presented* values; a value this module
    /// cannot write safely becomes `-`.
    pub(crate) fn append(
        &mut self,
        session: &str,
        state: &str,
        tool: &str,
        call: &str,
        outcome: Outcome,
    ) -> Result<(), Deny> {
        let session = field(session);
        let state = field(state);
        let tool = field(tool);
        let call = field(call);
        let outcome = outcome.field();
        let seq = self.seq.to_string();
        let named = payload(&[
            &self.table,
            &self.catalog,
            session,
            state,
            tool,
            call,
            &outcome,
        ]);
        let hash = link(&self.head, &payload(&[seq.as_str(), &named]));
        let line = format!(
            "{seq}{SEPARATOR}{}{SEPARATOR}{hash}{SEPARATOR}{named}",
            self.head
        );
        self.sink.append(&line).map_err(|_| Deny::InternalDeny)?;
        self.seq += 1;
        self.head = hash;
        Ok(())
    }

    /// The hash of the last line written. Pinned elsewhere, it is what makes a wholesale truncation
    /// visible; on its own, an emptied log verifies.
    pub(crate) fn head(&self) -> &str {
        &self.head
    }
}

/// What a verified chain holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verified {
    entries: usize,
    head: String,
}

impl Verified {
    pub fn entries(&self) -> usize {
        self.entries
    }

    /// The hash of the last entry. Compare it against the head the writer kept.
    pub fn head(&self) -> &str {
        &self.head
    }
}

/// Verify a log, online, in one pass, with nothing but the chain head in memory.
///
/// The cost is linear in the number of lines: each line is split, its own hash recomputed from the bytes
/// that name it, and the running head advanced. The only buffer held across iterations is a single hash.
pub fn verify(text: &str) -> Result<Verified, ChainBreak> {
    let mut head = GENESIS.to_string();
    let mut entries = 0;
    for (index, line) in text.lines().enumerate() {
        let fields: Vec<&str> = line.split(SEPARATOR).collect();
        if fields.len() != FIELDS {
            return Err(ChainBreak {
                index,
                reason: BreakReason::Malformed,
            });
        }
        if fields[0].parse::<u64>().ok() != Some(index as u64) {
            return Err(ChainBreak {
                index,
                reason: BreakReason::Sequence,
            });
        }
        if fields[1] != head {
            return Err(ChainBreak {
                index,
                reason: BreakReason::Previous,
            });
        }
        let payload = payload_from(&fields);
        if link(&head, &payload) != fields[2] {
            return Err(ChainBreak {
                index,
                reason: BreakReason::Digest,
            });
        }
        head = fields[2].to_string();
        entries += 1;
    }
    Ok(Verified { entries, head })
}

/// The digest of one line: the running head and the payload, under the audit tag.
fn link(previous: &str, payload: &str) -> String {
    let mut digest = Sha256::new();
    digest.update(AUDIT_TAG);
    digest.update(previous.as_bytes());
    digest.update(payload.as_bytes());
    crate::hex(&digest.finalize())
}

/// The part of a line its hash is taken over: the sequence number and everything but the previous hash and
/// the hash itself, so a line's own digest covers the fields that name the decision.
fn payload(fields: &[&str]) -> String {
    let mut payload = String::with_capacity(fields.iter().map(|field| field.len() + 1).sum());
    for (position, field) in fields.iter().enumerate() {
        if position > 0 {
            payload.push(SEPARATOR);
        }
        payload.push_str(field);
    }
    payload
}

/// The payload of a line read back: field zero, then every field after the hash.
fn payload_from(fields: &[&str]) -> String {
    let mut payload = String::with_capacity(fields.iter().map(|field| field.len() + 1).sum());
    payload.push_str(fields[0]);
    for field in &fields[3..] {
        payload.push(SEPARATOR);
        payload.push_str(field);
    }
    payload
}

/// A field as it may appear in a line, or `-`.
///
/// The alphabet is this module's own: it is what a separator cannot be and what a line reader can split on
/// without an escape. A value outside it is not escaped, because an escaped value is a value someone later
/// unescapes; it is dropped, and the call hash beside it still names what arrived.
fn field(value: &str) -> &str {
    let writable = !value.is_empty()
        && value.len() <= MAX_FIELD
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-' | b':'));
    if writable {
        value
    } else {
        ABSENT
    }
}

impl std::fmt::Display for Outcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.field())
    }
}
