//! The bounded reader: a JSON tree that keeps repeated keys and stops at a depth bound.
//!
//! `serde_json::Value` is not usable here. It keeps the last value of a repeated key, so a plan writing
//! `"tool"` twice would have one of the two obeyed without a word, and its recursive descent reaches a
//! depth an attacker chooses. This module reads the same bytes through the same tokenizer — the escapes,
//! the numbers and the syntax errors are `serde_json`'s — into a tree that keeps every pair, and refuses
//! a container past [`MAX_PLAN_DEPTH`] before descending into it.

use super::{PlanError, MAX_PLAN_DEPTH};
use serde::de::{DeserializeSeed, MapAccess, SeqAccess, Visitor};
use serde::Deserializer;
use serde_json::Number;
use std::collections::HashSet;
use std::fmt;

/// A JSON value as it arrived, with repeated keys still visible. The walk in `Fields` is what refuses a
/// repetition, by name, so a plan cannot write a field twice and have one of the two obeyed in silence.
pub(super) enum Node {
    Null,
    Bool(bool),
    Number(Number),
    String(String),
    Array(Vec<Node>),
    Object(Vec<(String, Node)>),
}

/// The marker a nesting refusal travels back as. `serde` errors carry a message and no data, so the
/// scan's own refusal is recognised by this constant rather than by text a document supplied.
const TOO_DEEP: &str = "specfence.plan.too-deep";

fn too_deep<E: serde::de::Error>() -> E {
    E::custom(TOO_DEEP)
}

/// One value at the number of containers that enclose it.
struct NodeSeed {
    depth: u32,
}

impl<'de> DeserializeSeed<'de> for NodeSeed {
    type Value = Node;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Node, D::Error> {
        deserializer.deserialize_any(NodeVisitor { depth: self.depth })
    }
}

struct NodeVisitor {
    depth: u32,
}

impl<'de> Visitor<'de> for NodeVisitor {
    type Value = Node;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON value")
    }

    fn visit_unit<E: serde::de::Error>(self) -> Result<Node, E> {
        Ok(Node::Null)
    }

    fn visit_bool<E: serde::de::Error>(self, value: bool) -> Result<Node, E> {
        Ok(Node::Bool(value))
    }

    fn visit_i64<E: serde::de::Error>(self, value: i64) -> Result<Node, E> {
        Ok(Node::Number(Number::from(value)))
    }

    fn visit_u64<E: serde::de::Error>(self, value: u64) -> Result<Node, E> {
        Ok(Node::Number(Number::from(value)))
    }

    fn visit_f64<E: serde::de::Error>(self, value: f64) -> Result<Node, E> {
        match Number::from_f64(value) {
            Some(number) => Ok(Node::Number(number)),
            None => Err(E::custom("a number outside the range JSON names")),
        }
    }

    fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<Node, E> {
        Ok(Node::String(value.to_string()))
    }

    fn visit_string<E: serde::de::Error>(self, value: String) -> Result<Node, E> {
        Ok(Node::String(value))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> Result<Node, A::Error> {
        let depth = enter(self.depth)?;
        // Grown from the bytes that arrived; `size_hint` is a claim the document makes and is not read.
        let mut items = Vec::new();
        while let Some(item) = sequence.next_element_seed(NodeSeed { depth })? {
            items.push(item);
        }
        Ok(Node::Array(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Node, A::Error> {
        let depth = enter(self.depth)?;
        let mut pairs = Vec::new();
        while let Some(key) = map.next_key::<String>()? {
            pairs.push((key, map.next_value_seed(NodeSeed { depth })?));
        }
        Ok(Node::Object(pairs))
    }
}

/// The depth the children of this value sit at, or a refusal before the descent begins.
fn enter<E: serde::de::Error>(depth: u32) -> Result<u32, E> {
    let next = depth.saturating_add(1);
    if next > MAX_PLAN_DEPTH {
        return Err(too_deep());
    }
    Ok(next)
}

pub(super) fn scan(input: &str) -> Result<Node, PlanError> {
    let mut deserializer = serde_json::Deserializer::from_str(input);
    let node = NodeSeed { depth: 0 }
        .deserialize(&mut deserializer)
        .map_err(scan_error)?;
    deserializer.end().map_err(scan_error)?;
    Ok(node)
}

fn scan_error(error: serde_json::Error) -> PlanError {
    if error.to_string().starts_with(TOO_DEEP) {
        return PlanError::TooDeep {
            limit: MAX_PLAN_DEPTH,
        };
    }
    PlanError::Malformed
}

/// The fields of one object, once every key is known to be named once and to be one the schema names.
pub(super) struct Fields {
    pairs: Vec<(String, Node)>,
}

impl Fields {
    pub(super) fn take(node: Node, allowed: &[&str]) -> Result<Fields, PlanError> {
        let Node::Object(pairs) = node else {
            return Err(PlanError::Malformed);
        };
        check_keys(&pairs, allowed)?;
        Ok(Fields { pairs })
    }

    fn value(&mut self, field: &'static str) -> Result<Node, PlanError> {
        match self.pairs.iter().position(|(key, _)| key.as_str() == field) {
            Some(index) => Ok(self.pairs.swap_remove(index).1),
            None => Err(PlanError::MissingField { field }),
        }
    }

    pub(super) fn string(&mut self, field: &'static str) -> Result<String, PlanError> {
        match self.value(field)? {
            Node::String(value) => Ok(value),
            _ => Err(PlanError::WrongType { field }),
        }
    }

    pub(super) fn boolean(&mut self, field: &'static str) -> Result<bool, PlanError> {
        match self.value(field)? {
            Node::Bool(value) => Ok(value),
            _ => Err(PlanError::WrongType { field }),
        }
    }

    pub(super) fn unsigned(&mut self, field: &'static str) -> Result<u64, PlanError> {
        match self.value(field)? {
            Node::Number(number) => number.as_u64().ok_or(PlanError::WrongType { field }),
            _ => Err(PlanError::WrongType { field }),
        }
    }

    pub(super) fn array(&mut self, field: &'static str) -> Result<Vec<Node>, PlanError> {
        match self.value(field)? {
            Node::Array(items) => Ok(items),
            _ => Err(PlanError::WrongType { field }),
        }
    }
}

fn check_keys(pairs: &[(String, Node)], allowed: &[&str]) -> Result<(), PlanError> {
    let mut seen: HashSet<&str> = HashSet::with_capacity(pairs.len());
    for (key, _) in pairs {
        if !seen.insert(key.as_str()) {
            return Err(PlanError::DuplicateKey { field: key.clone() });
        }
        if !allowed.contains(&key.as_str()) {
            return Err(PlanError::UnknownField(key.clone()));
        }
    }
    Ok(())
}
