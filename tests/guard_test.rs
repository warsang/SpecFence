//! The guard language's own tests: what it accepts, what it refuses, and how long a match may take.
//!
//! Nothing here builds a table. A guard is compiled and matched on its own, because the deadline
//! test is the whole proof that the matcher is linear in the argument and it needs no chart to say
//! anything.

use specfence::verifier::{Guard, GuardError, MAX_ARGUMENT_BYTES, MAX_GUARD_BYTES};
use std::time::{Duration, Instant};

/// A guard the test expects the language to accept, named when it does not.
fn compiled(pattern: &str) -> Guard {
    match Guard::compile(pattern) {
        Ok(guard) => guard,
        Err(reason) => panic!("expected {pattern} to compile: {reason}"),
    }
}

#[test]
fn a_hostile_argument_against_a_pathological_guard_finishes_inside_a_deadline() {
    let hostile = "a".repeat(MAX_ARGUMENT_BYTES);
    let patterns = ["(a|aa)+c", "(a+)+c", "((a*)*)*c"];
    let started = Instant::now();
    for pattern in patterns {
        let guard = Guard::compile(pattern).unwrap_or_else(|error| panic!("{pattern}: {error}"));
        assert_eq!(guard.matches(&hostile), Ok(false), "{pattern}");
    }
    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_secs(5),
        "three guards over {MAX_ARGUMENT_BYTES} bytes took {elapsed:?}, which is not linear"
    );
}

#[test]
fn an_oversized_argument_is_refused_before_the_matcher_runs() {
    let guard = compiled("a+");
    let at_limit = "a".repeat(MAX_ARGUMENT_BYTES);
    assert_eq!(guard.matches(&at_limit), Ok(true));
    let over = "a".repeat(MAX_ARGUMENT_BYTES + 1);
    match guard.matches(&over) {
        Err(GuardError::ArgumentTooLong { limit, actual }) => {
            assert_eq!(limit, MAX_ARGUMENT_BYTES);
            assert_eq!(actual, MAX_ARGUMENT_BYTES + 1);
        }
        other => panic!("a truncating matcher would have answered Ok: {other:?}"),
    }
}

#[test]
fn a_guard_that_can_match_the_empty_string_is_refused() {
    for pattern in ["a*", "(ab)*", "x?", ""] {
        assert_eq!(
            Guard::compile(pattern).err().map(|error| error.code()),
            Some("GUARD_MATCHES_EMPTY"),
            "{pattern}"
        );
    }
    assert!(Guard::compile("(a|b)+").is_ok());
}

#[test]
fn an_unsupported_construct_is_refused_at_compile_time() {
    for pattern in ["[[:alpha:]]", "\\d", "(?i)a", "a**", "a{100}", "caf\u{e9}"] {
        assert_eq!(
            Guard::compile(pattern).err().map(|error| error.code()),
            Some("GUARD_UNSUPPORTED"),
            "{pattern}"
        );
    }
    assert_eq!(
        Guard::compile("(a").err().map(|error| error.code()),
        Some("GUARD_UNBALANCED")
    );
    let long = "a".repeat(MAX_GUARD_BYTES + 1);
    assert_eq!(
        Guard::compile(&long).err().map(|error| error.code()),
        Some("GUARD_TOO_LONG")
    );
    let complex = "a{1,64}".repeat(20);
    assert_eq!(
        Guard::compile(&complex).err().map(|error| error.code()),
        Some("GUARD_TOO_COMPLEX")
    );
}

#[test]
fn a_guard_matches_the_whole_argument_and_never_a_prefix() {
    let guard = compiled("read");
    assert_eq!(guard.matches("read"), Ok(true));
    assert_eq!(guard.matches("reader"), Ok(false));
    assert_eq!(guard.matches("xread"), Ok(false));
    let anchored = compiled("^read$");
    assert_eq!(anchored.matches("read"), Ok(true));
    assert_eq!(anchored.matches("reader"), Ok(false));
}

#[test]
fn a_character_class_and_a_bounded_repeat_match_what_they_say() {
    let class = compiled("[a-c0-9]+");
    assert_eq!(class.matches("abc019"), Ok(true));
    assert_eq!(class.matches("abd"), Ok(false));
    assert!(!class.is_literal_set(), "a class is not a written-down value");
    let bounded = compiled("a{2,3}");
    assert_eq!(bounded.matches("aa"), Ok(true));
    assert_eq!(bounded.matches("aaa"), Ok(true));
    assert_eq!(bounded.matches("a"), Ok(false));
    assert_eq!(bounded.matches("aaaa"), Ok(false));
    assert!(bounded.is_literal_set(), "a bounded repeat is a literal set");
}
