//! Assembling instructions from a parsed guard.
//!
//! Each node contributes a fragment whose exits are still holes, and the parent patches those holes
//! once it knows where the fragment continues. The recursion is over the pattern rather than over
//! the argument, and the pattern is bounded by the text limit before any of this runs, so no guard
//! can nest deeper than [`MAX_GUARD_BYTES`](crate::verifier::MAX_GUARD_BYTES) allows.

use super::{patch, push_inst, Exit, Fragment, GuardError, Inst, Node, Slot, HOLE};

/// The fragment one node compiles to, with its exits still open.
pub(super) fn node(node: &Node, insts: &mut Vec<Inst>) -> Result<Fragment, GuardError> {
    match node {
        Node::Byte(byte) => single(insts, Inst::byte(*byte), Slot::Next),
        Node::Class(bits) => single(insts, Inst::class(*bits), Slot::Next),
        Node::Epsilon => epsilon(insts),
        Node::Sequence(nodes) => sequence(insts, nodes),
        Node::Alternation(nodes) => alternation(insts, nodes),
        Node::Repeat { node, min, max } => repeat(node, *min, *max, insts),
    }
}

/// One instruction with one open exit: a byte or a class, which consume one input byte.
fn single(insts: &mut Vec<Inst>, inst: Inst, slot: Slot) -> Result<Fragment, GuardError> {
    let at = push_inst(insts, inst)?;
    Ok(Fragment {
        start: at,
        exits: vec![Exit { at, slot }],
    })
}

/// The empty pattern: a split with both exits open, so it can be patched to anything.
fn epsilon(insts: &mut Vec<Inst>) -> Result<Fragment, GuardError> {
    let at = push_inst(insts, Inst::split(HOLE, HOLE))?;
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

/// Concatenation: each node's entry is patched into the previous fragment's exits.
fn sequence(insts: &mut Vec<Inst>, nodes: &[Node]) -> Result<Fragment, GuardError> {
    let mut nodes = nodes.iter();
    let Some(first) = nodes.next() else {
        return epsilon(insts);
    };
    let mut fragment = node(first, insts)?;
    for next in nodes {
        let right = node(next, insts)?;
        patch(insts, &fragment.exits, right.start);
        fragment = Fragment {
            start: fragment.start,
            exits: right.exits,
        };
    }
    Ok(fragment)
}

/// Alternation: one split per branch after the first, every exit left open.
fn alternation(insts: &mut Vec<Inst>, nodes: &[Node]) -> Result<Fragment, GuardError> {
    let mut nodes = nodes.iter();
    let Some(first) = nodes.next() else {
        return epsilon(insts);
    };
    let mut fragment = node(first, insts)?;
    for next in nodes {
        let right = node(next, insts)?;
        let at = push_inst(insts, Inst::split(fragment.start, right.start))?;
        let mut exits = fragment.exits;
        exits.extend(right.exits);
        fragment = Fragment { start: at, exits };
    }
    Ok(fragment)
}

/// A repetition: `min` mandatory copies, then the optional tail the ceiling allows.
fn repeat(
    node_ref: &Node,
    min: u32,
    max: Option<u32>,
    insts: &mut Vec<Inst>,
) -> Result<Fragment, GuardError> {
    let mandatory = chain(node_ref, min, insts)?;
    let tail = match max {
        None => Some(star(node_ref, insts)?),
        Some(limit) => optional(node_ref, min, limit, insts)?,
    };
    match attach(insts, mandatory, tail) {
        Some(fragment) => Ok(fragment),
        None => epsilon(insts),
    }
}

/// The mandatory copies of a repetition, each patched onto the one before it.
fn chain(
    node_ref: &Node,
    count: u32,
    insts: &mut Vec<Inst>,
) -> Result<Option<Fragment>, GuardError> {
    let mut mandatory: Option<Fragment> = None;
    for _ in 0..count {
        let copy = node(node_ref, insts)?;
        mandatory = Some(link(insts, mandatory, copy));
    }
    Ok(mandatory)
}

/// The bounded tail of `{m,n}`: one optional copy per step from `min` to `limit`.
fn optional(
    node_ref: &Node,
    min: u32,
    limit: u32,
    insts: &mut Vec<Inst>,
) -> Result<Option<Fragment>, GuardError> {
    let mut bounded: Option<Fragment> = None;
    for _ in min..limit {
        let copy = skippable(node_ref, insts)?;
        bounded = Some(link(insts, bounded, copy));
    }
    Ok(bounded)
}

/// One optional copy: a split that may skip it, with the skip left open.
fn skippable(node_ref: &Node, insts: &mut Vec<Inst>) -> Result<Fragment, GuardError> {
    let copy = node(node_ref, insts)?;
    let at = push_inst(insts, Inst::split(copy.start, HOLE))?;
    let mut exits = copy.exits;
    exits.push(Exit {
        at,
        slot: Slot::Second,
    });
    Ok(Fragment { start: at, exits })
}

/// `*`: the body loops back to its own split, whose second exit is the way out.
fn star(node_ref: &Node, insts: &mut Vec<Inst>) -> Result<Fragment, GuardError> {
    let body = node(node_ref, insts)?;
    let at = push_inst(insts, Inst::split(body.start, HOLE))?;
    patch(insts, &body.exits, at);
    Ok(Fragment {
        start: at,
        exits: vec![Exit {
            at,
            slot: Slot::Second,
        }],
    })
}

/// Put `tail` after `head`, patching the head's exits into it. With no head, the tail is the whole
/// fragment.
fn link(insts: &mut [Inst], head: Option<Fragment>, tail: Fragment) -> Fragment {
    let Some(head) = head else {
        return tail;
    };
    patch(insts, &head.exits, tail.start);
    Fragment {
        start: head.start,
        exits: tail.exits,
    }
}

/// The whole repetition: `None` only when there is nothing at all to attach, which is `{0,0}`.
fn attach(insts: &mut [Inst], head: Option<Fragment>, tail: Option<Fragment>) -> Option<Fragment> {
    match tail {
        Some(tail) => Some(link(insts, head, tail)),
        None => head,
    }
}
