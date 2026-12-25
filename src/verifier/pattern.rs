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

use super::{MAX_ARGUMENT_BYTES, MAX_GUARD_BYTES, MAX_GUARD_STATES, MAX_REPEAT};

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
enum Inst {
    Byte { byte: u8, next: usize },
    Class { bits: [u64; 4], next: usize },
    Split { first: usize, second: usize },
    Match,
}

#[derive(Debug, Clone, Copy)]
enum Slot {
    Next,
    First,
    Second,
}

#[derive(Debug, Clone, Copy)]
struct Exit {
    at: usize,
    slot: Slot,
}

struct Fragment {
    start: usize,
    exits: Vec<Exit>,
}

/// Which constructs of the pattern language the guard used. A guard whose only constructs are
/// literals, alternation and bounded repetition denotes an explicit list of argument strings, and
/// that list is the only deterministic sanitiser this table vocabulary has.
#[derive(Debug, Clone, Copy, Default)]
struct Shape {
    any_byte: bool,
    class: bool,
    unbounded: bool,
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
            return Err(GuardError::TooLong {
                limit: MAX_GUARD_BYTES,
                actual: pattern.len(),
            });
        }
        // `^` may open the pattern and `$` may close it, and nowhere else: a guard is matched
        // against the whole argument, so an anchor in the middle would be a claim nothing checks.
        let body = pattern.strip_prefix('^').unwrap_or(pattern);
        let leading = pattern.len() - body.len();
        let body = body.strip_suffix('$').unwrap_or(body);
        let mut parser = Parser {
            pattern: body.as_bytes(),
            position: 0,
            shape: Shape::default(),
        };
        let node = parser.parse_alternation()?;
        if parser.position != parser.pattern.len() {
            const ANCHOR: &str = "an anchor outside the start or the end of the guard";
            return Err(match parser.peek() {
                Some(b'$') => GuardError::Unsupported {
                    construct: ANCHOR,
                    at: parser.position + leading,
                },
                _ => GuardError::Unbalanced {
                    at: parser.position,
                },
            });
        }
        let mut insts = Vec::new();
        let fragment = compile_node(&node, &mut insts)?;
        let start = fragment.start;
        let match_index = insts.len();
        insts.push(Inst::Match);
        patch(&mut insts, &fragment.exits, match_index);
        let guard = Guard {
            insts,
            start,
            shape: parser.shape,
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
        self.add(self.start, &mut current, &mut stack, &mut marks, generation);
        for byte in argument {
            generation += 1;
            upcoming.clear();
            for index in current.iter().copied() {
                let target = match self.insts[index] {
                    Inst::Byte { byte: expected, next } if expected == *byte => Some(next),
                    Inst::Class { bits, next } if class_matches(&bits, *byte) => Some(next),
                    _ => None,
                };
                if let Some(target) = target {
                    self.add(target, &mut upcoming, &mut stack, &mut marks, generation);
                }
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

    /// The epsilon closure of one state, iterative so a guard with a long `|` chain cannot overflow
    /// the stack, and marked so a cycle of epsilon states terminates.
    fn add(
        &self,
        start: usize,
        list: &mut Vec<usize>,
        stack: &mut Vec<usize>,
        marks: &mut [u32],
        generation: u32,
    ) {
        stack.clear();
        stack.push(start);
        while let Some(index) = stack.pop() {
            if index == HOLE || marks[index] == generation {
                continue;
            }
            marks[index] = generation;
            match self.insts[index] {
                Inst::Split { first, second } => {
                    stack.push(first);
                    stack.push(second);
                }
                Inst::Byte { .. } | Inst::Class { .. } | Inst::Match => list.push(index),
            }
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
        return Err(GuardError::TooComplex {
            limit: MAX_GUARD_STATES,
            actual: insts.len() + 1,
        });
    }
    insts.push(inst);
    Ok(insts.len() - 1)
}

/// Compile one node of the parsed pattern, returning the fragment whose exits are still holes.
fn compile_node(node: &Node, insts: &mut Vec<Inst>) -> Result<Fragment, GuardError> {
    match node {
        Node::Byte(byte) => {
            let at = push_inst(
                insts,
                Inst::Byte {
                    byte: *byte,
                    next: HOLE,
                },
            )?;
            Ok(Fragment {
                start: at,
                exits: vec![Exit {
                    at,
                    slot: Slot::Next,
                }],
            })
        }
        Node::Class(bits) => {
            let at = push_inst(
                insts,
                Inst::Class {
                    bits: *bits,
                    next: HOLE,
                },
            )?;
            Ok(Fragment {
                start: at,
                exits: vec![Exit {
                    at,
                    slot: Slot::Next,
                }],
            })
        }
        Node::Epsilon => {
            let at = push_inst(
                insts,
                Inst::Split {
                    first: HOLE,
                    second: HOLE,
                },
            )?;
            Ok(Fragment {
                start: at,
                exits: vec![
                    Exit {
                        at,
                        slot: Slot::First,
                    },
                    Exit {
                        at,
                        slot: Slot::Second,
                    },
                ],
            })
        }
        Node::Sequence(nodes) => {
            let mut nodes = nodes.iter();
            let Some(first) = nodes.next() else {
                return compile_node(&Node::Epsilon, insts);
            };
            let mut fragment = compile_node(first, insts)?;
            for node in nodes {
                let next = compile_node(node, insts)?;
                patch(insts, &fragment.exits, next.start);
                fragment = Fragment {
                    start: fragment.start,
                    exits: next.exits,
                };
            }
            Ok(fragment)
        }
        Node::Alternation(nodes) => {
            let mut nodes = nodes.iter();
            let Some(first) = nodes.next() else {
                return compile_node(&Node::Epsilon, insts);
            };
            let mut fragment = compile_node(first, insts)?;
            for node in nodes {
                let right = compile_node(node, insts)?;
                let at = push_inst(
                    insts,
                    Inst::Split {
                        first: fragment.start,
                        second: right.start,
                    },
                )?;
                let mut exits = fragment.exits;
                exits.extend(right.exits);
                fragment = Fragment { start: at, exits };
            }
            Ok(fragment)
        }
        Node::Repeat { node, min, max } => compile_repeat(node, *min, *max, insts),
    }
}

fn compile_repeat(
    node: &Node,
    min: u32,
    max: Option<u32>,
    insts: &mut Vec<Inst>,
) -> Result<Fragment, GuardError> {
    let mut mandatory: Option<Fragment> = None;
    for _ in 0..min {
        let copy = compile_node(node, insts)?;
        mandatory = Some(match mandatory {
            Some(previous) => {
                patch(insts, &previous.exits, copy.start);
                Fragment {
                    start: previous.start,
                    exits: copy.exits,
                }
            }
            None => copy,
        });
    }
    let tail = match max {
        None => Some(compile_star(node, insts)?),
        Some(limit) => {
            let mut optional: Option<Fragment> = None;
            for _ in min..limit {
                let copy = compile_node(node, insts)?;
                let at = push_inst(
                    insts,
                    Inst::Split {
                        first: copy.start,
                        second: HOLE,
                    },
                )?;
                let mut exits = copy.exits;
                exits.push(Exit {
                    at,
                    slot: Slot::Second,
                });
                optional = Some(match optional {
                    Some(previous) => {
                        patch(insts, &previous.exits, at);
                        Fragment {
                            start: previous.start,
                            exits,
                        }
                    }
                    None => Fragment { start: at, exits },
                });
            }
            optional
        }
    };
    match (mandatory, tail) {
        (Some(head), Some(tail)) => {
            patch(insts, &head.exits, tail.start);
            Ok(Fragment {
                start: head.start,
                exits: tail.exits,
            })
        }
        (Some(head), None) => Ok(head),
        (None, Some(tail)) => Ok(tail),
        (None, None) => compile_node(&Node::Epsilon, insts),
    }
}

fn compile_star(node: &Node, insts: &mut Vec<Inst>) -> Result<Fragment, GuardError> {
    let body = compile_node(node, insts)?;
    let at = push_inst(
        insts,
        Inst::Split {
            first: body.start,
            second: HOLE,
        },
    )?;
    patch(insts, &body.exits, at);
    Ok(Fragment {
        start: at,
        exits: vec![Exit {
            at,
            slot: Slot::Second,
        }],
    })
}

#[derive(Debug)]
enum Node {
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

struct Parser<'a> {
    pattern: &'a [u8],
    position: usize,
    shape: Shape,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.pattern.get(self.position).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let byte = self.peek();
        if byte.is_some() {
            self.position += 1;
        }
        byte
    }

    fn parse_alternation(&mut self) -> Result<Node, GuardError> {
        let mut branches = vec![self.parse_sequence()?];
        while self.peek() == Some(b'|') {
            self.position += 1;
            branches.push(self.parse_sequence()?);
        }
        Ok(match branches.len() {
            1 => branches.remove(0),
            _ => Node::Alternation(branches),
        })
    }

    fn parse_sequence(&mut self) -> Result<Node, GuardError> {
        let mut items = Vec::new();
        while let Some(byte) = self.peek() {
            if byte == b'|' || byte == b')' || byte == b'$' {
                break;
            }
            items.push(self.parse_repeat()?);
        }
        Ok(match items.len() {
            0 => Node::Epsilon,
            1 => items.remove(0),
            _ => Node::Sequence(items),
        })
    }

    fn parse_repeat(&mut self) -> Result<Node, GuardError> {
        let atom = self.parse_atom()?;
        let Some(byte) = self.peek() else {
            return Ok(atom);
        };
        let (min, max) = match byte {
            b'*' => {
                self.position += 1;
                (0, None)
            }
            b'+' => {
                self.position += 1;
                (1, None)
            }
            b'?' => {
                self.position += 1;
                (0, Some(1))
            }
            b'{' => self.parse_bounds()?,
            _ => return Ok(atom),
        };
        if matches!(self.peek(), Some(b'*' | b'+' | b'?' | b'{')) {
            return Err(GuardError::Unsupported {
                construct: "a quantifier applied to a quantifier",
                at: self.position,
            });
        }
        if max.is_none() {
            self.shape.unbounded = true;
        }
        Ok(Node::Repeat {
            node: Box::new(atom),
            min,
            max,
        })
    }

    fn parse_bounds(&mut self) -> Result<(u32, Option<u32>), GuardError> {
        let open = self.position;
        self.position += 1;
        let min = self.parse_count(open)?;
        let max = match self.bump() {
            Some(b'}') => Some(min),
            Some(b',') => match self.peek() {
                Some(b'}') => {
                    self.position += 1;
                    None
                }
                _ => {
                    let max = self.parse_count(open)?;
                    if self.bump() != Some(b'}') {
                        return Err(GuardError::Unbalanced { at: open });
                    }
                    Some(max)
                }
            },
            _ => return Err(GuardError::Unbalanced { at: open }),
        };
        if let Some(max) = max {
            if max < min {
                return Err(GuardError::Unsupported {
                    construct: "an inverted repetition range",
                    at: open,
                });
            }
        }
        if min > MAX_REPEAT || max.is_some_and(|max| max > MAX_REPEAT) {
            return Err(GuardError::Unsupported {
                construct: "a repetition count above the guard limit",
                at: open,
            });
        }
        Ok((min, max))
    }

    fn parse_count(&mut self, open: usize) -> Result<u32, GuardError> {
        let mut digits = 0usize;
        let mut value: u32 = 0;
        while let Some(byte) = self.peek() {
            if !byte.is_ascii_digit() {
                break;
            }
            self.position += 1;
            digits += 1;
            if digits > 3 {
                return Err(GuardError::Unsupported {
                    construct: "a repetition count wider than three digits",
                    at: open,
                });
            }
            value = value * 10 + u32::from(byte - b'0');
        }
        if digits == 0 {
            return Err(GuardError::Unbalanced { at: open });
        }
        Ok(value)
    }

    fn parse_atom(&mut self) -> Result<Node, GuardError> {
        let at = self.position;
        let Some(byte) = self.bump() else {
            return Err(GuardError::Unbalanced { at });
        };
        match byte {
            b'(' => {
                let inner = self.parse_alternation()?;
                if self.bump() != Some(b')') {
                    return Err(GuardError::Unbalanced { at });
                }
                Ok(inner)
            }
            b'[' => self.parse_class(at),
            b'.' => {
                self.shape.any_byte = true;
                Ok(Node::Class([u64::MAX; 4]))
            }
            b')' | b']' | b'}' => Err(GuardError::Unbalanced { at }),
            b'*' | b'+' | b'?' | b'{' => Err(GuardError::Unsupported {
                construct: "a quantifier with no atom to apply to",
                at,
            }),
            b'$' => Err(GuardError::Unsupported {
                construct: "an anchor before the end of the guard",
                at,
            }),
            b'\\' => self.parse_escape(at),
            byte if (b' '..=b'~').contains(&byte) => Ok(Node::Byte(byte)),
            _ => Err(GuardError::Unsupported {
                construct: "a non-printable or non-ASCII literal byte",
                at,
            }),
        }
    }

    fn parse_escape(&mut self, at: usize) -> Result<Node, GuardError> {
        let Some(byte) = self.bump() else {
            return Err(GuardError::Unbalanced { at });
        };
        match byte {
            b'.' | b'^' | b'$' | b'?' | b'*' | b'+' | b'(' | b')' | b'[' | b']' | b'{' | b'}'
            | b'|' | b'\\' | b'-' => Ok(Node::Byte(byte)),
            b'd' | b'D' | b'w' | b'W' | b's' | b'S' => Err(GuardError::Unsupported {
                construct: "a shorthand character class",
                at,
            }),
            b'b' | b'B' | b'A' | b'z' | b'Z' | b'<' | b'>' => Err(GuardError::Unsupported {
                construct: "a boundary or lookaround assertion",
                at,
            }),
            b'1'..=b'9' => Err(GuardError::Unsupported {
                construct: "a backreference",
                at,
            }),
            _ => Err(GuardError::Unsupported {
                construct: "an escape outside the guard language",
                at,
            }),
        }
    }

    fn parse_class(&mut self, open: usize) -> Result<Node, GuardError> {
        self.shape.class = true;
        let negated = self.peek() == Some(b'^');
        if negated {
            self.position += 1;
        }
        let mut bits = [0u64; 4];
        let mut counted = 0usize;
        loop {
            let Some(byte) = self.peek() else {
                return Err(GuardError::Unbalanced { at: open });
            };
            if byte == b']' {
                self.position += 1;
                break;
            }
            if byte == b'[' && self.pattern.get(self.position + 1) == Some(&b':') {
                return Err(GuardError::Unsupported {
                    construct: "a POSIX character class",
                    at: self.position,
                });
            }
            let start = self.parse_class_byte(open)?;
            counted += 1;
            if self.peek() == Some(b'-') && self.pattern.get(self.position + 1) != Some(&b']') {
                self.position += 1;
                let end = self.parse_class_byte(open)?;
                if end < start {
                    return Err(GuardError::Unsupported {
                        construct: "an inverted character range",
                        at: self.position,
                    });
                }
                for byte in start..=end {
                    class_insert(&mut bits, byte);
                }
                continue;
            }
            class_insert(&mut bits, start);
        }
        if counted == 0 {
            return Err(GuardError::Unsupported {
                construct: "an empty character class",
                at: open,
            });
        }
        if negated {
            class_negate(&mut bits);
        }
        Ok(Node::Class(bits))
    }

    fn parse_class_byte(&mut self, open: usize) -> Result<u8, GuardError> {
        let at = self.position;
        let Some(byte) = self.bump() else {
            return Err(GuardError::Unbalanced { at: open });
        };
        if byte == b'\\' {
            let Some(escaped) = self.bump() else {
                return Err(GuardError::Unbalanced { at: open });
            };
            if escaped.is_ascii_alphanumeric() {
                return Err(GuardError::Unsupported {
                    construct: "a shorthand class inside a character class",
                    at,
                });
            }
            return Ok(escaped);
        }
        if !byte.is_ascii() || byte <= b' ' || byte >= 0x7f {
            return Err(GuardError::Unsupported {
                construct: "a non-printable or non-ASCII literal byte",
                at,
            });
        }
        Ok(byte)
    }
}
