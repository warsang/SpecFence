# Stage 7 — Critic Review (design, structural, style)

## egm-design (feature-spec-standard)

**D1 🔴 Claim 6 can hand a worker the code of a guardrail the deployment shadowed.** Claim 6 says the denial is
"the first firing guardrail in declared order". Under the mode table a decision can fire `StateTimeout` (relaxed to
`log-only`) and `BudgetExhausted` (enforced); strictest-wins denies, and the declared order then picks
`StateTimeout`, whose mode is `log-only`. The worker is refused for a reason the document says is not enforced,
which is the exact confusion #43 refused to allow between `DENIED:` and `LOGGED:`. *Citation:* `## Claim` claim 6
and claim 5; `.planning/2026-12-27-guardrail-rollout-modes.md` claim 6.

**D2 🔴 The ledger can escalate on its own hold line and on a monitor fault.** Claim 1 says the count is
incremented on "exactly those outcome kinds" that write `DENIED:`, and the hold is written as `DENIED:SESSION_HELD`
— so holding a session increments the count for `RepeatedBypass`, and the path that answers `poisoned()` writes
`DENIED:INTERNAL_DENY`, which would count a monitor bug as session behaviour. Neither is what "this session keeps
trying" means. *Citation:* `## Claim` claim 1 and claim 5; `src/monitor.rs:564`.

**D3 🟡 The record never names who receives an escalation.** `src/shadow.rs` answers the same question with an
`Alarm` value and no sink, and an earlier pass asked recipient / reversibility / blast radius of it. This records
two of the three. *Citation:* `## Claim` claim 2; `## Closing`.

## egm-structural (feature-spec-standard)

**S1 🟡 Claim 3's "before anything else" is not implementable and should not be claimed.** The ledger is keyed by
session id, and the monitor only learns the session after it has resolved the token digest. The hold check
therefore lands after the token and before the state and tool are read, which is the property that matters — a
held session cannot learn the table by varying what it names. *Citation:* `## Claim` claim 3; `src/monitor.rs:326`.

**S2 🟡 Release does not say what it does to the count.** After a release the count is at or past the threshold, so
the session's next denial holds it again with no intermediate state. An operator release that lasts one call is not
a release. *Citation:* `## Claim` claim 4.

**S3 🟡 The three-firing array is a number in prose and not in the type.** The record justifies three in a ceiling
entry; the array bound should be stated where claim 6 lives, with the reason it is not a `Vec` —
`tests/monitor.rs` measures per-decision cost, and an allocation per decision is the thing that measurement exists
to catch. *Citation:* `## Claim` claim 6; `## Ceiling and trigger` fifth shortcut.

## egm-style

**Y1 🟢 `REPEAT_LIMIT` is named like a policy knob without a unit.** The tree's other bounds read `MAX_TOTAL_CALLS`
and `MAX_ARGUMENT_BYTES`. `REPEATS_BEFORE_HOLD` says what is counted, and a test that reads the constant rather
than the number keeps the boundary written once.

**Y2 🟢 Claim 2 carries two ideas** — the count reaching the threshold, and the crossing happening once. The second
is the one a test can accidentally miss, since a second hold is invisible unless the test asks for it.

## What the critic did not find

No unbounded scope: the slice touches one new module, the decision path, the closed enum and the class table. No
false compromise: the escalation is capped rather than free, and the hold is reversible. No claim resting on an
issue number that does not exist — #44, #45, #46 and #47 are open, and #43 is merged.
