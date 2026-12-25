//! A parameter guard, compiled once and matched in time linear in the argument.
//!
//! The guard text lives in the frozen table and is matched against an argument the worker chose, so
//! the matcher runs on hostile input inside the component that decides whether a call happens. A
//! backtracking matcher lets one long argument stall that component: `(a|aa)+c` against a kilobyte
//! of `a` is more work than the heat death of the universe, and the argument costs the attacker
//! nothing. This module therefore compiles a guard to a Thompson NFA and simulates it one byte at a
//! time, so the work is `argument.len() * states(guard)` whatever the pattern looks like. There is no
//! path in this file that revisits a position.
//!
//! The language is deliberately smaller than a general regex. A guard is an allowlist of argument
//! shapes with no lookaround, no backreference, no POSIX class and no non-ASCII byte, because a guard
//! is written by hand in a table and every construct it cannot express is one the author has to
//! write as a literal instead. A construct outside the language is refused by [`Guard::compile`], so
//! it fails when the table is verified rather than the first time a call carries it.
//!
//! - `.` matches one byte, any of the 256.
//! - `[...]`, `[^...]`, ranges `a-z`, and `\` escapes inside them.
//! - `*`, `+`, `?`, `{m}`, `{m,}` and `{m,n}`, with `n` at most [`MAX_REPEAT`](super::MAX_REPEAT).
//! - `|` and `( )` group.
//! - `^` at the start and `$` at the end only, where both are redundant: a guard is always matched
//!   against the whole argument, never a prefix of it.
//!
//! A guard that accepts the empty argument is refused, because it would admit a call carrying
//! nothing at all while reading like a restriction.
//!
//! The work is split three ways: [`parse`] turns the text into a syntax tree, [`compile`] turns that
//! tree into instructions, and this file holds the instructions and simulates them.

mod compile;
mod parse;

use crate::verifier::{MAX_ARGUMENT_BYTES, MAX_GUARD_BYTES, MAX_GUARD_STATES};
use parse::Parsed;

/// A slot that no instruction points at yet. [`patch`] fills it once the fragment that owns the hole
/// knows where it continues.
const HOLE: usize = usize::MAX;

/// The codes a refused or failed guard reports. Each one is stable: a session denies with it.
pub const GUARD_TOO_LONG: &str = "GUARD_TOO_LONG";
pub const GUARD_UNSUPPORTED: &str = "GUARD_UNSUPPORTED";
pub const GUARD_TOO_COMPLEX: &str = "GUARD_TOO_COMPLEX";
pub const GUARD_UNBALANCED: &str = "GUARD_UNBALANCED";
pub const GUARD_MATCHES_EMPTY: &str = "GUARD_MATCHES_EMPTY";
pub const ARGUMENT_TOO_LONG: &str = "ARGUMENT_TOO_LONG";

/// Every way a guard can be refused at compile time, or an argument refused before matching.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuardError {
    /// The guard text alone is longer than [`MAX_GUARD_BYTES`](super::MAX_GUARD_BYTES).
    TooLong { limit: usize, actual: usize },
    /// A construct outside the guard language, at this byte offset in the pattern.
    Unsupported { construct: &'static str, at: usize },
    /// A `(` or `[` that never closes, or a `)` or `]` that never opened.
    Unbalanced { at: usize },
    /// The expanded automaton would exceed [`MAX_GUARD_STATES`](super::MAX_GUARD_STATES).
    TooComplex { limit: usize, actual: usize },
    /// The guard accepts the empty argument, so it restricts nothing.
    MatchesEmpty,
    /// The argument was refused before the matcher ran, rather than truncated and matched.
    ArgumentTooLong { limit: usize, actual: usize },
}

impl GuardError {
    pub fn code(&self) -> &'static str {
        match self {
            GuardError::TooLong { .. } => GUARD_TOO_LONG,
            GuardError::Unsupported { .. } => GUARD_UNSUPPORTED,
            GuardError::Unbalanced { .. } => GUARD_UNBALANCED,
            GuardError::TooComplex { .. } => GUARD_TOO_COMPLEX,
            GuardError::MatchesEmpty => GUARD_MATCHES_EMPTY,
            GuardError::ArgumentTooLong { .. } => ARGUMENT_TOO_LONG,
        }
    }

    /// The sentence the code stands for.
    pub fn detail(&self) -> String {
        match self {
            GuardError::TooLong { limit, actual } => {
                format!("the guard is {actual} bytes, over the {limit} byte limit")
            }
            GuardError::Unsupported { construct, at } => {
                format!("the guard uses {construct} at byte {at}, which the guard language excludes")
            }
            GuardError::Unbalanced { at } => {
                format!("the guard has an unbalanced group or class ending at byte {at}")
            }
            GuardError::TooComplex { limit, actual } => format!(
                "the guard expands to {actual} automaton states, over the {limit} state limit"
            ),
            GuardError::MatchesEmpty => {
                "the guard matches the empty argument, so it admits a call carrying nothing"
                    .to_string()
            }
            GuardError::ArgumentTooLong { limit, actual } => format!(
                "the argument is {actual} bytes, over the {limit} byte limit, so it is refused rather than truncated"
            ),
        }
    }

    /// A guard longer than the text limit. Built here so the limit is written down once.
    fn too_long(actual: usize) -> GuardError {
        GuardError::TooLong {
            limit: MAX_GUARD_BYTES,
            actual,
        }
    }

    /// A construct the guard language excludes, at the offset that carried it.
    fn unsupported(construct: &'static str, at: usize) -> GuardError {
        GuardError::Unsupported { construct, at }
    }

    /// A `(` or `[` that never closes, or a `)` or `]` that never opened.
    fn unbalanced(at: usize) -> GuardError {
        GuardError::Unbalanced { at }
    }

    /// An automaton that would outgrow the state limit.
    fn too_complex(actual: usize) -> GuardError {
        GuardError::TooComplex {
            limit: MAX_GUARD_STATES,
            actual,
        }
    }

    /// A repetition count wider than the guard language allows.
    fn wide_count(at: usize) -> GuardError {
        GuardError::unsupported("a repetition count wider than three digits", at)
    }

    /// A POSIX class inside a bracket expression, which the guard language leaves out.
    fn posix_class(at: usize) -> GuardError {
        GuardError::unsupported("a POSIX character class", at)
    }

    /// A shorthand class inside a bracket expression, which a guard writes out in full.
    fn shorthand_in_class(at: usize) -> GuardError {
        GuardError::unsupported("a shorthand class inside a character class", at)
    }
}

impl std::fmt::Display for GuardError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.detail())
    }
}

impl std::error::Error for GuardError {}

/// One automaton state. `next`, `first` and `second` are patched once the fragment that owns the
/// hole knows where it continues, which is why they start as [`HOLE`].
#[derive(Debug, Clone, Copy)]
pub(super) enum Inst {
    Byte { byte: u8, next: usize },
    Class { bits: [u64; 4], next: usize },
    Split { first: usize, second: usize },
    Match,
}

impl Inst {
    /// A byte edge whose destination is not known yet.
    fn byte(byte: u8) -> Inst {
        Inst::Byte { byte, next: HOLE }
    }

    /// A class edge whose destination is not known yet.
    fn class(bits: [u64; 4]) -> Inst {
        Inst::Class { bits, next: HOLE }
    }

    /// A two-way split, which consumes no input byte.
    fn split(first: usize, second: usize) -> Inst {
        Inst::Split { first, second }
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) enum Slot {
    Next,
    First,
    Second,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Exit {
    pub(super) at: usize,
    pub(super) slot: Slot,
}

pub(super) struct Fragment {
    pub(super) start: usize,
    pub(super) exits: Vec<Exit>,
}

/// Which constructs of the pattern language the guard used. A guard whose only constructs are
/// literals, alternation and bounded repetition denotes an explicit list of argument strings, and
/// that list is the only deterministic sanitiser this table vocabulary has.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Shape {
    pub(super) any_byte: bool,
    pub(super) class: bool,
    pub(super) unbounded: bool,
}

/// A node of the parsed pattern, before it becomes instructions.
#[derive(Debug)]
pub(super) enum Node {
    Byte(u8),
    Class([u64; 4]),
    Epsilon,
    Sequence(Vec<Node>),
    Alternation(Vec<Node>),
    Repeat {
        node: Box<Node>,
        min: u32,
        max: Option<u32>,
    },
}

/// A compiled parameter guard.
///
/// The text it came from is not kept: a rejection already names the transition that carried it, and a
/// second copy would be one more string to compare against the table it was read from.
#[derive(Debug, Clone)]
pub struct Guard {
    insts: Vec<Inst>,
    start: usize,
    shape: Shape,
}

impl Guard {
    /// Compile a guard, or refuse it before it can ever run.
    ///
    /// The order matters: the text limit is checked before a byte is read, the language before the
    /// automaton is built, the automaton size before it is simulated, and the empty-argument check
    /// last because it is the one question only the finished automaton can answer.
    pub fn compile(pattern: &str) -> Result<Guard, GuardError> {
        if pattern.len() > MAX_GUARD_BYTES {
            return Err(GuardError::too_long(pattern.len()));
        }
        let Parsed { node, shape } = parse::parse(pattern)?;
        let mut insts = Vec::new();
        let fragment = compile::node(&node, &mut insts)?;
        let start = fragment.start;
        let match_index = insts.len();
        insts.push(Inst::Match);
        patch(&mut insts, &fragment.exits, match_index);
        let guard = Guard {
            insts,
            start,
            shape,
        };
        if guard.run(b"") {
            return Err(GuardError::MatchesEmpty);
        }
        Ok(guard)
    }

    /// True when the guard denotes an explicit list of argument strings: literals, alternation and
    /// bounded repetition only, with no wildcard and no character class.
    ///
    /// This is the property the exfiltration check uses to recognise a deterministic sanitiser. It
    /// is a statement about the pattern's shape, not a promise that the list is a good one: the
    /// author wrote the values down, so nothing the worker produced can be one of them.
    pub fn is_literal_set(&self) -> bool {
        !self.shape.any_byte && !self.shape.class && !self.shape.unbounded
    }

    /// Match the whole argument, or refuse it for being too long.
    ///
    /// The length check comes first and covers the only unbounded input in this file, so the
    /// simulation never sees an argument longer than [`MAX_ARGUMENT_BYTES`](super::MAX_ARGUMENT_BYTES).
    pub fn matches(&self, argument: &str) -> Result<bool, GuardError> {
        if argument.len() > MAX_ARGUMENT_BYTES {
            return Err(GuardError::ArgumentTooLong {
                limit: MAX_ARGUMENT_BYTES,
                actual: argument.len(),
            });
        }
        Ok(self.run(argument.as_bytes()))
    }

    /// The simulation: one pass over the argument, each pass walking a state set that holds every
    /// automaton state at most once. `generation` is the visited mark, so a set is built in time
    /// proportional to the automaton rather than to the number of paths through it, which is what
    /// makes the worst case linear instead of exponential.
    fn run(&self, argument: &[u8]) -> bool {
        let mut current = Vec::with_capacity(self.insts.len());
        let mut upcoming = Vec::with_capacity(self.insts.len());
        let mut stack = Vec::with_capacity(self.insts.len());
        let mut marks = vec![0u32; self.insts.len()];
        let mut generation = 1u32;
        self.expand(Some(self.start), &mut current, &mut stack, &mut marks, generation);
        for byte in argument {
            generation += 1;
            upcoming.clear();
            for index in current.iter().copied() {
                let edge = self.step(index, *byte);
                self.expand(edge, &mut upcoming, &mut stack, &mut marks, generation);
            }
            std::mem::swap(&mut current, &mut upcoming);
            if current.is_empty() {
                return false;
            }
        }
        current
            .iter()
            .any(|index| matches!(self.insts[*index], Inst::Match))
    }

    /// The one instruction `index` may leave by when `byte` is the next input byte. A `Split` and a
    /// `Match` consume nothing, so they have no byte edge and answer `None`.
    fn step(&self, index: usize, byte: u8) -> Option<usize> {
        match self.insts[index] {
            Inst::Byte { byte: expected, next } if expected == byte => Some(next),
            Inst::Class { bits, next } if class_matches(&bits, byte) => Some(next),
            _ => None,
        }
    }

    /// The epsilon closure of one state, iterative so a guard with a long `|` chain cannot overflow
    /// the stack, and marked so a cycle of epsilon states terminates. A state with no edge for this
    /// byte extends nothing, which is why the entry is an `Option`: the caller decides whether an
    /// edge exists, and this absorbs the answer rather than making every caller repeat the test.
    fn expand(
        &self,
        start: Option<usize>,
        list: &mut Vec<usize>,
        stack: &mut Vec<usize>,
        marks: &mut [u32],
        generation: u32,
    ) {
        let Some(start) = start else {
            return;
        };
        stack.clear();
        stack.push(start);
        while let Some(index) = stack.pop() {
            if index == HOLE || marks[index] == generation {
                continue;
            }
            marks[index] = generation;
            let Inst::Split { first, second } = self.insts[index] else {
                list.push(index);
                continue;
            };
            stack.extend([first, second]);
        }
    }
}

fn class_matches(bits: &[u64; 4], byte: u8) -> bool {
    let word = usize::from(byte) / 64;
    let bit = usize::from(byte) % 64;
    bits[word] & (1u64 << bit) != 0
}

fn class_insert(bits: &mut [u64; 4], byte: u8) {
    let word = usize::from(byte) / 64;
    let bit = usize::from(byte) % 64;
    bits[word] |= 1u64 << bit;
}

fn class_negate(bits: &mut [u64; 4]) {
    for word in bits.iter_mut() {
        *word = !*word;
    }
}

fn patch(insts: &mut [Inst], exits: &[Exit], to: usize) {
    for exit in exits {
        match (&mut insts[exit.at], exit.slot) {
            (Inst::Byte { next, .. }, Slot::Next) => *next = to,
            (Inst::Class { next, .. }, Slot::Next) => *next = to,
            (Inst::Split { first, .. }, Slot::First) => *first = to,
            (Inst::Split { second, .. }, Slot::Second) => *second = to,
            (Inst::Match, _) => {}
            (inst, _) => {
                debug_assert!(false, "an exit patched into the wrong hole: {inst:?}");
            }
        }
    }
}

fn push_inst(insts: &mut Vec<Inst>, inst: Inst) -> Result<usize, GuardError> {
    if insts.len() >= MAX_GUARD_STATES {
        return Err(GuardError::too_complex(insts.len() + 1));
    }
    insts.push(inst);
    Ok(insts.len() - 1)
}
