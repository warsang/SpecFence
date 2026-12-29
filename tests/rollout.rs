//! What a deployment document does to a real call: a relaxed guardrail, an escalation, and a hold.
//!
//! The harness is in `tests/support`, shared with the other suites that build a monitor.

pub mod support;

use specfence::flags::Guardrail;
use specfence::monitor::{verify, Deny};
use support::*;
use support::{TOOL_READ, TOOL_WRITE};

#[test]
fn the_state_deadline_denies_by_default() {
    let h = harness(TABLE, &[]);
    let token = h.open();
    h.expire();
    let reply = h.monitor.serve(&frame(&token, "start", TOOL_READ, "{}"));
    assert_eq!(field(&reply, "code"), Deny::StateTimeout.code().to_string());
    assert_eq!(h.calls(), 0, "an enforced deadline stops the call");
    assert!(h.log().contains(&word(DENIED, Deny::StateTimeout)));
}

#[test]
fn a_logged_timeout_admits_and_says_so() {
    let h = harness(TABLE, &[(Guardrail::StateTimeout.code(), "log-only")]);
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
    let h = harness(TABLE, &[(Guardrail::StateTimeout.code(), "off")]);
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
    let h = harness(TABLE, &[(Guardrail::StateTimeout.code(), "log-only")]);
    let token = h.open();
    h.expire();
    let reply = h.monitor.serve(&frame(&token, "start", TOOL_WRITE, "{}"));
    assert_eq!(field(&reply, "code"), Deny::TransitionDenied.code().to_string());
    assert_eq!(h.calls(), 0, "the confinement still holds");
    let written: Vec<String> = h.log().lines().map(str::to_string).collect();
    assert_eq!(written.len(), 2, "{written:?}");
    assert!(written[0].ends_with(&word(LOGGED, Deny::StateTimeout)), "{written:?}");
    assert!(
        written[1].ends_with(&word(DENIED, Deny::TransitionDenied)),
        "{written:?}"
    );
}

/// The table whose entry state has no budget left, so opening a session is already one visit past it.
///
/// It lives in a fixture rather than inline because the same key in a third source file is a literal three
/// files have to keep in step, which is what `tests/support` exists to avoid.
const SPENT: &str = include_str!("fixtures/spent.json");

#[test]
fn three_refusals_hold_the_session() {
    let h = harness(TABLE, &[]);
    let token = h.open();
    for _ in 0..2 {
        assert_eq!(
            field(&h.monitor.serve(&frame(&token, "start", TOOL_WRITE, "{}")), "code"),
            Deny::TransitionDenied.code().to_string()
        );
    }
    assert_eq!(
        h.log().matches(&word(DENIED, Deny::TransitionDenied)).count(),
        2
    );
    assert_eq!(
        field(&h.monitor.serve(&frame(&token, "start", TOOL_WRITE, "{}")), "code"),
        Deny::TransitionDenied.code().to_string(),
        "the third refusal is still the refusal it is"
    );
    assert!(
        !h.log().contains(&word(DENIED, Deny::SessionHeld)),
        "the crossing itself writes no line while the escalation is enforced"
    );
    let reply = h.monitor.serve(&frame(&token, "start", TOOL_READ, "{}"));
    assert_eq!(field(&reply, "code"), Deny::SessionHeld.code().to_string());
    assert_eq!(h.calls(), 0, "a held session reaches no tool");
}

/// A held session learns nothing about the table by varying what it names.
#[test]
fn a_held_session_learns_nothing() {
    let h = harness(TABLE, &[]);
    let token = h.open();
    for _ in 0..3 {
        h.monitor.serve(&frame(&token, "start", TOOL_WRITE, "{}"));
    }
    let answers: Vec<String> = [
        frame(&token, "nowhere", TOOL_READ, "{}"),
        frame(&token, "start", "fs.exec", "{}"),
        frame(&token, "start", TOOL_READ, r#"{"path":"a.txt"}"#),
    ]
    .iter()
    .map(|frame| field(&h.monitor.serve(frame), "code"))
    .collect();
    assert_eq!(
        answers,
        vec![Deny::SessionHeld.code().to_string(); 3],
        "one code for every frame a held session sends"
    );
}

/// Shadowed, the escalation records the crossing once and holds nobody.
#[test]
fn a_shadowed_escalation_does_not_hold() {
    let h = harness(TABLE, &[(Guardrail::RepeatedBypass.code(), "log-only")]);
    let token = h.open();
    for _ in 0..3 {
        h.monitor.serve(&frame(&token, "start", TOOL_WRITE, "{}"));
    }
    let log = h.log();
    assert_eq!(
        log.matches(&word(LOGGED, Deny::SessionHeld)).count(),
        1,
        "{log}"
    );
    completed(&h.monitor.serve(&frame(&token, "start", TOOL_READ, r#"{"path":"a.txt"}"#)));
    assert_eq!(h.calls(), 1, "a shadowed escalation stops nothing");
}

/// A release restores one session, clears its counts, and says whether it restored anything.
#[test]
fn a_release_restores_one_session_and_clears_the_counts() {
    let h = harness(TABLE, &[]);
    let (first, first_token) = h.open_with_id();
    let second_token = h.open();
    for token in [&first_token, &second_token] {
        for _ in 0..3 {
            h.monitor.serve(&frame(token, "start", TOOL_WRITE, "{}"));
        }
    }
    assert!(h.monitor.release(&first).expect("a release"));
    completed(&h.monitor.serve(&frame(&first_token, "start", TOOL_READ, r#"{"path":"a.txt"}"#)));
    assert_eq!(
        field(&h.monitor.serve(&frame(&second_token, "start", TOOL_READ, "{}")), "code"),
        Deny::SessionHeld.code().to_string(),
        "the other session stays held"
    );
    assert!(
        !h.monitor.release(&first).expect("a release"),
        "a second release restored nothing"
    );
}

/// A call that fires two guardrails is decided once, and the denial names the enforced one.
#[test]
fn two_firing_guardrails_resolve_once() {
    let h = harness(SPENT, &[(Guardrail::StateTimeout.code(), "log-only")]);
    let token = h.open();
    h.expire();
    let reply = h.monitor.serve(&frame(&token, "start", TOOL_READ, r#"{"path":"a.txt"}"#));
    assert_eq!(
        field(&reply, "code"),
        Deny::BudgetExhausted.code().to_string(),
        "the enforced guardrail names the denial, not the shadowed one"
    );
    let log = h.log();
    assert!(
        !log.contains(&word(LOGGED, Deny::StateTimeout)),
        "a denial writes the denial only: {log}"
    );
    assert!(!log.contains(&word(DENIED, Deny::StateTimeout)), "{log}");
    assert_eq!(h.calls(), 0);
}

/// Both relaxed, a call that fires both admits and says which two bounds it passed.
#[test]
fn two_relaxed_guardrails_both_reach_the_chain() {
    let h = harness(
        SPENT,
        &[
            (Guardrail::StateTimeout.code(), "log-only"),
            (Guardrail::BudgetExhausted.code(), "log-only"),
        ],
    );
    let token = h.open();
    h.expire();
    completed(&h.monitor.serve(&frame(&token, "start", TOOL_READ, r#"{"path":"a.txt"}"#)));
    let log = h.log();
    assert!(log.contains(&word(LOGGED, Deny::StateTimeout)), "{log}");
    assert!(log.contains(&word(LOGGED, Deny::BudgetExhausted)), "{log}");
    assert_eq!(h.calls(), 1, "the call ran");
}
