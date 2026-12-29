# Ponytail scope pass — denials ledger

Run on the record after the EGM pass, before any code. Its verdict binds scope.

## Verdict

One new module, the decision path, one closed-enum variant, one class-table row, two test files. The slice is the
right size; one structure inside it should not exist.

## Cut

- **The held set.** The plan carried counts per session and guardrail *and* a set of held sessions, which is two
  structures that can disagree — exactly the failure the record spends claim 1 avoiding between the count and the
  chain. A session is held when any of its guardrail counts has reached `REPEATS_BEFORE_HOLD`; that is a query over
  the counts it already has, and `release` is the act of clearing them. One `BTreeMap<(String, Guardrail), u32>`,
  no second set, no drift. `release` still reports whether it restored anything, because it can tell a session
  that was held from one that was not before it clears.
- **An alarm type.** `src/shadow.rs` has `Alarm`; this does not need one. The escalation is visible in the chain as
  `DENIED:SESSION_HELD` or `LOGGED:SESSION_HELD`, and an `Alarm` nobody receives is a type with no reader.
- **An `ESCALATED:` outcome variant.** `Outcome::Logged(Deny::SessionHeld)` already renders the shadowed case, so
  the vocabulary does not grow by a word for a state the worker never sees.
- **A per-guardrail threshold or a configurable one.** One constant, one owner, and a ceiling entry saying it is
  unmeasured.
- **A `Vec` of firings.** Three fixed checks, and the per-decision benchmark in `tests/monitor.rs` exists to catch a
  per-decision allocation.

## Keep, against the lazy default

- **`Deny::SessionHeld` as a new enum member.** The alternative was reusing `TransitionDenied`, which would tell a
  worker its call was refused for a reason that is not true and would make a held session indistinguishable from a
  wrong pair in the chain. The enum is closed on purpose; adding a member is the designed way to say a new thing.
- **The two counting exclusions.** Cheap, and without them the ledger escalates on its own output or on a monitor
  fault, which makes the feature wrong rather than smaller.
- **`release` clearing the counts.** One line, and without it a release lasts one call.
- **The escalation's argued ceiling.** A guardrail whose job is to stop a session is exactly the one where "off"
  must be refused rather than defaulted to.

## Ceiling the record must keep

The hold is memory-only and the recipient is an operator reading the chain. Both are in the record with triggers;
this pass confirms no scaffolding for durability or delivery is worth writing now.

## Standing constraints this pass checked

- Nothing added reaches a plan, a table or a catalog: the ledger lives behind the monitor's existing lock and is
  keyed by values the monitor already holds.
- No new crate dependency; no `#[allow]`; no baseline edit; no renamed or deleted test.
- Every new branch has a test that fails when the branch is removed, including the two exclusions and the release.
