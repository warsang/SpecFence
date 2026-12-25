//! The tool names the table fixtures call, written once.
//!
//! The schema tests and the verifier tests build tables that name the same three tools. Written in
//! each file instead, one copy could drift from the other and the fixture would stop describing the
//! chart `spec/model/SpecFence.tla` describes.

/// Reads the mailbox. Untrusted input, so `Taint::Source`.
pub const READ_EMAIL: &str = "read_email";

/// Asks a person. The approval step, and the only mediator the model has.
pub const REQUEST_APPROVAL: &str = "request_approval";

/// Sends the mail. The sink every chart is judged on.
pub const SEND_EMAIL: &str = "send_email";
