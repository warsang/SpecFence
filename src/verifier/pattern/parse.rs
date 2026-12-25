//! The guard language, read one byte at a time: pattern text in, a [`Node`] tree and the [`Shape`]
//! the pattern used out.
//!
//! Nothing here builds an automaton. Every construct the language excludes is refused at the byte
//! that carried it, so the offset in a [`GuardError`] points at the pattern rather than at a
//! compiled form the author never wrote.

use super::{class_insert, class_negate, GuardError, Node, Shape};
use crate::verifier::MAX_REPEAT;

/// A parsed guard: the tree the compiler walks, and the constructs the pattern used.
pub(super) struct Parsed {
    pub(super) node: Node,
    pub(super) shape: Shape,
}

/// Parse `pattern`, refusing anything the guard language does not contain.
pub(super) fn parse(pattern: &str) -> Result<Parsed, GuardError> {
    // `^` may open the pattern and `$` may close it, and nowhere else: a guard is matched against
    // the whole argument, so an anchor in the middle would be a claim nothing checks.
    let body = pattern.strip_prefix('^').unwrap_or(pattern);
    let leading = pattern.len() - body.len();
    let body = body.strip_suffix('$').unwrap_or(body);
    let mut parser = Parser {
        pattern: body.as_bytes(),
        position: 0,
        shape: Shape::default(),
    };
    let node = parser.parse_alternation()?;
    parser.finish(leading)?;
    Ok(Parsed {
        node,
        shape: parser.shape,
    })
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

    /// Refuse anything left over, which can only be an anchor written where it does nothing.
    fn finish(&self, leading: usize) -> Result<(), GuardError> {
        if self.position == self.pattern.len() {
            return Ok(());
        }
        const ANCHOR: &str = "an anchor outside the start or the end of the guard";
        Err(match self.peek() {
            Some(b'$') => GuardError::unsupported(ANCHOR, self.position + leading),
            _ => GuardError::unbalanced(self.position),
        })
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
            return Err(GuardError::unsupported(
                "a quantifier applied to a quantifier",
                self.position,
            ));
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
        let max = self.parse_max(open, min)?;
        check_bounds(open, min, max)?;
        Ok((min, max))
    }

    /// The ceiling of a repetition: `None` for `{m,}` and `Some(m)` for `{m}`.
    fn parse_max(&mut self, open: usize, min: u32) -> Result<Option<u32>, GuardError> {
        match self.bump() {
            Some(b'}') => Ok(Some(min)),
            Some(b',') => self.parse_open_max(open),
            _ => Err(GuardError::unbalanced(open)),
        }
    }

    /// The `n` of `{m,n}`, or `None` when the comma runs straight into the closing brace.
    fn parse_open_max(&mut self, open: usize) -> Result<Option<u32>, GuardError> {
        if self.peek() == Some(b'}') {
            self.position += 1;
            return Ok(None);
        }
        let max = self.parse_count(open)?;
        if self.bump() != Some(b'}') {
            return Err(GuardError::unbalanced(open));
        }
        Ok(Some(max))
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
                return Err(GuardError::wide_count(open));
            }
            value = value * 10 + u32::from(byte - b'0');
        }
        if digits == 0 {
            return Err(GuardError::unbalanced(open));
        }
        Ok(value)
    }

    fn parse_atom(&mut self) -> Result<Node, GuardError> {
        let at = self.position;
        let Some(byte) = self.bump() else {
            return Err(GuardError::unbalanced(at));
        };
        match byte {
            b'(' => self.parse_group(at),
            b'[' => self.parse_class(at),
            b'.' => self.parse_any_byte(),
            b')' | b']' | b'}' => Err(GuardError::unbalanced(at)),
            b'*' | b'+' | b'?' | b'{' => Err(GuardError::unsupported(
                "a quantifier with no atom to apply to",
                at,
            )),
            b'$' => Err(GuardError::unsupported(
                "an anchor before the end of the guard",
                at,
            )),
            b'\\' => self.parse_escape(at),
            byte if (b' '..=b'~').contains(&byte) => Ok(Node::Byte(byte)),
            _ => Err(GuardError::unsupported(
                "a non-printable or non-ASCII literal byte",
                at,
            )),
        }
    }

    /// A group: the branch inside it, with the closing parenthesis consumed.
    fn parse_group(&mut self, at: usize) -> Result<Node, GuardError> {
        let inner = self.parse_alternation()?;
        if self.bump() != Some(b')') {
            return Err(GuardError::unbalanced(at));
        }
        Ok(inner)
    }

    /// `.`, which is every one of the 256 bytes.
    fn parse_any_byte(&mut self) -> Result<Node, GuardError> {
        self.shape.any_byte = true;
        Ok(Node::Class([u64::MAX; 4]))
    }

    fn parse_escape(&mut self, at: usize) -> Result<Node, GuardError> {
        let Some(byte) = self.bump() else {
            return Err(GuardError::unbalanced(at));
        };
        match byte {
            b'.' | b'^' | b'$' | b'?' | b'*' | b'+' | b'(' | b')' | b'[' | b']' | b'{' | b'}'
            | b'|' | b'\\' | b'-' => Ok(Node::Byte(byte)),
            b'd' | b'D' | b'w' | b'W' | b's' | b'S' => Err(GuardError::unsupported(
                "a shorthand character class",
                at,
            )),
            b'b' | b'B' | b'A' | b'z' | b'Z' | b'<' | b'>' => Err(GuardError::unsupported(
                "a boundary or lookaround assertion",
                at,
            )),
            b'1'..=b'9' => Err(GuardError::unsupported("a backreference", at)),
            _ => Err(GuardError::unsupported(
                "an escape outside the guard language",
                at,
            )),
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
                return Err(GuardError::unbalanced(open));
            };
            if byte == b']' {
                self.position += 1;
                break;
            }
            if byte == b'[' && self.pattern.get(self.position + 1) == Some(&b':') {
                return Err(GuardError::posix_class(self.position));
            }
            let start = self.parse_class_byte(open)?;
            counted += 1;
            if self.peek() == Some(b'-') && self.pattern.get(self.position + 1) != Some(&b']') {
                self.parse_range(&mut bits, start, open)?;
                continue;
            }
            class_insert(&mut bits, start);
        }
        if counted == 0 {
            return Err(GuardError::unsupported("an empty character class", open));
        }
        if negated {
            class_negate(&mut bits);
        }
        Ok(Node::Class(bits))
    }

    /// One `a-z` inside a class: the dash is already seen, this reads the end and fills the bits.
    fn parse_range(
        &mut self,
        bits: &mut [u64; 4],
        start: u8,
        open: usize,
    ) -> Result<(), GuardError> {
        self.position += 1;
        let end = self.parse_class_byte(open)?;
        if end < start {
            return Err(GuardError::unsupported(
                "an inverted character range",
                self.position,
            ));
        }
        for byte in start..=end {
            class_insert(bits, byte);
        }
        Ok(())
    }

    fn parse_class_byte(&mut self, open: usize) -> Result<u8, GuardError> {
        let at = self.position;
        let Some(byte) = self.bump() else {
            return Err(GuardError::unbalanced(open));
        };
        if byte == b'\\' {
            let Some(escaped) = self.bump() else {
                return Err(GuardError::unbalanced(open));
            };
            if escaped.is_ascii_alphanumeric() {
                return Err(GuardError::shorthand_in_class(at));
            }
            return Ok(escaped);
        }
        if !byte.is_ascii() || byte <= b' ' || byte >= 0x7f {
            return Err(GuardError::unsupported(
                "a non-printable or non-ASCII literal byte",
                at,
            ));
        }
        Ok(byte)
    }
}

/// Refuse a range that cannot mean what it says, and one that would expand further than a guard may.
fn check_bounds(open: usize, min: u32, max: Option<u32>) -> Result<(), GuardError> {
    if max.is_some_and(|max| max < min) {
        return Err(GuardError::unsupported("an inverted repetition range", open));
    }
    if min > MAX_REPEAT || max.is_some_and(|max| max > MAX_REPEAT) {
        return Err(GuardError::unsupported(
            "a repetition count above the guard limit",
            open,
        ));
    }
    Ok(())
}
