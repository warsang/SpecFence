//! The rollout config: three modes a guardrail may be in, and the ceiling that says which guardrails may
//! be in anything other than `Enforce`.
//!
//! A guardrail is a reason the engine stops: a chart it refuses at session start, or a call it denies. This
//! module names each one once, caps the most relaxed mode its class allows, and resolves what a firing
//! guardrail means for one decision. The engine's own code string is the guardrail's identity — nothing here
//! respells `EXFILTRATION` — so a document, an audit line and a worker's denial cannot drift apart.
//!
//! Two properties are not configurable and are the reason the file is small:
//!
//! - **A locked guardrail has no mode, only a refusal.** Ten of the thirteen are capped at [`Mode::Enforce`],
//!   `EXFILTRATION` among them: a chart that fails verification is never run, so there is no mode in which
//!   relaxing it would mean anything except running an unverified table. The visit budget is capped at
//!   [`Mode::LogOnly`] because it is the runtime half of the bound the verifier's `UNBOUNDED_LOOP` check
//!   assumes, so switching it off would leave a cycle with no bound at all. The repeated-bypass escalation is
//!   capped the same way, because it fires only after the engine has already refused the same session three
//!   times and switching it off would make the silence a decision nobody recorded. The state deadline is the
//!   one guardrail that may be switched off.
//! - **Absence is `Enforce`.** A guardrail a document does not mention is enforced, so a guardrail added in a
//!   later release is enforced against an old file rather than absent from it. This is the opposite of the
//!   usual feature-flag default and it is the only default a security boundary can hold.
//!
//! What a relaxed guardrail is not: permission. `LogOnly` admits the call and writes the code it would have
//! stopped with into the audit chain before the effect, and `Off` admits it with an ordinary admit line, so a
//! deployment can measure what a guardrail costs without the session being told the guardrail is gone.
//!
//! Nothing a plan, a table or a catalog writes can reach this type: it has no `Deserialize` impl, no public
//! field and no constructor that takes a document. A deployment reads its `rollout.json` itself, hands the
//! bytes to [`RolloutConfig::parse`], and the process that builds the monitor owns the result.
//!
//! ```compile_fail
//! let parsed = serde_json::from_str::<specfence::flags::RolloutConfig>("{}");
//! let _ = parsed.is_ok();
//! ```
//!
//! ```compile_fail
//! let modes = specfence::flags::RolloutConfig::default().modes;
//! ```

use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::fmt;

use crate::monitor::Deny;
use crate::verifier;

/// The largest deployment document this will read. It is a list of guardrail modes, not a policy language.
pub const MAX_ROLLOUT_BYTES: usize = 64 * 1024;

/// The only document shape this reads, so a file written for a later shape is refused rather than misread.
pub const SUPPORTED_VERSION: i64 = 1;

pub const FLAG_TOO_LARGE: &str = "FLAG_TOO_LARGE";
pub const FLAG_MALFORMED: &str = "FLAG_MALFORMED";
pub const FLAG_UNSUPPORTED_VERSION: &str = "FLAG_UNSUPPORTED_VERSION";
pub const FLAG_UNKNOWN_FIELD: &str = "FLAG_UNKNOWN_FIELD";
pub const FLAG_UNKNOWN_GUARDRAIL: &str = "FLAG_UNKNOWN_GUARDRAIL";
pub const FLAG_UNKNOWN_MODE: &str = "FLAG_UNKNOWN_MODE";
pub const FLAG_DUPLICATE_GUARDRAIL: &str = "FLAG_DUPLICATE_GUARDRAIL";
pub const FLAG_MODE_REFUSED: &str = "FLAG_MODE_REFUSED";

const VERSION: &str = "version";
const GUARDRAILS: &str = "guardrails";
const ID: &str = "id";
const MODE: &str = "mode";

/// What a firing guardrail does to the decision in front of it.
///
/// The order of the variants is not their strength. [`Mode::Enforce`] is the strictest and [`Mode::Off`] the
/// weakest, which [`Mode::strictest`] decides by rank rather than by a derived ordering, because a derived
/// `Ord` on this enum would sort the weakest mode last and invite a fold that takes the wrong end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// The call does not run. This is the engine's own answer and the default for everything.
    Enforce,
    /// The call runs and the entry written before the effect names the guardrail that would have stopped it.
    LogOnly,
    /// The call runs and the decision is an ordinary admit. The guardrail is not consulted for the audit
    /// trail; it still exists, it is simply not wanted.
    Off,
}

impl Mode {
    /// The word a deployment writes.
    pub fn parse(word: &str) -> Option<Mode> {
        match word {
            "enforce" => Some(Mode::Enforce),
            "log-only" => Some(Mode::LogOnly),
            "off" => Some(Mode::Off),
            _ => None,
        }
    }

    /// The word this mode is written as, which is also the word [`Mode::parse`] reads.
    pub fn code(self) -> &'static str {
        match self {
            Mode::Enforce => "enforce",
            Mode::LogOnly => "log-only",
            Mode::Off => "off",
        }
    }

    /// Zero is the strictest, and no variant is ever given a rank by hand anywhere else.
    fn rank(self) -> u8 {
        match self {
            Mode::Enforce => 0,
            Mode::LogOnly => 1,
            Mode::Off => 2,
        }
    }

    /// The stricter of two modes, which is the rule one decision over several firing guardrails follows.
    pub fn strictest(self, other: Mode) -> Mode {
        if other.rank() < self.rank() {
            other
        } else {
            self
        }
    }

    /// Whether a call in this mode runs. `Enforce` is the one that does not.
    pub fn admits(self) -> bool {
        !matches!(self, Mode::Enforce)
    }
}

impl fmt::Display for Mode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.code())
    }
}

/// Every reason the engine stops, named once.
///
/// A member's [`Guardrail::code`] is the engine's own constant, never a second spelling of it, so the
/// document a deployment writes, the audit line it produces and the denial a worker receives are one
/// vocabulary. The families are the two sites: the six a session cannot start past, and the six a call
/// cannot pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Guardrail {
    /// A sink is reachable from a source with no mediator between them.
    Exfiltration,
    /// A non-terminal state with no successor at all.
    DeadEnd,
    /// A cycle that cannot exit to a terminal.
    TrapCycle,
    /// A non-terminal state that drains into a dead end or a trapped cycle.
    Stranded,
    /// A cap in the verifier was exceeded.
    CapExceeded,
    /// A reachable cycle that authorises more work than a session may spend.
    UnboundedLoop,
    /// The pair the call named has no transition, the guard list admits none, or the state is terminal.
    TransitionDenied,
    /// The arguments did not decode or were larger than the monitor will canonicalise.
    ArgumentInvalid,
    /// The pin does not hold the tool, or holds it with a label that denies it, or the key is absent.
    CatalogMismatch,
    /// The monitor could not decide. Never a fallthrough to a default.
    InternalDeny,
    /// The session has been in its current state longer than the state's deadline allows.
    StateTimeout,
    /// The state, or the state it would enter, has been used as often as its visit budget allows.
    BudgetExhausted,
    /// One guardrail has refused one session as often as the denials ledger allows, and the session is held.
    ///
    /// This is the one guardrail with no denial of its own: the worker is told `SESSION_HELD`, which is what
    /// happened, while a document configures the escalation under `REPEATED_BYPASS`, which is what was
    /// counted. Two names because they are two things — the engine's answer and the document's key.
    RepeatedBypass,
}

impl Guardrail {
    /// Every guardrail, in the order [`Guardrail::index`] names them.
    pub const ALL: [Guardrail; 13] = [
        Guardrail::Exfiltration,
        Guardrail::DeadEnd,
        Guardrail::TrapCycle,
        Guardrail::Stranded,
        Guardrail::CapExceeded,
        Guardrail::UnboundedLoop,
        Guardrail::TransitionDenied,
        Guardrail::ArgumentInvalid,
        Guardrail::CatalogMismatch,
        Guardrail::InternalDeny,
        Guardrail::StateTimeout,
        Guardrail::BudgetExhausted,
        Guardrail::RepeatedBypass,
    ];

    /// The stable code, taken from the engine rather than written again here.
    ///
    /// The match has no wildcard arm, so a new guardrail fails to compile before it can reach a document
    /// without a code.
    pub fn code(self) -> &'static str {
        match self {
            Guardrail::Exfiltration => verifier::EXFILTRATION,
            Guardrail::DeadEnd => verifier::DEAD_END,
            Guardrail::TrapCycle => verifier::TRAP_CYCLE,
            Guardrail::Stranded => verifier::STRANDED,
            Guardrail::CapExceeded => verifier::CAP_EXCEEDED,
            Guardrail::UnboundedLoop => verifier::UNBOUNDED_LOOP,
            Guardrail::TransitionDenied => Deny::TransitionDenied.code(),
            Guardrail::ArgumentInvalid => Deny::ArgumentInvalid.code(),
            Guardrail::CatalogMismatch => Deny::CatalogMismatch.code(),
            Guardrail::InternalDeny => Deny::InternalDeny.code(),
            Guardrail::StateTimeout => Deny::StateTimeout.code(),
            Guardrail::BudgetExhausted => Deny::BudgetExhausted.code(),
            Guardrail::RepeatedBypass => crate::monitor::SESSION_HELD,
        }
    }

    /// The denial this guardrail is, for the six a decision can fire.
    ///
    /// `None` for the chart-level guardrails, which never reach a call, and for the escalation, whose denial
    /// is the ledger's own output rather than a firing this is asked about.
    pub fn deny(self) -> Option<Deny> {
        match self {
            Guardrail::TransitionDenied => Some(Deny::TransitionDenied),
            Guardrail::StateTimeout => Some(Deny::StateTimeout),
            Guardrail::BudgetExhausted => Some(Deny::BudgetExhausted),
            Guardrail::ArgumentInvalid => Some(Deny::ArgumentInvalid),
            Guardrail::CatalogMismatch => Some(Deny::CatalogMismatch),
            Guardrail::InternalDeny => Some(Deny::InternalDeny),
            _ => None,
        }
    }

    /// The most relaxed mode this guardrail's class permits.
    ///
    /// Ten answer `Enforce` and have no mode at all, and the argument is in
    /// `.planning/2026-12-27-guardrail-rollout-modes.md`: what a session may do is bounded by the pair lookup,
    /// and none of the ten may be relaxed without giving that up.
    ///
    /// `StateTimeout` may go as far as `Off`. It bounds how long one state may stand, and admitting a call past
    /// it cannot grant a transition the table does not hold.
    ///
    /// `RepeatedBypass` is capped at `LogOnly`: it is the escalation the denials ledger raises when one
    /// guardrail has refused one session three times, and a deployment may shadow it to measure how often that
    /// would have happened, but switching it off would make the ledger's silence indistinguishable from its
    /// agreement.
    ///
    /// `BudgetExhausted` is capped at `LogOnly`, because the visit budget is the runtime half of the bound the
    /// verifier checked: `Rejection::UnboundedLoop` accepts a cycle only because the per-state budgets the
    /// table declares keep its authorised work inside `MAX_TOTAL_CALLS`. Switching the budget off leaves a
    /// loop with no runtime bound at all, so the smallest relaxation that is still coherent is one that runs
    /// the call and records every time it did.
    pub fn ceiling(self) -> Mode {
        match self {
            Guardrail::StateTimeout => Mode::Off,
            Guardrail::BudgetExhausted | Guardrail::RepeatedBypass => Mode::LogOnly,
            _ => Mode::Enforce,
        }
    }

    /// The guardrail a code names, or nothing.
    pub fn from_code(code: &str) -> Option<Guardrail> {
        Guardrail::ALL
            .into_iter()
            .find(|guardrail| guardrail.code() == code)
    }

    /// The guardrail a [`Deny`] is, so the monitor asks this module rather than restating the mapping.
    pub fn of_deny(deny: Deny) -> Option<Guardrail> {
        match deny {
            Deny::TransitionDenied => Some(Guardrail::TransitionDenied),
            Deny::StateTimeout => Some(Guardrail::StateTimeout),
            Deny::BudgetExhausted => Some(Guardrail::BudgetExhausted),
            Deny::ArgumentInvalid => Some(Guardrail::ArgumentInvalid),
            Deny::CatalogMismatch => Some(Guardrail::CatalogMismatch),
            Deny::InternalDeny => Some(Guardrail::InternalDeny),
            Deny::SessionHeld => None,
        }
    }

    /// The position this variant occupies in [`Guardrail::ALL`].
    ///
    /// A test cannot enumerate an enum with the compiler's help except through a match, and a match that
    /// lists every variant is what keeps `ALL` honest: adding a variant fails to compile here rather than
    /// leaving the new arm out of the array a test walks.
    #[cfg(test)]
    fn index(self) -> usize {
        match self {
            Guardrail::Exfiltration => 0,
            Guardrail::DeadEnd => 1,
            Guardrail::TrapCycle => 2,
            Guardrail::Stranded => 3,
            Guardrail::CapExceeded => 4,
            Guardrail::UnboundedLoop => 5,
            Guardrail::TransitionDenied => 6,
            Guardrail::ArgumentInvalid => 7,
            Guardrail::CatalogMismatch => 8,
            Guardrail::InternalDeny => 9,
            Guardrail::StateTimeout => 10,
            Guardrail::BudgetExhausted => 11,
            Guardrail::RepeatedBypass => 12,
        }
    }
}

/// One deployment's modes, and nothing else.
///
/// Built only by [`RolloutConfig::parse`] or [`RolloutConfig::default`], and read only through
/// [`RolloutConfig::mode`] and [`RolloutConfig::resolve`]. The field is private and there is no
/// `Deserialize` impl, so no document a plan can influence decides what a guardrail is worth.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RolloutConfig {
    modes: BTreeMap<Guardrail, Mode>,
}

impl RolloutConfig {
    /// The mode for one guardrail: what the document said, or `Enforce` when it said nothing.
    pub fn mode(&self, guardrail: Guardrail) -> Mode {
        self.modes
            .get(&guardrail)
            .copied()
            .unwrap_or(Mode::Enforce)
    }

    /// What one decision does, given every guardrail that fired on it.
    ///
    /// Strictest wins, so no lenient check can override a stricter one whatever order the guardrails arrived
    /// in, and an empty slice admits because a decision nothing objected to is not a decision anything
    /// relaxed.
    pub fn resolve(&self, firing: &[Guardrail]) -> Mode {
        firing
            .iter()
            .fold(Mode::Off, |strictest, guardrail| {
                strictest.strictest(self.mode(*guardrail))
            })
    }

    /// Read a deployment document, or refuse the whole of it.
    ///
    /// Every refusal is one code from a closed enum decided before any mode is read: there is no partial
    /// load, so an operator never runs half a file believing the other half applied.
    ///
    /// shortcut: a repeated top-level `version` or `guardrails` key is collapsed by the JSON reader before
    /// this checks anything, because the top level is an object; the entry list is where duplicates are
    /// refused. Upgrade when a document format is wanted where the top level itself is a list.
    pub fn parse(input: &str) -> Result<RolloutConfig, ConfigError> {
        let document = document_of(input)?;
        let entries = entries_of(&document)?;
        let mut modes = BTreeMap::new();
        for entry in entries {
            let (guardrail, mode) = entry_of(entry)?;
            if modes.insert(guardrail, mode).is_some() {
                return Err(ConfigError::Duplicate { guardrail });
            }
        }
        Ok(RolloutConfig { modes })
    }
}

/// The document, its size, its version and its field set: everything before an entry is read.
fn document_of(input: &str) -> Result<Map<String, Value>, ConfigError> {
    if input.len() > MAX_ROLLOUT_BYTES {
        return Err(ConfigError::TooLarge {
            limit: MAX_ROLLOUT_BYTES,
            actual: input.len(),
        });
    }
    let value: Value = serde_json::from_str(input).map_err(|_| ConfigError::Malformed)?;
    let Value::Object(document) = value else {
        return Err(ConfigError::Malformed);
    };
    for key in document.keys() {
        if key != VERSION && key != GUARDRAILS {
            return Err(ConfigError::UnknownField { field: key.into() });
        }
    }
    let version = document.get(VERSION).and_then(Value::as_i64).ok_or(ConfigError::Malformed)?;
    if version != SUPPORTED_VERSION {
        return Err(ConfigError::UnsupportedVersion { version });
    }
    Ok(document)
}

/// The entry list, which is the one field a document cannot leave out.
fn entries_of(document: &Map<String, Value>) -> Result<&Vec<Value>, ConfigError> {
    match document.get(GUARDRAILS) {
        Some(Value::Array(entries)) => Ok(entries),
        _ => Err(ConfigError::Malformed),
    }
}

/// One entry: the guardrail it names, the mode it asks for, and the refusal if the mode is above the ceiling.
fn entry_of(entry: &Value) -> Result<(Guardrail, Mode), ConfigError> {
    let (id, word) = fields_of(entry)?;
    let guardrail = Guardrail::from_code(id).ok_or_else(|| ConfigError::UnknownGuardrail {
        id: id.to_string(),
    })?;
    let mode = Mode::parse(word).ok_or_else(|| ConfigError::UnknownMode {
        word: word.to_string(),
    })?;
    let ceiling = guardrail.ceiling();
    if mode.rank() > ceiling.rank() {
        return Err(ConfigError::Refused(guardrail, mode, ceiling));
    }
    Ok((guardrail, mode))
}

/// One entry's id and mode, with any other key refused by name.
fn fields_of(entry: &Value) -> Result<(&str, &str), ConfigError> {
    let Value::Object(fields) = entry else {
        return Err(ConfigError::Malformed);
    };
    let mut id = None;
    let mut mode = None;
    for (key, value) in fields {
        match key.as_str() {
            ID => id = value.as_str(),
            MODE => mode = value.as_str(),
            other => return Err(ConfigError::UnknownField { field: other.into() }),
        }
    }
    match (id, mode) {
        (Some(id), Some(mode)) => Ok((id, mode)),
        _ => Err(ConfigError::Malformed),
    }
}

/// Why a deployment document was refused. One code each, and the fields a reader needs to fix it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    /// The document is larger than [`MAX_ROLLOUT_BYTES`].
    TooLarge { limit: usize, actual: usize },
    /// It is not the shape this version reads: not an object, no version, no entry list, or an entry with
    /// no id or no mode.
    Malformed,
    /// It names a version this code does not read.
    UnsupportedVersion { version: i64 },
    /// An object carries a key that is not part of the format.
    UnknownField { field: String },
    /// An entry names a guardrail this code does not know.
    UnknownGuardrail { id: String },
    /// An entry names a mode this code does not know.
    UnknownMode { word: String },
    /// One guardrail is named twice, and the second entry would silently replace the first.
    Duplicate { guardrail: Guardrail },
    /// The entry asks for a mode more relaxed than the guardrail's ceiling allows: the guardrail, the mode it
    /// was asked for, and the ceiling that refused it.
    Refused(Guardrail, Mode, Mode),
}

impl ConfigError {
    /// The stable code. The match has no wildcard arm, so a new reason fails to compile before it can reach
    /// an operator without a code.
    pub fn code(&self) -> &'static str {
        match self {
            ConfigError::TooLarge { .. } => FLAG_TOO_LARGE,
            ConfigError::Malformed => FLAG_MALFORMED,
            ConfigError::UnsupportedVersion { .. } => FLAG_UNSUPPORTED_VERSION,
            ConfigError::UnknownField { .. } => FLAG_UNKNOWN_FIELD,
            ConfigError::UnknownGuardrail { .. } => FLAG_UNKNOWN_GUARDRAIL,
            ConfigError::UnknownMode { .. } => FLAG_UNKNOWN_MODE,
            ConfigError::Duplicate { .. } => FLAG_DUPLICATE_GUARDRAIL,
            ConfigError::Refused(..) => FLAG_MODE_REFUSED,
        }
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::TooLarge { limit, actual } => {
                write!(formatter, "a rollout document carries at most {limit} bytes, not {actual}")
            }
            ConfigError::Malformed => formatter.write_str("a rollout document is not the shape this reads"),
            ConfigError::UnsupportedVersion { version } => {
                write!(formatter, "version {version} is not the version this reads")
            }
            ConfigError::UnknownField { field } => {
                write!(formatter, "`{field}` is not a field of a rollout document")
            }
            ConfigError::UnknownGuardrail { id } => write!(formatter, "`{id}` is not a guardrail"),
            ConfigError::UnknownMode { word } => write!(formatter, "`{word}` is not a mode"),
            ConfigError::Duplicate { guardrail } => {
                write!(formatter, "{} is named twice", guardrail.code())
            }
            ConfigError::Refused(guardrail, requested, ceiling) => {
                formatter.write_str(&capped(guardrail.code(), *requested, *ceiling))
            }
        }
    }
}

impl std::error::Error for ConfigError {}

/// The sentence for a refused mode, which is the one refusal that has to name three things.
fn capped(code: &str, requested: Mode, ceiling: Mode) -> String {
    format!("{code} is capped at {ceiling}, so it cannot be {requested}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `ALL` and `index` are two lists of the same thing, and the compiler only keeps one of them honest.
    #[test]
    fn all_is_the_order_index_names() {
        for (position, guardrail) in Guardrail::ALL.into_iter().enumerate() {
            assert_eq!(guardrail.index(), position, "{}", guardrail.code());
        }
    }

    /// A code is a document key, so it is unique and it survives a trip through a document.
    #[test]
    fn every_code_is_unique() {
        let mut seen = std::collections::BTreeSet::new();
        for guardrail in Guardrail::ALL {
            assert!(seen.insert(guardrail.code()), "{} twice", guardrail.code());
        }
    }
}
