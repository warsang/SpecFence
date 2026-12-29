//! The decision: what one call is allowed to do, and what happens when a guardrail says no.
//!
//! This is `Monitor`'s inner half, kept in its own module because the runtime surface — the frame in, the reply
//! out, the record written before the effect — is what a reader comes to `monitor` for, and this is the part
//! that answers. `decide` and `refuse` are `pub(super)` and the rest are private to this module, so a decision
//! is reachable through [`Monitor::serve`](super::Monitor::serve) and through nothing else. The denials ledger
//! lives here too: it is what a decision writes to, and a caller that could reach it without deciding would be
//! able to hold a session that never made a call.
//!
//! Two rules live here and are visible in the code below. The order of the checks is part of the design — the
//! session's own state is answered before the table is read, so a worker cannot learn which pairs exist by
//! letting its state expire — and a guardrail the deployment shadowed may never name the reason a worker is
//! refused.

use super::*;
use std::collections::{BTreeMap, BTreeSet};

impl Monitor {
    /// The decision: every check that must hold before an admit line is written, in a fixed order.
    ///
    /// The order is part of the design. The session's own state is checked before the table is read, the
    /// table before the catalog, the catalog before the approval, and the approval before the budget of the
    /// state it would enter, so a refusal never spends an approval and never says anything about a tool the
    /// table does not route.
    pub(super) fn decide(
        &self,
        session: &Session,
        approvals: &mut approval::Approvals,
        frame: &Frame,
        call: &ToolCall,
        now: u64,
    ) -> Result<String, Deny> {
        let current = self.cost_checks(session, call, now)?;
        let step = self.resolve_step(current, call)?;
        let to = step.to().to_string();
        self.reachable(call)?;
        let target = self.table.state(&to).ok_or(Deny::InternalDeny)?;
        let visits = session.visits.get(&to).copied().unwrap_or(0);
        if visits.saturating_add(1) > target.visit_budget() {
            self.relaxed(Deny::BudgetExhausted, session, call)?;
        }
        if current.taint() == Taint::Approval {
            approvals.consume(frame.approval.as_deref(), &session.id, call.hash(), now)?;
        }
        Ok(to)
    }

    /// The checks a decision makes before it reads the table's rows, resolved together.
    ///
    /// These two are the only guardrails that can fire on one decision at the same time, because both are
    /// answered from the session's own state: how long it has stood, and how often it has been entered. They go
    /// to the rollout config as one list, so a call that trips both is decided once and denied for the stricter
    /// of them rather than for whichever check happens to run first.
    fn cost_checks(&self, session: &Session, call: &ToolCall, now: u64) -> Result<&StateRow, Deny> {
        if call.state() != session.current {
            return Err(Deny::TransitionDenied);
        }
        let state = self.table.state(&session.current).ok_or(Deny::InternalDeny)?;
        let mut firing: [Guardrail; 2] = [Guardrail::StateTimeout; 2];
        let mut count = 0;
        if now.saturating_sub(session.entered_ms) > self.limits.state_ttl_ms {
            firing[count] = Guardrail::StateTimeout;
            count += 1;
        }
        if session.visits.get(&session.current).copied().unwrap_or(0) > state.visit_budget() {
            firing[count] = Guardrail::BudgetExhausted;
            count += 1;
        }
        self.relaxed_all(&firing[..count], session, call)?;
        Ok(state)
    }

    /// Find the successor this call takes from a state whose cost checks have passed, or say why it takes none.
    fn resolve_step<'a>(&self, state: &'a StateRow, call: &ToolCall) -> Result<&'a Step, Deny> {
        if state.is_terminal() {
            return Err(Deny::TransitionDenied);
        }
        let row = state.row(call.tool()).ok_or(Deny::TransitionDenied)?;
        for step in row.steps() {
            if self.guard_admits(step, call)? {
                return Ok(step);
            }
        }
        Err(Deny::TransitionDenied)
    }

    /// Ask the rollout config once for every guardrail a decision fired, and record what it answered.
    ///
    /// The denial is the first firing guardrail *whose mode is `Enforce`*, because a guardrail the document
    /// shadowed may not be the reason a worker is refused. Every firing guardrail whose mode is `LogOnly` gets
    /// its own `LOGGED:` entry, written before the effect like every other decision, so a call that passes a
    /// relaxed bound says which one it passed.
    fn relaxed_all(&self, firing: &[Guardrail], session: &Session, call: &ToolCall) -> Result<(), Deny> {
        if firing.is_empty() {
            return Ok(());
        }
        if self.rollout.resolve(firing) == Mode::Enforce {
            let enforced = firing
                .iter()
                .copied()
                .find(|guardrail| self.rollout.mode(*guardrail) == Mode::Enforce)
                .and_then(Guardrail::deny);
            return Err(enforced.unwrap_or(Deny::InternalDeny));
        }
        for guardrail in firing {
            if self.rollout.mode(*guardrail) != Mode::LogOnly {
                continue;
            }
            let Some(deny) = guardrail.deny() else {
                return Err(Deny::InternalDeny);
            };
            self.record(
                &session.id,
                call.state(),
                call.tool(),
                call.arguments_digest(),
                Outcome::Logged(deny),
            )
            .map_err(|_| Deny::InternalDeny)?;
        }
        Ok(())
    }

    /// Write a denial, count it, and escalate the session if this was the refusal that reached the threshold.
    ///
    /// `InternalDeny` is not counted: the monitor failing to decide is an operational fault rather than
    /// something the session did, and counting it would let a bug hold a session. `SessionHeld` is not counted
    /// either — it is this ledger's own output.
    ///
    /// The crossing writes a line only when the escalation is shadowed, because under `Enforce` the first
    /// `DENIED:SESSION_HELD` on the next call already says the session is held, and a second line with the same
    /// words would be noise rather than a record.
    pub(super) fn refuse(
        &self,
        denials: &mut Denials,
        session: &str,
        state: &str,
        tool: &str,
        call: &str,
        deny: Deny,
    ) {
        if self
            .record(session, state, tool, call, Outcome::Denied(deny))
            .is_err()
        {
            return;
        }
        let Some(guardrail) = Guardrail::of_deny(deny) else {
            return;
        };
        if guardrail == Guardrail::InternalDeny {
            return;
        }
        if !denials.count(session, guardrail) {
            return;
        }
        match self.rollout.resolve(&[Guardrail::RepeatedBypass]) {
            Mode::LogOnly => self.note(session, state, tool, call, Outcome::Logged(Deny::SessionHeld)),
            _ => {
                denials.hold(session);
            }
        }
    }

    /// Ask the rollout config what a firing guardrail means here, and record the answer before the effect.
    ///
    /// `Ok` means the call goes on: the guardrail is relaxed and, in `LogOnly`, the entry that names it is
    /// already in the chain. `Err` is the denial the caller returns, which is the guardrail itself unless the
    /// entry could not be written — a relaxed admit that cannot be recorded is [`Deny::InternalDeny`],
    /// because a decision nobody can read back is the one outcome the chain exists to prevent. `Enforce` is
    /// the answer for everything the document did not mention.
    fn relaxed(&self, deny: Deny, session: &Session, call: &ToolCall) -> Result<(), Deny> {
        let Some(guardrail) = Guardrail::of_deny(deny) else {
            return Err(deny);
        };
        match self.rollout.resolve(&[guardrail]) {
            Mode::Enforce => Err(deny),
            Mode::LogOnly => {
                self.record(
                    &session.id,
                    call.state(),
                    call.tool(),
                    call.arguments_digest(),
                    Outcome::Logged(deny),
                )
                .map_err(|_| Deny::InternalDeny)
            }
            Mode::Off => Ok(()),
        }
    }

    /// Ask one step's guard, and turn a panicking guard into a denial.
    ///
    /// The guard is the one implementation a deployment supplies, so it is also the one place a decision can
    /// unwind. Catching it here rather than at the seam keeps the monitor's answer in its own vocabulary:
    /// whatever the guard did, the worker is told [`Deny::InternalDeny`] and the state does not move.
    fn guard_admits(&self, step: &Step, call: &ToolCall) -> Result<bool, Deny> {
        match catch_unwind(AssertUnwindSafe(|| self.guards.admits(step.guard(), call))) {
            Ok(admitted) => Ok(admitted),
            Err(_) => Err(Deny::InternalDeny),
        }
    }

    /// The half of the catalog check a table cannot make: the pin has to know the tool and admit it, and the
    /// monitor has to hold the credential, or the call has no route out of this process at all.
    fn reachable(&self, call: &ToolCall) -> Result<(), Deny> {
        let Some(labels) = self.labels.get(call.tool()) else {
            return Err(Deny::CatalogMismatch);
        };
        if labels.verdict() != Verdict::Admit {
            return Err(Deny::CatalogMismatch);
        }
        match self.keys.credential(call.tool()) {
            Some(_) => Ok(()),
            None => Err(Deny::CatalogMismatch),
        }
    }
}

/// How many times one guardrail may refuse one session before that session is held.
///
/// Three is a policy number and not a measurement: one more than a client's retry and one fewer than a loop. It
/// is a compiled constant with no field that can raise it, because a document that could raise a threshold is a
/// document that could switch the escalation off, which the class table in `flags` already refuses. A
/// deployment that wants to know whether three is right for its traffic runs the escalation at `log-only` and
/// reads how often it would have held.
pub const REPEATS_BEFORE_HOLD: u32 = 3;

/// The denials ledger: what one session keeps being refused for.
///
/// A refusal is written to the chain and forgotten. This is the part that remembers: it counts refusals per
/// session and per guardrail, and a session whose count for any one guardrail reaches [`REPEATS_BEFORE_HOLD`] is
/// held — refused before its state and tool are read, until an operator releases it.
///
/// The held sessions are their own set. A first draft derived "held" from the counts, which is true only while
/// the escalation is enforced: once `REPEATED_BYPASS` is shadowed the count still rises and nobody is held, so
/// the derivation could not tell a shadowed crossing from an enforced one. The set is written by the one caller
/// that has asked the rollout config what the crossing means.
#[derive(Debug, Default)]
pub(crate) struct Denials {
    counts: BTreeMap<(String, Guardrail), u32>,
    held: BTreeSet<String>,
}

impl Denials {
    /// Count one refusal, answering whether this is the one that reached the threshold.
    ///
    /// The answer is true once per crossing, because a held session is refused before it reaches a decision and
    /// that refusal is not counted.
    pub(crate) fn count(&mut self, session: &str, guardrail: Guardrail) -> bool {
        let count = self
            .counts
            .entry((session.to_string(), guardrail))
            .or_insert(0);
        *count = count.saturating_add(1);
        *count == REPEATS_BEFORE_HOLD
    }

    /// Hold a session, answering whether the hold is new. Holding twice is neither an error nor a second hold,
    /// the way `Quarantine::hold` answers in `src/shadow.rs`.
    pub(crate) fn hold(&mut self, session: &str) -> bool {
        self.held.insert(session.to_string())
    }

    /// Whether this session is held.
    pub(crate) fn holds(&self, session: &str) -> bool {
        self.held.contains(session)
    }

    /// Release a session, answering whether it was held.
    ///
    /// A release clears the counts, because it is an operator's decision that the session may continue: without
    /// that, a release would last exactly one call, since the count would still be at the threshold.
    pub(crate) fn release(&mut self, session: &str) -> bool {
        let held = self.held.remove(session);
        self.counts.retain(|(id, _), _| id != session);
        held
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_threshold_is_the_crossing_and_it_happens_once() {
        let mut denials = Denials::default();
        assert!(!denials.count("s0", Guardrail::TransitionDenied));
        assert!(!denials.count("s0", Guardrail::TransitionDenied));
        assert!(denials.count("s0", Guardrail::TransitionDenied));
        assert!(!denials.count("s0", Guardrail::TransitionDenied));
        assert!(!denials.count("s0", Guardrail::TransitionDenied));
    }

    #[test]
    fn a_count_does_not_hold_anything_by_itself() {
        let mut denials = Denials::default();
        for _ in 0..REPEATS_BEFORE_HOLD {
            denials.count("s0", Guardrail::TransitionDenied);
        }
        assert!(
            !denials.holds("s0"),
            "a shadowed crossing counts and holds nobody, so the set decides"
        );
        assert!(denials.hold("s0"));
        assert!(denials.holds("s0"));
        assert!(!denials.hold("s0"), "holding twice is not a second hold");
    }

    #[test]
    fn counts_are_per_session_and_per_guardrail() {
        let mut denials = Denials::default();
        for _ in 0..REPEATS_BEFORE_HOLD {
            denials.count("s0", Guardrail::TransitionDenied);
        }
        assert!(denials.hold("s0"));
        assert!(!denials.holds("s1"), "a hold is one session wide");

        for guardrail in [
            Guardrail::TransitionDenied,
            Guardrail::BudgetExhausted,
            Guardrail::CatalogMismatch,
        ] {
            assert!(!denials.count("s1", guardrail));
        }
        assert!(
            !denials.holds("s1"),
            "three different refusals are not one repeated bypass"
        );
    }

    #[test]
    fn a_release_clears_the_counts_and_reports_whether_it_restored_anything() {
        let mut denials = Denials::default();
        assert!(!denials.release("s0"), "nothing was held");
        for _ in 0..REPEATS_BEFORE_HOLD {
            denials.count("s0", Guardrail::TransitionDenied);
        }
        denials.hold("s0");
        assert!(denials.release("s0"));
        assert!(!denials.holds("s0"));
        assert!(!denials.count("s0", Guardrail::TransitionDenied));
        assert!(!denials.holds("s0"), "the count starts again");
    }

    #[test]
    fn releasing_one_session_leaves_the_others_held() {
        let mut denials = Denials::default();
        for session in ["s0", "s1"] {
            denials.hold(session);
        }
        assert!(denials.release("s0"));
        assert!(!denials.holds("s0"));
        assert!(denials.holds("s1"));
    }
}
