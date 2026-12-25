# EGM review of the change itself — PR #28

Run before the pull request was opened, over the diff rather than over the design it came from, as `AGENTS.md`
requires. One reviewer, this session's context: not independent, and not a Goldfish review, for the same three
reasons recorded in `consolidated_review_report.md`. The diff was written by the same agent that reviewed it, so
what follows is a self-review with citations, and it is labelled that way rather than dressed as a second opinion.

## What the diff holds

| File | Change |
| --- | --- |
| `.egm-reports/pr3/consolidated_review_report.md` | new; the third EGM pass over the record, stages 5 to 8 |
| `.egm-reports/pr3/ponytail_scope.md` | new; the scope pass, the first slice, cuts with ceilings and triggers |
| `spec/model/SpecFence.tla` | `Done` stutter and `Trap`/`TrapSpec`; `SafeNext` and `UnsafeNext` include `Done` |
| `spec/model/SpecFence.Deadlock.cfg` | new; `TrapSpec` with `CHECK_DEADLOCK TRUE` |
| `spec/model/SpecFence.Safe.cfg`, `SpecFence.Unsafe.cfg` | `CHECK_DEADLOCK TRUE` |
| `package.json` | `model:deadlock` |
| `.github/workflows/slopbuster.yml` | the safe run must report a completed exploration; a new step requires the deadlock |
| `README.md` | the third check, three configurations, six questions, the compiler/monitor split |
| `.planning/2026-12-21-specfence-architecture.md` | second EGM entry, the role split, `chart` defined, freeze order, corrected evidence, deadlock bullet |

## Findings, and what happened to each

**X1 — Blocker, fixed. The record said something the tree did not yet do.** The Evidence section was rewritten to
"All three configurations now set `CHECK_DEADLOCK TRUE`" while `SpecFence.Unsafe.cfg` still said `FALSE`. Caught by
reading the diff against the working tree. Fixed properly rather than by softening the sentence: `UnsafeNext` now
includes `Done`, so the unsafe model is deadlock-free at its terminal and its failure is the invariant violation
and nothing else. Re-ran: exit 12, `Error: Invariant NoExfilAfterUntrustedRead is violated.`

**X2 — Major, fixed. `everystate` resolves operators in declaration order.** `Done` was first written before
`vars == <<node, tainted, approved>>` and the parser failed with `Unknown operator: 'vars'`, exit 150, on every
configuration. Moved after `vars`. This is not obvious from TLA+ as a language, where order does not matter, so the
constraint is recorded here rather than in a comment the repository forbids.

**X3 — Major, accepted. The safe model's deadlock-freedom now rests on the `Done` stutter.** Deleting `Done` turns
`npm run model:check` from exit 0 into exit 11, because the terminal state would then have no enabled action. That
coupling is the point — the check used to be off — and the CI step greps for `No error has been found` so the
failure is loud. Accepted, not mitigated.

**X4 — Major, not verified. The new CI steps have not run.** They were exercised locally by running the three
`everystate` configurations and by reading the shell, not by a workflow run. The PR's own `spec model` job is the
first real execution, and if it disagrees with this review the job is right.

**X5 — Minor, fixed. `README.md` still called the enforcing process "the watchdog"** after the record stopped
using that word, which would have left the same two-name ambiguity in the file a newcomer reads first. Rewritten
to name the monitor, with the compiler as the other half of the split.

**X6 — Minor, declined. `.egm-reports/pr2/` still says "watchdog".** Those are the record of a pass that ran
against the text as it then was. Editing a review to match later edits destroys the evidence that the finding was
real, so the historical reports are left alone.

**X7 — Minor, declined. `README.md`'s "proven against eight mutations" is unverified by this change.** It was
already there, the suite it describes passes 19 of 19, and this change does not touch `scripts/check-planning.mjs`
or its tests. Out of scope, and recorded rather than fixed.

## Verification, as run

```
npm run model:check      exit 0    Model checking completed. No error has been found.   CHECK_DEADLOCK TRUE
npm run model:red        exit 12   Error: Invariant NoExfilAfterUntrustedRead is violated.
npm run model:deadlock   exit 11   Error: Deadlock reached.
npm test                 19 pass, 0 fail
node scripts/check-planning.mjs    exit 0
npx slopbuster check     100.0 / 100, floor 90, Verdict PASS
```

## What this review does not cover

The diagram is not rendered by anything in CI, so the mermaid edit is checked by reading it and by the planning
checker's fence count, not by a renderer. Nothing here renders a page, so there is no browser walk to record. The
change does not touch the gate scripts, the Rust tree does not exist yet, and the two decisions in the record's
Closing are still the user's to make.

## Second reading, after the user's four decisions

The user answered the diagram gate on 2026-12-24 and the record changed again, so the diff was read a second time
before the pull request. That exchange is recorded here because three of its four outcomes are decisions the record
now depends on, and the fourth is a rejection.

| Decision | Answer | What the record now says |
| --- | --- | --- |
| 1, planner/compiler trust boundary | approved as stated | `## Diagram` names the validator, the date and the per-decision outcome |
| 2, monitor holds credentials, worker has no network | approved on condition the primitive is named | claim 2 names the loopback-only network namespace, the unix domain socket and the seccomp filter denying `AF_INET`/`AF_INET6`; a ceiling entry states what a deployment without those primitives does not get |
| 3, in-process verifier is the only gate | approved with strict mode as the default | claim 3 and `## Ceiling and trigger` make synchronous re-checking the default and sampling a measured opt-out |
| 4, nothing flows back | **rejected**, back to design | a `### Revision under way` subsection under the Claim, `.egm-reports/pr3/claim4_revision.md`, and an explicit line that no code may depend on it until it is approved |

**Y1 - Blocker, still open on purpose.** The claim 4 revision is written but **not approved**: the question was put
to the user a second time after the revision pass and went unanswered, so it is treated as unanswered. The record
says the decision goes back to the user, and nothing in this diff depends on it.

**Y2 - Major, fixed. Claim 2's old sentence could not be true.** "It speaks to the monitor over a loopback socket"
contradicts "the worker has no outbound network", because loopback is a network. Replaced by the transport the
decision asked to be named: a unix domain socket, in a namespace whose only interface is loopback, with a seccomp
filter that denies inet sockets outright.

**Y3 - Major, fixed. Replacing sampling with strict mode left two sentences behind.** Claim 3's "sampled fraction"
and the ceiling entry that argued for sampling would both have been stale the moment strict mode became the
default. Both rewritten; a new ceiling entry registers the cost strict mode accepts and the measured trigger that
ends it.

**Y4 - Minor, fixed. The revision's error code was a seventh member of a six-member enum.** Issue #17 closes that
enum, so the revision now says the member is added there deliberately, not invented in a sentence.

## Verification after the second reading

```
node scripts/check-planning.mjs    exit 0
npm test                           19 pass, 0 fail
npx slopbuster check               100.0 / 100, floor 90, Verdict PASS
npm run model:check / model:red / model:deadlock    0 / 12 / 11
```

The `spec model` job has now run on the workflow and passed, with the new deadlock step in it: run
[51560402337](https://github.com/warsang/SpecFence/actions/runs/51560402337), all three jobs green. `X4` is closed by
that run rather than by this review.
