//! The successor a call takes, and the static code every refusal carries.

use super::{Guard, TRANSITION_DENIED, UNKNOWN_STATE};
use crate::spec::{Transition, ValidatedTable};

/// What the monitor must do with a call: take one transition, or refuse the call with one static
/// code. There is no third arm, because a fallthrough is the failure this resolves.
#[derive(Debug, Clone, Copy)]
pub enum Resolution<'a> {
    Allow(&'a Transition),
    Deny { code: &'static str },
}

impl Resolution<'_> {
    /// The code a denial carries, or `None` when the call is allowed.
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Resolution::Allow(_) => None,
            Resolution::Deny { code } => Some(code),
        }
    }
}

/// The one successor for a `(state, tool)` pair, chosen by priority and then by guard.
///
/// Priority order is total because the table refuses a second row for one
/// `(from, tool, priority)`: an explicit priority outranks an absent one, and the larger number
/// outranks the smaller. Ties are therefore unrepresentable, which is what makes repeated
/// verification of one table select the same successor every time.
///
/// A pair with no row, or with no guard that matches the argument, is `TRANSITION_DENIED`: a denial
/// and not a gap, because the tool is simply not enabled in that state.
pub fn resolve<'a>(
    table: &'a ValidatedTable,
    state: &str,
    tool: &str,
    argument: &str,
) -> Resolution<'a> {
    if !table.states().iter().any(|candidate| candidate.id() == state) {
        return Resolution::Deny {
            code: UNKNOWN_STATE,
        };
    }
    let mut candidates: Vec<&Transition> = table
        .transitions()
        .iter()
        .filter(|transition| transition.from_state() == state && transition.tool() == tool)
        .collect();
    candidates.sort_by_key(|transition| std::cmp::Reverse(rank(transition.priority())));
    for transition in candidates {
        match accepts(transition, argument) {
            Ok(true) => return Resolution::Allow(transition),
            Ok(false) => continue,
            Err(code) => return Resolution::Deny { code },
        }
    }
    Resolution::Deny {
        code: TRANSITION_DENIED,
    }
}

/// Whether one transition's guard accepts the argument, or the static code that makes the answer a
/// refusal rather than a "no". A row with no guard accepts everything it is asked.
fn accepts(transition: &Transition, argument: &str) -> Result<bool, &'static str> {
    let Some(pattern) = transition.guard() else {
        return Ok(true);
    };
    let guard = match Guard::compile(pattern) {
        Ok(guard) => guard,
        Err(error) => return Err(error.code()),
    };
    guard.matches(argument).map_err(|error| error.code())
}

fn rank(priority: Option<u32>) -> u64 {
    priority.map_or(0, |value| u64::from(value) + 1)
}
