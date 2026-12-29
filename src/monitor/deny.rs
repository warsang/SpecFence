//! The closed vocabulary a refused call is spelled with.
//!
//! Nothing in this module carries a string a caller supplied. A [`Deny`] is what the worker is told when
//! the monitor will not execute its call, and a [`Refusal`] is what it is told when the monitor will not
//! even read it. Both are enums with no free-text variant, no `#[non_exhaustive]` and no `Default`, so a
//! consumer that matches every variant keeps matching every variant, and there is no "unknown" arm to fall
//! into: adding a member is a breaking change here rather than a string that arrives at a worker.

use crate::catalog::CATALOG_MISMATCH;
use std::fmt;

/// The code a held session is refused with. It is this module's own rather than the verifier's, because the
/// verifier has no opinion about a session that has been refused too often.
pub const SESSION_HELD: &str = "SESSION_HELD";

/// Every way a decided call is refused.
///
/// The codes are the wire format. A worker gets a `code` from [`Deny::code`] and a `reply` of `DENIED`, and
/// never a sentence, a state name or an argument, because all three would be a channel from the table back
/// to the thing it constrains.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Deny {
    /// The pair the call named has no transition, or the guard list admits none, or the state is terminal.
    /// One code for all three on purpose: telling a worker which of them it hit is a lookup oracle over the
    /// table it is being confined to.
    TransitionDenied,
    /// The session has been in its current state longer than the state's deadline allows.
    StateTimeout,
    /// The state has been entered as many times as its visit budget allows.
    BudgetExhausted,
    /// The arguments did not decode, were not an object, or were larger than the monitor will canonicalise.
    ArgumentInvalid,
    /// The pin does not hold the tool the table routes, or holds it with a label that denies it, or the
    /// monitor holds no credential for it. The monitor is the only egress, so a tool it cannot reach is a
    /// tool the session cannot run.
    CatalogMismatch,
    /// The monitor could not decide: a guard panicked, a decision could not be logged, or an invariant
    /// that only a bug can break did not hold. Never a fallthrough to a default.
    InternalDeny,
    /// One guardrail has refused this session as often as the denials ledger allows, so the session is held
    /// until an operator releases it. It has no guardrail of its own, because it is not something the engine
    /// decided: the escalation is configured as `flags::Guardrail::RepeatedBypass`, which is a document key,
    /// and this is the code a worker is told.
    SessionHeld,
}

impl Deny {
    /// Every variant, in the order [`Deny::index`] names them.
    pub const ALL: [Deny; 7] = [
        Deny::TransitionDenied,
        Deny::StateTimeout,
        Deny::BudgetExhausted,
        Deny::ArgumentInvalid,
        Deny::CatalogMismatch,
        Deny::InternalDeny,
        Deny::SessionHeld,
    ];

    /// The stable code string. The match has no wildcard arm, so a new variant fails to compile here
    /// before it can reach a worker without a code.
    ///
    /// Two of these are the verifier's own constants rather than a second spelling of the same word:
    /// a pair the table does not hold and a budget that runs out are one condition seen from the
    /// verifier's side and from the monitor's, and a session that reports one code for it cannot
    /// disagree with the check that refused it.
    pub fn code(self) -> &'static str {
        match self {
            Deny::TransitionDenied => crate::verifier::TRANSITION_DENIED,
            Deny::StateTimeout => "STATE_TIMEOUT",
            Deny::BudgetExhausted => crate::verifier::BUDGET_EXHAUSTED,
            Deny::ArgumentInvalid => "ARGUMENT_INVALID",
            Deny::CatalogMismatch => CATALOG_MISMATCH,
            Deny::InternalDeny => "INTERNAL_DENY",
            Deny::SessionHeld => SESSION_HELD,
        }
    }

    /// The position this variant occupies in [`Deny::ALL`].
    ///
    /// A test cannot enumerate an enum with the compiler's help except through a match, and a match that
    /// lists every variant is exactly what keeps `ALL` honest: adding a variant fails to compile here
    /// rather than leaving the new arm out of the array a test walks.
    #[cfg(test)]
    fn index(self) -> usize {
        match self {
            Deny::TransitionDenied => 0,
            Deny::StateTimeout => 1,
            Deny::BudgetExhausted => 2,
            Deny::ArgumentInvalid => 3,
            Deny::CatalogMismatch => 4,
            Deny::InternalDeny => 5,
            Deny::SessionHeld => 6,
        }
    }
}

impl fmt::Display for Deny {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

/// Every way a frame is refused before any decision is taken about it.
///
/// This is separate from [`Deny`] because a refusal is not a decision about a call: the monitor never read
/// one. Both are logged, because a worker that cannot authenticate is the first thing an operator wants to
/// see in the trail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Refusal {
    /// The frame carried no `token` field at all.
    NoToken,
    /// The frame carried a token no open session holds.
    WrongToken,
    /// The token named a session that has been ended.
    EndedSession,
    /// The frame was not a frame: not JSON, an unknown field, or larger than the monitor will parse.
    MalformedFrame,
}

impl Refusal {
    /// Every variant, in the order [`Refusal::index`] names them.
    pub const ALL: [Refusal; 4] = [
        Refusal::NoToken,
        Refusal::WrongToken,
        Refusal::EndedSession,
        Refusal::MalformedFrame,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Refusal::NoToken => "SESSION_NO_TOKEN",
            Refusal::WrongToken => "SESSION_WRONG_TOKEN",
            Refusal::EndedSession => "SESSION_ENDED",
            Refusal::MalformedFrame => "SESSION_MALFORMED",
        }
    }

    #[cfg(test)]
    fn index(self) -> usize {
        match self {
            Refusal::NoToken => 0,
            Refusal::WrongToken => 1,
            Refusal::EndedSession => 2,
            Refusal::MalformedFrame => 3,
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

#[cfg(test)]
mod tests {
    use super::{Deny, Refusal};

    /// Every variant's code has to be its own. Two variants that shared one would make the wire answer
    /// ambiguous, and a worker that cannot tell which refusal it got is a worker that has to guess.
    fn assert_codes_are_distinct(codes: &[&str]) {
        let mut distinct = codes.to_vec();
        distinct.sort_unstable();
        distinct.dedup();
        assert_eq!(distinct.len(), codes.len(), "two variants share a code");
    }

    #[test]
    fn deny_all_names_every_variant() {
        for (position, deny) in Deny::ALL.iter().enumerate() {
            assert_eq!(deny.index(), position, "{} is out of order", deny.code());
        }
        assert_codes_are_distinct(&Deny::ALL.map(|deny| deny.code()));
    }

    #[test]
    fn refusal_all_names_every_variant() {
        for (position, refusal) in Refusal::ALL.iter().enumerate() {
            assert_eq!(refusal.index(), position, "{} is out of order", refusal.code());
        }
        assert_codes_are_distinct(&Refusal::ALL.map(|refusal| refusal.code()));
    }
}
