# EGM review — SpecFence denials ledger, first pass

Target: `.planning/2026-12-28-denials-ledger.md`. FeatureRange 1..End; no `## Implementation Plan` heading, so
DetailedRange is N/A and stage 9 was not entered.

Preset: consolidated report, stages 5 to 8 without checkpoints. Stage reports: `zoom_out_report.md`,
`comprehension_report.md`, `critic_report.md`, `intermediate_zoom_out_report.md`.

## What this pass is and is not

**Not a Goldfish review.** One reviewer, in the same context that drafted the record, applying the four stage
lenses in sequence:

- The vendored copy at `.agents/skills/egm-review/SKILL.md` is the protocol and one synthesizer; every reviewer
  persona, `resources/execution_instructions.md`, the document standards and `skills/egm-review-loop/` are absent.
- No EGM plugin is installed and no subagent tool exists in this session, so the protocol's own rule applies: a
  review in the same context as the work is not a Goldfish review, and the remedy is the human-installed plugin at
  https://egm.dev/install, which an agent must not fetch and this pass did not.

This pass ran before the code, over Claim and Evidence. The second pass runs over what was built, before the pull
request opens, and appends here.

## Inputs read

| Input | Verified |
| --- | --- |
| `.planning/2026-12-28-denials-ledger.md` (TargetFile) | yes |
| `AGENTS.md`, `README.md`, `docs/backlog-order.md` | yes |
| `src/monitor.rs` (Inner, prepare, decide, resolve, note, record, poisoned) | yes |
| `src/monitor/deny.rs`, `src/monitor/audit.rs`, `src/monitor/call.rs` | yes |
| `src/verifier/ledger.rs`, `src/verifier.rs`, `src/shadow.rs` (Quarantine, Alarm), `src/flags.rs` | yes |
| `.planning/2026-12-27-guardrail-rollout-modes.md`, `.egm-reports/pr4/consolidated_review_report.md` | yes |
| Issue #44 and its session brief | yes |

Baseline on `b952056`: `cargo test` 233 passing, `npm test` 55 passing, planning/MSRV/dependency checks clean,
gate `100.0 / 100 Verdict PASS`.

## Findings, prioritised

### Blocker

**B1 — the reported code can belong to a guardrail the document shadowed.** Claim 6 selects "the first firing
guardrail in declared order" as the denial a worker receives. With `StateTimeout` at `log-only` and
`BudgetExhausted` enforced, strictest-wins denies and the declared order then reports `StateTimeout` — a guardrail
the deployment explicitly relaxed. That is the `DENIED:`/`LOGGED:` confusion #43 exists to prevent, reintroduced at
the one place a worker can see it. **Disposition:** the code comes from the first firing guardrail *whose resolved
mode is `Enforce`*, in declared order. A relaxed guardrail never supplies a denial code. Claim 6 rewritten, and
`two_firing_guardrails_resolve_once` asserts a shadowed guardrail is never the one named.

**B2 — the ledger counts its own hold line, and a monitor fault as session behaviour.** Claim 1 counted every
`DENIED:` outcome. The hold is written as `DENIED:SESSION_HELD`, so holding increments `RepeatedBypass`; and
`poisoned()` writes `DENIED:INTERNAL_DENY`, which would let a monitor bug escalate a session. **Disposition:** one
rule in claim 1 — counted are the denials that say something about what the session asked for
(`TransitionDenied`, `StateTimeout`, `BudgetExhausted`, `ArgumentInvalid`, `CatalogMismatch`); `InternalDeny` is an
operational fault and `SessionHeld` is the ledger's own output, and neither is counted.
`the_ledger_does_not_count_its_own_output` pins both exclusions.

### Major

**M1 — "refused before anything else" cannot be implemented.** The ledger is keyed by session, and the session is
only known after the token digest resolves. **Disposition:** claim 3 now says the hold check lands after the token
and before the state and tool are read, which is the property that stops a held session learning the table by
varying what it names.

**M2 — release does not say what it does to the count.** Left silent, a release lasts exactly one call.
**Disposition:** claim 4 gains it — a release clears that session's counts, because an operator's release is a
decision that the session may continue; `release_clears_the_count` asserts the next `REPEATS_BEFORE_HOLD` refusals
are needed again.

**M3 — nothing names who receives an escalation.** **Disposition:** the Closing gains the M9 answer. Recipient: an
operator, through the held set and the chain; there is no pager, no sink and no push, which is the same answer
`src/shadow.rs` gives for its alarms. Reversibility: `release`, reporting whether it restored anything, memory-only.
Blast radius: one session, its next call, and no state destroyed.

### Nit

**N1** — `REPEAT_LIMIT` renamed `REPEATS_BEFORE_HOLD`, matching `MAX_TOTAL_CALLS` and `MAX_ARGUMENT_BYTES`.
**N2** — claim 6 now states the three-firing bound and why it is a fixed array rather than a `Vec`: `tests/monitor.rs`
measures per-decision cost, and a per-decision allocation is exactly what that measurement exists to catch.

## Traceability matrix

| Raw finding | Stage | Consolidated | Action |
| --- | --- | --- | --- |
| Shadowed guardrail supplies the denial code | 6, 7 D1 | B1 | Claim 6 rewritten; test asserts it |
| Ledger counts its own hold line | 6, 7 D2 | B2 | Claim 1 rule with two named exclusions |
| Monitor fault counted as session behaviour | 7 D2 | B2 | as above |
| No recipient named | 5, 7 D3 | M3 | Closing gains the recipient/reversibility/blast-radius answer |
| "Before anything else" unimplementable | 6, 7 S1 | M1 | Claim 3 restated as before state and tool |
| Release leaves the count at the threshold | 6, 7 S2 | M2 | Claim 4: release clears the counts |
| Three-firing bound only in a ceiling | 7 S3 | N2 | Stated in claim 6 with the allocation reason |
| `REPEAT_LIMIT` naming | 7 Y1 | N1 | Renamed `REPEATS_BEFORE_HOLD` |

Every Blocker and Major carries a citation to a section of the target or a line read on this tree. None is rated
unverified.

## What the pass did not cover

Whether the code is right: that is the second pass. This one settles whether the right thing is being built and
whether the Claim describes it, and it found that it did not in two places.

---

# Second pass — what was built, before the pull request

Run on the branch with the code in it. Same constraints as the first pass: one reviewer, this session's context, the
vendored protocol text and no plugin. It is **not** a Goldfish review and does not claim to be.

## Findings

### Blocker

**B3 — a public release that leaves no trace.** `Monitor::release` is the operator surface, and it is public, and
it writes nothing to the chain: a hold can be lifted with no record of who lifted it or when. Every other decision
in this monitor is chained before its effect, including refusals that change nothing, so the one call that changes
a session's ability to act is the one that leaves evidence nowhere. **Disposition:** accepted as a ceiling rather
than built, because the honest fix is the durable operator record that the record's fourth shortcut already
defers: counts and holds move out of process memory, and both the hold and the release are chained with an
operator identity the monitor does not have. The method's own documentation states what it answers and what it
does not record. **Trigger:** the first deployment that runs this as a restartable service, which is the same
trigger the durable-counts ceiling carries.

### Major

**M4 — a denial was counted before it was chained.** `refuse` counted first and wrote through `Monitor::note`,
which drops a failed write, so a session could have been held on the strength of a refusal no chain contains —
the exact drift claim 1 says cannot happen. **Disposition:** fixed in this pass. `refuse` writes through
`record` and returns without counting when the write fails; a refusal that cannot be recorded is not a refusal
this ledger has seen.

**M5 — the module documentation overclaimed its own visibility.** It said every method was `pub(super)`; only
`decide` and `refuse` are, and the rest are private to the module. **Disposition:** corrected, and the paragraph
now also says why the ledger lives in that module rather than reaching it without a decision.

**M6 — the validated diagram's hold node is not what the code does.** The node reads "hold the session + chain:
DENIED:SESSION_HELD". As built, the enforced crossing writes nothing and the first `DENIED:SESSION_HELD` on the
next call is the marker, which is recorded in `### As built` and must appear in the pull request body beside the
validated diagram. **Disposition:** the plan diagram stays as validated; the as-built diagram goes in the body.

### Nit

**N3** — `REPEATS_BEFORE_HOLD` is now reachable as `decision::REPEATS_BEFORE_HOLD`, which reads oddly in
`AGENTS.md` for a threshold that is about the ledger. Accepted: module naming is the price of the gate's file
ratio, and the ceiling that records why carries the trigger that renames both.

## What the pass checked and found sound

- Every claim in the record has a test that fails if the behaviour is removed, and the two that needed a fixture
  rather than a slice (two guardrails firing on one call) are driven through `Monitor::serve` from
  `tests/fixtures/spent.json`.
- A shadowed escalation counts and holds nobody; an enforced one holds exactly once and stops counting, because a
  held session is refused before it reaches a decision.
- A held session answers one code for an unknown state, an unknown tool and a valid call, so it learns nothing
  about the table by naming things.
- No `#[allow]`, no baseline edit, no deleted or renamed test, no new dependency. The two tests that had to change
  (`every_unrecognised_input_denies`, `the_closed_enums_keep_their_codes`) changed by opening one session per
  refusal and by adding the code the closed enum now carries.

## State of the tree

`cargo test` 245 passing 0 failing, `npm test` 55 passing 0 failing, `cargo clippy --all-targets -- -D warnings`
clean, planning/MSRV/dependency checks clean, SlopBuster `100.0 / 100`, `Verdict PASS`, `No new findings`, and
`sweep`'s thirty-eight rows that touch this change answered in the record.

## Not covered

The M3 ceiling from the first pass — an operator release with no chain entry — is real and is not fixed here. The
config-attribution gap that #43 recorded as M5 is #46 and is untouched.
