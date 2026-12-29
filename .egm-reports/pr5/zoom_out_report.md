# Stage 5 — Initial Zoom Out Review

Target: `.planning/2026-12-28-denials-ledger.md`. FeatureRange 1..End; there is no `## Implementation Plan`
heading, so DetailedRange is N/A and stage 9 was not entered.

## Problem framing

The problem is real and the record states it without inflating it: the monitor refuses a call and forgets it, so a
session that is refused for the same reason ten times looks exactly like a session refused once. Counting that,
and treating a repeated refusal as its own decision, is a small idea with a large consequence, because it is the
first thing in this codebase that answers "what did this session keep trying to do".

The framing is strongest where it refuses to add a fourth vocabulary: the escalation is a guardrail, so it goes
through the document that already carries guardrail modes, and the hold line reuses `Outcome::Logged` rather than
inventing an `ESCALATED:` word. That is the right instinct and it should be defended in the record against the
obvious alternative — a separate alarm type, which is what `src/shadow.rs` has and what this deliberately is not.

## Where the design is weaker

- **The record never says who receives an escalation.** `Alarm` in `src/shadow.rs` answers the same question with
  a value and no sink, and an earlier pass on this project asked "recipient, reversibility, blast radius" of it.
  This record answers reversibility (a release) and blast radius (one session) and leaves the recipient to the
  reader.
- **Two existing ledger-shaped objects are named, which is to its credit**, but the record does not say what
  happens to `Ledger` — it stays verifier-side and unwired, which is a fact the reader has to assemble from the
  Evidence section.
- **The threshold is honest about being unmeasured**, which is better than most policy numbers in this tree, but
  the record then makes it a `const` with no way to see what a deployment's real repetition looks like. A
  log-only escalation is exactly the instrument for measuring that, and the record does not say so — the two
  halves of claim 5 and the ceiling on `REPEAT_LIMIT` are the same argument, made in two places.

## No false compromise detected

The slice adds a hold, and a hold is a capability the monitor did not have: it can now stop a session that has
broken no rule yet. The record does not soften that — it caps the escalation at `LogOnly` at most, which is the
smaller relaxation, and it names the reversibility.
