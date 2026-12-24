# Third EGM pass, the diagram gate, and a reproducible deadlock check

- status: open
- opened: 2026-12-24
- scope: no product code. This change is the third review pass, the user's answers to the diagram gate, the record
  defects those answers exposed, and the model configuration the record's own evidence bullet had been asking for.

## Claim

Three things, each falsifiable:

1. **The record's self-contradictions are repaired, not annotated.** The component that enforces was named two ways
   with opposite properties, the diagram froze the table after the verifier had accepted it, and an evidence bullet
   described a nondeterministic choice neither committed specification contains. Each is now stated once, in a form
   the tree can be checked against.
2. **The deadlock bullet is reproducible from this tree.** `TrapSpec` offers one successor into a state with no
   enabled action; `npm run model:deadlock` reports `Error: Deadlock reached.` with exit 11, and the `spec model`
   job requires that status and that line. The safe specification now stutters through `Done`, so it passes with
   `CHECK_DEADLOCK TRUE` instead of being checked with deadlock detection off.
3. **The diagram gate is answered, and it did not pass as a whole.** Three of the four decisions were approved, one
   with a condition that changed claim 2 and one that changed the default in claim 3; the fourth was rejected and
   sent to a revision, which is written but **not approved**.

## Evidence

What was run, on this branch:

```
npm run model:check      exit 0    Model checking completed. No error has been found.   CHECK_DEADLOCK TRUE
npm run model:red        exit 12   Error: Invariant NoExfilAfterUntrustedRead is violated.
npm run model:deadlock   exit 11   Error: Deadlock reached.
npm test                 19 pass, 0 fail
node scripts/check-planning.mjs    exit 0
npx slopbuster check              100.0 / 100, floor 90, baseline 100.0, Verdict PASS
```

What is not evidenced:

- **The new CI steps ran on this pull request and passed.** Run
  [51560402337](https://github.com/warsang/SpecFence/actions/runs/51560402337): `planning record` 5s, `slop gate` 7s,
  `spec model` 10s, all green, which is the first execution of the deadlock step under the workflow.
- **`everystate` resolves operators in declaration order**, unlike TLA+ as a language: `Done` written before `vars`
  failed with `Unknown operator: 'vars'`, exit 150, on every configuration. The definition order in the module now
  carries that constraint, because the repository forbids the comment that would otherwise record it.
- **No independent review.** The pass is recorded in `.egm-reports/pr3/` and labelled a single review: no plugin,
  no reviewer personas, no subagent. Issue #4 stays open for the pass a human has to run.

## Diagram

```mermaid
flowchart LR
  R[".planning/2026-12-21-*.md<br/>the architecture record"] --> P3["third EGM pass<br/>.egm-reports/pr3/consolidated_review_report.md"]
  P3 --> S["ponytail scope pass<br/>.egm-reports/pr3/ponytail_scope.md"]
  S --> G{"diagram gate<br/>four decisions"}
  G -- "1, 2, 3 approved" --> R
  G -- "4 rejected" --> REV["claim 4 revision<br/>.egm-reports/pr3/claim4_revision.md"]
  REV --> G
  P3 --> B6["deadlock config<br/>TrapSpec + CHECK_DEADLOCK TRUE"]
  B6 --> CI["spec model job<br/>exit 11 and the deadlock line"]
  S --> NEW["issues #24, #25, #26"]
```

## Ceiling and trigger

- **Shortcut: the deadlock check asserts `everystate`'s own wording.** Ceiling: a future release that renames
  `Error: Deadlock reached.` fails the job loudly rather than passing silently, and the failure is a text mismatch
  rather than a lost property. Trigger: the first `everystate` upgrade that changes the string, at which point the
  check reads the exit status and a version assertion instead of the sentence.
- **Shortcut: this pass ran in one context.** Ceiling: nothing here is an independent review, and the record says
  so in its header and in `## Closing`. Trigger: the first time a human runs the full plugin, which is issue #4;
  the record's header already carries the vendored-copy ceiling that the earlier pass registered.
- **Shortcut: the deadlock evidence uses a specification that exists only to deadlock.** Ceiling: exit 11 proves the
  checker reports deadlocks, not that a real chart is deadlock-free; that property is issue #11's, over Rust, and
  remains unbuilt. Trigger: the first real chart in the verifier's fixtures.

## Walkthrough

This change renders nothing: it is a model configuration, a CI step, a README table and two documents. There is no
interface to drive and no flow to record.

## Closing

Still open. The three approved decisions are recorded in the record's `## Diagram` with the date and the validator.
The fourth is rejected and its revision is not approved, so no code may depend on it; the question went back to the
user and is unanswered. The review loop's after-code half has not started, because there is no product code.
