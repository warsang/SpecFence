# EGM review — SpecFence guardrail rollout modes, first pass

Target: `.planning/2026-12-27-guardrail-rollout-modes.md`. FeatureRange 1..End; the record has no
`## Implementation Plan`, `## Work Breakdown` or `## Implementation Steps` heading, so DetailedRange is N/A and
stage 9 was not entered: it is a design document, not an implementation plan.

Preset: consolidated report, stages 5 to 8 without checkpoints. Stage reports:
`zoom_out_report.md`, `comprehension_report.md`, `critic_report.md`, `intermediate_zoom_out_report.md`.

## What this pass is and is not

**Not a Goldfish review.** One reviewer, in this session's context, applying the four stage lenses in
sequence. It is not an independent review and this file does not call it one:

- The vendored copy at `.agents/skills/egm-review/SKILL.md` is the protocol and one synthesizer. Every
  reviewer persona it dispatches to, `resources/execution_instructions.md`, the document standards and
  `skills/egm-review-loop/` are absent.
- `~/.vibe/plugins/egm` does not exist in this environment, so the plugin an earlier pass used is not
  installed here, and no subagent tool is available.
- The protocol's own rule therefore applies: a review in the same context as the work is not a Goldfish
  review, and the remedy is the human-installed plugin at https://egm.dev/install, which an agent must not
  fetch and this pass did not.
- The reviewer did not write the record. That is provenance, not independence.

This pass ran **before the code**, over the Claim and Evidence. The second pass runs over what was built,
before the pull request opens, and appends here. Findings below are as raised, with the disposition applied to
the record in this branch.

## Inputs read

| Input | Verified |
| --- | --- |
| `.planning/2026-12-27-guardrail-rollout-modes.md` (TargetFile) | yes |
| `AGENTS.md`, `README.md`, `docs/backlog-order.md` | yes |
| `src/monitor.rs` (resolve, decide, prepare, note), `src/monitor/deny.rs`, `src/monitor/audit.rs` | yes |
| `src/verifier.rs`, `src/catalog.rs`, `src/shadow.rs`, `src/spec.rs`, `Cargo.toml` | yes |
| `.planning/2026-12-21-specfence-architecture.md`, `.planning/2026-12-25-shadow-pass.md` | yes |
| `.egm-reports/pr3/consolidated_review_report.md` | yes |
| The DeepMind security oversight agent paper (external, read out of tree) | quoted only for divergence, never as authority |

Baseline on `d076b73` with `cargo clippy` present: `cargo test` 206 passing 0 failing (measured in a
detached worktree; an earlier reading of 122 in this pass was a `head`-truncated count and is corrected here),
`npm test` 55 passing 0 failing, planning/MSRV/dependency checks green, gate `100.0 / 100 floor 90
Verdict PASS`.

## Findings, prioritised

### Blocker

**B1 — Claim 5 asserts a combined verdict the engine cannot produce.** The engine returns the first firing
guardrail (`src/monitor.rs:421`, `:441`), so no decision carries two. A claim no test can exercise violates
the record's opening sentence that every claim is falsifiable here. **Disposition:** claim 5 rewritten to state
the rule and the fact that one site feeds it, with the second element moved to the ceiling; the fold stays
because a later site needs it and it is five lines.

**B2 — The layer does not answer the complaint that motivated it, where the reader meets it.** Eleven of
thirteen guardrails are locked, and the locked ones are the structural verifier guardrails a deployment is
most likely to be over-blocked by. The refusal is right; the argument and the alternative are in the ceiling.
**Disposition:** claim 2 now says what the layer does not relax and names the three mechanisms that answer
over-blocking instead (an `Approval` node, a corrected catalog label, a narrower plan); the divergence from
the paper, which allows `OFF` per threat cell including for exfiltration, is named as a divergence.

### Major

**M1 — `Guardrail::code()` can drift from the constants it claims to quote.** `src/verifier.rs:74-83` and
`src/monitor/deny.rs:55-63` own the strings; the new type must import them, and a test must assert equality
for all thirteen. **Disposition:** added to claim 1 and to the acceptance list.

**M2 — No artifact is named.** Claim 4 parses "the whole document" without saying whether the crate opens a
file. **Disposition:** claim 4 now states that the crate never opens a file and that `parse` takes bytes from
a deployment-owned `rollout.json`, following the `ShadowConfig` discipline at `src/shadow.rs:17-26`.

**M3 — `STATE_TIMEOUT`'s class is asserted, not argued.** **Disposition:** claim 1 now carries the argument —
the TTL bounds liveness, the pair lookup bounds authority, and the acceptance test shows an expired state still
denying a pair the table does not hold. That test is what makes the argument checkable.

**M4 — `Off`'s audit behaviour was unspecified.** **Disposition:** claim 6 now says `Off` admits with an
ordinary `ADMIT` line and no `LOGGED:` entry, so `Off` and `LogOnly` differ in the audit chain and not only in
a word, and a test asserts the difference.

### Nit

**N1** — the thirteen codes are never listed; a table was added to the Claim.
**N2** — `Mode::Off` may read as "the guardrail does not exist"; the record defines it once as "the session
does not stop".

## Traceability matrix

| Raw finding | Stage | Consolidated | Action |
| --- | --- | --- | --- |
| Framing/surface mismatch | 5 | B2 | Claim 2 rewritten, plus the divergence named |
| Claim 5 fold the engine cannot feed | 7 D1 | B1 | Claim 5 reframed, ceiling keeps the second element |
| `code()` drift | 7 S1 | M1 | Claim 1 imports the constants, test asserts equality |
| No artifact named | 6, 7 S2 | M2 | Claim 4 names `rollout.json` and "never a file path" |
| `STATE_TIMEOUT` class unargued | 7 D3 | M3 | Claim 1 carries the argument, test proves it |
| `Off` audit unspecified | 6, 7 S3 | M4 | Claim 6 states it, test asserts the difference |
| Codes never listed | 6, 7 Y1 | N1 | Table added |
| `Off` naming | 7 Y2 | N2 | Defined in the Claim |

Every Blocker and Major above carries a citation to the target file's section or to a source line that was
read on this tree. No finding is rated unverified.

## What the pass did not cover

Implementation readiness (stage 9) is not entered: there is no detailed range, and the change is a design
record. Whether the module is *right* is settled by the second pass over the code; this pass settles only
whether the right thing is being built and whether the Claim describes it.

---

# Second pass — what was built, before the pull request

Run on the branch with the code in it, over `src/flags.rs`, the two call sites in `src/monitor.rs`, the arm in
`src/monitor/audit.rs`, `tests/flags.rs`, `tests/rollout.rs`, `AGENTS.md`, `README.md` and the record. Same
constraints as the first pass: one reviewer, this session's context, the vendored protocol text and no plugin.
It is **not a Goldfish review** and does not claim to be.

## Findings

### Blocker

**B3 — `BUDGET_EXHAUSTED` could be switched off, which voids the verifier's cost bound.** The first pass
accepted claim 1's table with both cost guards capped at `Off`, and the built code matched it. Reading the two
against each other shows the mismatch: `Rejection::UnboundedLoop` accepts a cycle *because* the per-state
budgets the table declares keep its authorised work inside `MAX_TOTAL_CALLS` (`src/verifier.rs:59-61`). The
visit budget is the runtime half of that assumption. A document setting `BUDGET_EXHAUSTED: off` therefore
leaves a verified cycle with no runtime bound at all, and nothing in the audit trail says the bound was
dropped. **Disposition:** the ceiling is now `LogOnly` for `BudgetExhausted` and `Off` for `StateTimeout` only.
`the_visit_budget_may_be_shadowed_but_not_switched_off` asserts the refusal and the sentence it carries;
`AGENTS.md` rule 9, the record's claim 1 and the module documentation all say why.

### Major

**M5 — the modes a session ran under cannot be read back.** The audit chain names the guardrail a relaxed
decision went past (`LOGGED:STATE_TIMEOUT`) and never the document that made it relaxed, and `Monitor` exposes
no accessor for its `RolloutConfig`. A chain therefore cannot be tied to the config that produced it, which
matters for exactly the post-hoc audit this feature exists to serve. **Disposition:** recorded as a ceiling
with the reload trigger, not built here: an accessor nothing reads is a field, and pinning the document means
deciding what a config hash is, which belongs with the version header rather than in this slice.

**M6 — the README's crate inventory did not list the new module.** A reader of the front page would not know a
deployment document exists. **Disposition:** `flags` added to the module list in the Status table.

### Nit

**N3** — `Guardrail::of_deny`'s `else` arm is unreachable while every `Deny` maps to a guardrail. Kept: it is
the arm a new `Deny` variant will need, and the alternative is a `match` that has to be edited in two places.
**N4** — `tests/rollout.rs` repeats a harness rather than sharing one. Recorded: `tests/monitor.rs` is at its
600-line limit, and `tests/support` holds fixtures rather than seams, so sharing the harness would mean moving
the seams there and touching the larger suite for four tests.

## What the pass checked and found sound

- Every claim in the record has a test that fails if the behaviour is removed, including the two `compile_fail`
  doctests that keep `RolloutConfig` unreachable from a document.
- The `LOGGED:` line is written before the effect and the chain still verifies over it
  (`a_logged_timeout_admits_and_says_so`), and `Off` writes no such line
  (`an_off_timeout_admits_without_a_logged_entry`), so the two relaxed modes differ in the audit chain.
- Relaxing the clock does not relax the confinement: the unknown pair still denies, with both lines in the
  order the monitor's decision order requires (`a_relaxed_timeout_still_refuses_an_unknown_pair`).
- No `#[allow]`, no baseline edit, no deleted or renamed test, no new crate dependency.

## State of the tree

`cargo test` 233 passing 0 failing, `npm test` 55 passing 0 failing, `cargo clippy --all-targets -- -D warnings`
clean, `node scripts/check-planning.mjs` clean, MSRV and dependency gates clean, SlopBuster `100.0 / 100`,
`Verdict PASS`, `No new findings`.

## Not covered

The M5 ceiling is real and the record says so. No human has validated the diagram beyond the maintainer's
"validated as drawn" on the plan; the diagram's two negative-mode branches changed since that answer (the
`BUDGET_EXHAUSTED` cap), which this pass records rather than treats as approved.
