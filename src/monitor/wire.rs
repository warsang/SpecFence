//! The transport's vocabulary: what a worker sends, what the monitor has decided, and what goes back.
//!
//! Every string here is built by the JSON encoder rather than by concatenation, so no field of a reply can
//! be forged by a value that arrived in a call, and every frame is strict: a field this module does not name
//! is a refusal, not something to ignore.
//!
//! [`Prepared`] and [`Ready`] are the two halves of the guarantee that a decision is recorded before the
//! effect: a [`Ready`] exists only for a call whose admit line is already in the log, it cannot be cloned,
//! and [`Monitor::run`](crate::monitor::Monitor::run) takes it by value.

use serde::Deserialize;
use serde_json::{json, Value};

use crate::monitor::call;
use crate::monitor::deny::{Deny, Refusal};
use crate::monitor::ToolCall;

/// The largest frame [`Monitor::serve`] will parse: the argument cap plus room for the envelope around it.
pub const MAX_FRAME_BYTES: usize = call::MAX_ARGUMENT_BYTES + 4096;

/// The word a completion is answered with, in both fields of its frame. It is written once here so the
/// `reply` and `code` fields of [`Reply::frame`] cannot disagree about what a completion is called.
const COMPLETED: &str = "COMPLETED";

/// The transport's unit: one request from a worker.
///
/// The token is the session's, the state and tool are the worker's claim about what it is asking for, and
/// the approval is only needed in a state labelled [`Taint::Approval`]. The frame is strict: an unknown
/// field is a refusal, so a worker cannot smuggle an instruction that this struct does not name.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Frame {
    #[serde(default)]
    pub(crate) token: Option<String>,
    pub(crate) state: String,
    pub(crate) tool: String,
    pub(crate) args: Value,
    #[serde(default)]
    pub(crate) approval: Option<String>,
}

/// What a prepared frame came to.
///
/// [`Prepared::Admitted`] means the decision was taken *and recorded*: the admit line is already in the
/// audit log when this value exists, which is what makes a crash between the decision and the call
/// survivable evidence rather than a silence.
#[derive(Debug)]
pub enum Prepared {
    Admitted(Ready),
    Denied(Deny),
    Refused(Refusal),
}

/// An admitted call that has not run yet.
///
/// There is no public constructor and no `Clone`, and [`Monitor::run`] takes it by value, so one admit is
/// one execution: the type is the single-use guarantee for the effect, the way the approval store's removal
/// is the single-use guarantee for the approval.
#[derive(Debug)]
pub struct Ready {
    pub(crate) session: String,
    pub(crate) call: ToolCall,
}

impl Ready {
    pub fn call(&self) -> &ToolCall {
        &self.call
    }
}

/// What the worker is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    /// The executor returned. It is the only reply that carries anything from upstream.
    Completed(String),
    Denied(Deny),
    Refused(Refusal),
}

impl Reply {
    /// The stable code in this reply, whether it came from a decision, a refusal or a completion.
    pub fn code(&self) -> &'static str {
        match self {
            Reply::Completed(_) => COMPLETED,
            Reply::Denied(deny) => deny.code(),
            Reply::Refused(refusal) => refusal.code(),
        }
    }

    /// The `reply` field: which of the three answers this frame carries.
    ///
    /// A completion's word is the same as its [`Reply::code`], because a completion carries no other one, so
    /// the two read from [`COMPLETED`] rather than spelling it again.
    fn verb(&self) -> &'static str {
        match self {
            Reply::Completed(_) => COMPLETED,
            Reply::Denied(_) => "DENIED",
            Reply::Refused(_) => "REFUSED",
        }
    }

    /// The frame the transport hands back. Built by the JSON encoder rather than by hand, so no field of
    /// this reply can be forged by a value that arrived in a call.
    pub fn frame(&self) -> String {
        match self {
            Reply::Completed(output) => json!({ "reply": self.verb(), "output": output }).to_string(),
            Reply::Denied(deny) => json!({ "reply": self.verb(), "code": deny.code() }).to_string(),
            Reply::Refused(refusal) => {
                json!({ "reply": self.verb(), "code": refusal.code() }).to_string()
            }
        }
    }
}

pub(crate) fn decode_frame(frame: &str) -> Result<Frame, Refusal> {
    if frame.len() > MAX_FRAME_BYTES {
        return Err(Refusal::MalformedFrame);
    }
    serde_json::from_str(frame).map_err(|_| Refusal::MalformedFrame)
}
