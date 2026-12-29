//! The rollout document: what it refuses, what it defaults to, and what strictest-wins means.
//!
//! Every case goes through [`RolloutConfig::parse`] with a document a deployment could write, because that
//! is the only way a mode is ever set. There is no constructor to test around, which is the property the
//! `compile_fail` doctests in `src/flags.rs` pin.

use serde_json::{json, Value};
use specfence::flags::{
    Guardrail, Mode, RolloutConfig, MAX_ROLLOUT_BYTES, FLAG_DUPLICATE_GUARDRAIL, FLAG_MALFORMED,
    FLAG_MODE_REFUSED, FLAG_TOO_LARGE, FLAG_UNKNOWN_FIELD, FLAG_UNKNOWN_GUARDRAIL, FLAG_UNKNOWN_MODE,
    FLAG_UNSUPPORTED_VERSION,
};
use specfence::monitor::Deny;
use specfence::verifier;

/// The document shape a deployment writes, built rather than string-formatted so a quote cannot escape.
fn document(entries: &[(&str, &str)]) -> String {
    let guardrails: Vec<Value> = entries
        .iter()
        .map(|(id, mode)| json!({ "id": id, "mode": mode }))
        .collect();
    json!({ "version": 1, "guardrails": guardrails }).to_string()
}

fn refused(source: &str) -> String {
    match RolloutConfig::parse(source) {
        Ok(_) => panic!("{source} was accepted and had to be refused"),
        Err(error) => error.code().to_string(),
    }
}

#[test]
fn every_code_is_the_engines_own_constant() {
    assert_eq!(Guardrail::Exfiltration.code(), verifier::EXFILTRATION);
    assert_eq!(Guardrail::DeadEnd.code(), verifier::DEAD_END);
    assert_eq!(Guardrail::TrapCycle.code(), verifier::TRAP_CYCLE);
    assert_eq!(Guardrail::Stranded.code(), verifier::STRANDED);
    assert_eq!(Guardrail::CapExceeded.code(), verifier::CAP_EXCEEDED);
    assert_eq!(Guardrail::UnboundedLoop.code(), verifier::UNBOUNDED_LOOP);
    assert_eq!(
        Guardrail::TransitionDenied.code(),
        Deny::TransitionDenied.code()
    );
    assert_eq!(
        Guardrail::ArgumentInvalid.code(),
        Deny::ArgumentInvalid.code()
    );
    assert_eq!(
        Guardrail::CatalogMismatch.code(),
        Deny::CatalogMismatch.code()
    );
    assert_eq!(Guardrail::InternalDeny.code(), Deny::InternalDeny.code());
    assert_eq!(Guardrail::StateTimeout.code(), Deny::StateTimeout.code());
    assert_eq!(
        Guardrail::BudgetExhausted.code(),
        Deny::BudgetExhausted.code()
    );
}

#[test]
fn every_guardrail_reads_back_from_its_own_code() {
    for guardrail in Guardrail::ALL {
        assert_eq!(
            Guardrail::from_code(guardrail.code()),
            Some(guardrail),
            "{} does not read back",
            guardrail.code()
        );
    }
    assert_eq!(Guardrail::from_code("NOT_A_GUARDRAIL"), None);
}

/// Every denial a decision can reach is one of the guardrails, and the one that is not is the ledger's own
/// output: `SESSION_HELD` is what a worker is told when a session is held, while `REPEATED_BYPASS` is what a
/// document configures, so the two are deliberately not the same word.
#[test]
fn every_deny_is_one_of_the_guardrails_except_the_ledgers_own() {
    for deny in Deny::ALL {
        match Guardrail::of_deny(deny) {
            Some(guardrail) => assert_eq!(guardrail.code(), deny.code(), "{deny:?}"),
            None => assert_eq!(deny, Deny::SessionHeld, "{deny:?} has no guardrail"),
        }
    }
}

#[test]
fn a_guardrail_reads_back_to_the_denial_it_is() {
    for guardrail in Guardrail::ALL {
        let Some(deny) = guardrail.deny() else {
            continue;
        };
        assert_eq!(Guardrail::of_deny(deny), Some(guardrail), "{deny:?}");
    }
}

#[test]
fn a_document_that_names_nothing_enforces_everything() {
    let config = RolloutConfig::parse(&document(&[])).expect("an empty document is a valid one");
    for guardrail in Guardrail::ALL {
        assert_eq!(config.mode(guardrail), Mode::Enforce, "{}", guardrail.code());
    }
    assert_eq!(RolloutConfig::default(), config);
}

#[test]
fn the_two_cost_guards_may_be_relaxed() {
    let config = RolloutConfig::parse(&document(&[
        (Guardrail::StateTimeout.code(), "off"),
        (Guardrail::BudgetExhausted.code(), "log-only"),
    ]))
    .expect("each cost guard at its own ceiling");
    assert_eq!(config.mode(Guardrail::StateTimeout), Mode::Off);
    assert_eq!(config.mode(Guardrail::BudgetExhausted), Mode::LogOnly);
    assert_eq!(config.mode(Guardrail::Exfiltration), Mode::Enforce);
}

/// The visit budget is the runtime half of the verifier's cost bound, so it stops at shadowing.
#[test]
fn the_visit_budget_may_be_shadowed_but_not_switched_off() {
    assert_eq!(Guardrail::BudgetExhausted.ceiling(), Mode::LogOnly);
    let off = document(&[(Guardrail::BudgetExhausted.code(), "off")]);
    assert_eq!(refused(&off), FLAG_MODE_REFUSED);
    let rendered = RolloutConfig::parse(&off).expect_err("off is above the ceiling").to_string();
    assert!(rendered.contains("log-only"), "{rendered}");
}

/// The refusal for one guardrail and one mode, as the sentence an operator would read.
fn refused_dial(guardrail: Guardrail, mode: &str) -> String {
    let source = document(&[(guardrail.code(), mode)]);
    assert_eq!(
        refused(&source),
        FLAG_MODE_REFUSED,
        "{} {mode}",
        guardrail.code()
    );
    let error = RolloutConfig::parse(&source).expect_err("a locked guardrail has no mode");
    error.to_string()
}

#[test]
fn every_locked_guardrail_refuses_a_dial() {
    let locked: Vec<Guardrail> = Guardrail::ALL
        .into_iter()
        .filter(|guardrail| guardrail.ceiling() == Mode::Enforce)
        .collect();
    assert_eq!(locked.len(), 10, "ten of the twelve guardrails have no mode");
    for guardrail in locked {
        for mode in ["log-only", "off"] {
            let rendered = refused_dial(guardrail, mode);
            assert!(rendered.contains(guardrail.code()), "{rendered}");
            assert!(rendered.contains("enforce"), "{rendered}");
        }
    }
}

#[test]
fn the_exfiltration_invariant_has_no_mode() {
    assert_eq!(
        Guardrail::from_code(verifier::EXFILTRATION),
        Some(Guardrail::Exfiltration)
    );
    assert_eq!(Guardrail::Exfiltration.ceiling(), Mode::Enforce);
    let source = document(&[(Guardrail::Exfiltration.code(), "log-only")]);
    assert_eq!(refused(&source), FLAG_MODE_REFUSED);
}

#[test]
fn an_unknown_guardrail_is_refused() {
    let source = document(&[("NOT_A_GUARDRAIL", "log-only")]);
    assert_eq!(refused(&source), FLAG_UNKNOWN_GUARDRAIL);
}

#[test]
fn an_unknown_mode_is_refused() {
    let source = document(&[(Guardrail::StateTimeout.code(), "maybe")]);
    assert_eq!(refused(&source), FLAG_UNKNOWN_MODE);
}

#[test]
fn an_unknown_field_is_refused_in_the_document_and_in_an_entry() {
    let top = json!({ "version": 1, "guardrails": [], "extra": true }).to_string();
    assert_eq!(refused(&top), FLAG_UNKNOWN_FIELD);
    let entry = json!({
        "version": 1,
        "guardrails": [{ "id": Guardrail::StateTimeout.code(), "mode": "off", "why": "because" }],
    })
    .to_string();
    assert_eq!(refused(&entry), FLAG_UNKNOWN_FIELD);
}

#[test]
fn a_duplicate_is_refused_rather_than_collapsed() {
    let source = document(&[
        (Guardrail::StateTimeout.code(), "log-only"),
        (Guardrail::StateTimeout.code(), "off"),
    ]);
    assert_eq!(refused(&source), FLAG_DUPLICATE_GUARDRAIL);
}

#[test]
fn a_version_this_does_not_read_is_refused() {
    let source = json!({ "version": 2, "guardrails": [] }).to_string();
    assert_eq!(refused(&source), FLAG_UNSUPPORTED_VERSION);
}

#[test]
fn an_oversized_document_is_refused_before_it_is_parsed() {
    let source = "x".repeat(MAX_ROLLOUT_BYTES + 1);
    assert_eq!(refused(&source), FLAG_TOO_LARGE);
}

#[test]
fn a_document_of_the_wrong_shape_is_refused() {
    for source in ["{", "[]", "{}", r#"{"version":1}"#, r#"{"version":1,"guardrails":{}}"#] {
        assert_eq!(refused(source), FLAG_MALFORMED, "{source}");
    }
    let no_mode = json!({
        "version": 1,
        "guardrails": [{ "id": Guardrail::StateTimeout.code() }],
    })
    .to_string();
    assert_eq!(refused(&no_mode), FLAG_MALFORMED);
}

#[test]
fn strictest_wins_whatever_the_order() {
    let config = RolloutConfig::parse(&document(&[
        (Guardrail::StateTimeout.code(), "log-only"),
        (Guardrail::BudgetExhausted.code(), "log-only"),
    ]))
    .expect("both cost guards relaxed");
    let both = [Guardrail::StateTimeout, Guardrail::BudgetExhausted];
    assert_eq!(config.resolve(&both), Mode::LogOnly);
    assert_eq!(config.resolve(&[both[1], both[0]]), Mode::LogOnly);
    assert_eq!(config.resolve(&[]), Mode::Off, "nothing fired, nothing stopped");
    assert_eq!(config.resolve(&[Guardrail::Exfiltration]), Mode::Enforce);
    assert_eq!(
        config.resolve(&[Guardrail::Exfiltration, Guardrail::StateTimeout]),
        Mode::Enforce,
        "a relaxed guardrail cannot soften a locked one in the same decision"
    );
}

#[test]
fn a_guardrail_the_document_did_not_mention_still_enforces() {
    let one = RolloutConfig::parse(&document(&[(Guardrail::StateTimeout.code(), "log-only")]))
        .expect("one cost guard relaxed");
    assert_eq!(one.resolve(&[Guardrail::StateTimeout]), Mode::LogOnly);
    assert_eq!(
        one.resolve(&[Guardrail::StateTimeout, Guardrail::BudgetExhausted]),
        Mode::Enforce,
        "the guardrail the document did not mention is the one that decides"
    );
}

#[test]
fn the_stricter_of_two_is_the_one_that_stops() {
    assert_eq!(Mode::Enforce.strictest(Mode::Off), Mode::Enforce);
    assert_eq!(Mode::Off.strictest(Mode::Enforce), Mode::Enforce);
    assert_eq!(Mode::LogOnly.strictest(Mode::Off), Mode::LogOnly);
    assert_eq!(Mode::Off.strictest(Mode::Off), Mode::Off);
    assert!(!Mode::Enforce.admits());
    assert!(Mode::LogOnly.admits());
    assert!(Mode::Off.admits());
}

#[test]
fn the_words_round_trip() {
    for mode in [Mode::Enforce, Mode::LogOnly, Mode::Off] {
        assert_eq!(Mode::parse(mode.code()), Some(mode), "{}", mode.code());
        assert_eq!(mode.to_string(), mode.code());
    }
    assert_eq!(Mode::parse("ENFORCE"), None);
}
