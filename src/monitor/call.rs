//! A tool call, decoded once, with the two names the rest of the monitor reads off it.
//!
//! The monitor never handles a call as text after this point. The argument bytes are canonicalised once,
//! and the two digests taken here are the only things the approval store and the audit log ever see: the
//! arguments digest names the arguments without storing them, and the call hash binds the tool to that
//! digest so an approval granted for one call cannot be spent on another.

use crate::canonical::{push_len, push_str, LengthOverflow};
use crate::monitor::deny::Deny;
use serde_json::Value;
use sha2::{Digest, Sha256};

/// The largest argument document the monitor will canonicalise.
///
/// The cap exists before the work, not after it: a worker that sends a hundred megabytes has to be
/// refused for a hundred megabytes of memory before the monitor has spent it. It is a monitor bound rather
/// than a policy cap, so it is a constant here; issue #13 owns the caps a session is compiled against.
pub const MAX_ARGUMENT_BYTES: usize = 64 * 1024;

/// Domain tag for the arguments digest.
pub(crate) const ARGUMENTS_TAG: &[u8] = b"specfence.monitor.arguments.v1\0";

/// Domain tag for the call hash approval binds to.
///
/// The arguments digest is taken under a different tag, so a 64-hex value from one cannot be presented as
/// the other even though both are SHA-256 output.
pub(crate) const CALL_TAG: &[u8] = b"specfence.monitor.call.v1\0";

/// One call, decoded. Its fields are private and the only constructor validates, so a call the monitor
/// holds has arguments that canonicalised and a digest that names them.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolCall {
    state: String,
    tool: String,
    args: Value,
    arguments: String,
    hash: String,
}

impl ToolCall {
    /// Decode a call: the arguments must be an object, must canonicalise, and must fit the cap.
    ///
    /// `state` and `tool` are kept verbatim because the monitor needs them for the lookup. They are not
    /// trusted: the lookup decides what they mean, and the audit log re-checks their bytes before writing
    /// them into a line.
    pub fn decode(state: &str, tool: &str, args: Value) -> Result<ToolCall, Deny> {
        if !args.is_object() {
            return Err(Deny::ArgumentInvalid);
        }
        let bytes = canonical_arguments(&args)?;
        let arguments = digest(ARGUMENTS_TAG, &bytes);
        let hash = call_hash(tool, &arguments)?;
        Ok(ToolCall {
            state: state.to_string(),
            tool: tool.to_string(),
            args,
            arguments,
            hash,
        })
    }

    /// The state the worker says it is in. The monitor compares it against the session's own state and
    /// denies on any difference, so this is a claim to check rather than a value to trust.
    pub fn state(&self) -> &str {
        &self.state
    }

    pub fn tool(&self) -> &str {
        &self.tool
    }

    pub fn args(&self) -> &Value {
        &self.args
    }

    /// The name of the arguments alone: what the audit log records instead of the arguments.
    pub fn arguments_digest(&self) -> &str {
        &self.arguments
    }

    /// The name of the call approval binds to: tool plus arguments, and deliberately not the state. The
    /// approval is about the effect a call asks for; a state is where the session stands when it is asked
    /// for, and the transition table already decides whether the tool runs there at all.
    pub fn hash(&self) -> &str {
        &self.hash
    }
}

fn call_hash(tool: &str, arguments: &str) -> Result<String, Deny> {
    let mut out = Vec::with_capacity(CALL_TAG.len() + tool.len() + arguments.len() + 8);
    out.extend_from_slice(CALL_TAG);
    push_str(&mut out, tool).map_err(unencodable)?;
    push_str(&mut out, arguments).map_err(unencodable)?;
    Ok(digest_taken(&out))
}

fn digest(tag: &[u8], bytes: &[u8]) -> String {
    let mut out = Vec::with_capacity(tag.len() + bytes.len());
    out.extend_from_slice(tag);
    out.extend_from_slice(bytes);
    digest_taken(&out)
}

fn digest_taken(bytes: &[u8]) -> String {
    crate::hex(&Sha256::digest(bytes))
}

fn unencodable(overflow: LengthOverflow) -> Deny {
    let _ = overflow;
    Deny::ArgumentInvalid
}

/// The canonical encoding of a JSON value.
///
/// Every scalar carries a tag, every string and every collection carries its length, and object keys are
/// sorted here rather than trusted to arrive sorted. That is what makes the digest independent of key
/// order and whitespace: `{"to": "b", "body": "hello"}` and `{"body":"hello","to":"b"}` are one encoding,
/// and `"1"` and `1` are two.
fn canonical_arguments(value: &Value) -> Result<Vec<u8>, Deny> {
    let mut out = Vec::new();
    encode(value, &mut out)?;
    if out.len() > MAX_ARGUMENT_BYTES {
        return Err(Deny::ArgumentInvalid);
    }
    Ok(out)
}

fn encode(value: &Value, out: &mut Vec<u8>) -> Result<(), Deny> {
    match value {
        Value::Null => out.push(0),
        Value::Bool(true) => out.push(1),
        Value::Bool(false) => out.push(2),
        Value::Number(number) => encode_number(number, out)?,
        Value::String(text) => {
            out.push(6);
            push_str(out, text).map_err(unencodable)?;
        }
        Value::Array(items) => {
            out.push(7);
            push_len(out, items.len()).map_err(unencodable)?;
            for item in items {
                encode(item, out)?;
            }
        }
        Value::Object(map) => {
            out.push(8);
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort_unstable();
            push_len(out, keys.len()).map_err(unencodable)?;
            for key in keys {
                push_str(out, key).map_err(unencodable)?;
                encode(&map[key], out)?;
            }
        }
    }
    Ok(())
}

/// A number as its integer or its float bits, never as formatted text.
///
/// `to_string` would put the digest at the mercy of a float formatter; `to_bits` is the value itself, so
/// `1` and `1.0` are different encodings of different numbers rather than a formatting choice.
fn encode_number(number: &serde_json::Number, out: &mut Vec<u8>) -> Result<(), Deny> {
    if let Some(signed) = number.as_i64() {
        out.push(3);
        out.extend_from_slice(&signed.to_le_bytes());
        return Ok(());
    }
    if let Some(unsigned) = number.as_u64() {
        out.push(4);
        out.extend_from_slice(&unsigned.to_le_bytes());
        return Ok(());
    }
    let float = number.as_f64().ok_or(Deny::ArgumentInvalid)?;
    out.push(5);
    out.extend_from_slice(&float.to_bits().to_le_bytes());
    Ok(())
}
