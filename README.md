# SpecFence

Confines an AI agent worker to an execution envelope that is compiled once from a plan, verified before
the worker starts, and enforced afterwards by a deterministic monitor that contains no model and no
network.

## Status

**Nothing is implemented yet.** This repository currently holds the quality gate, the vendored review
protocols, the design record, and one executable TLA+ model. There are no Rust crates, so there is no
compiler, verifier, monitor or catalog. The architecture is under review, not settled; read
[`.planning/2026-12-21-specfence-architecture.md`](.planning/2026-12-21-specfence-architecture.md) for the
claim, the evidence gathered so far, and the four open questions that matter most.

## What the design commits to

1. The trust root is the **tool catalog**, not the plan. The planner may be prompt-injected, so taint
   labels live in a catalog the planner cannot write, built by one install command with no hand-written
   configuration: curated packs matched on server identity, then name and parameter shape, and the
   strictest label for anything unrecognised. No label is ever read from a tool's own description.
2. The monitor holds the **capabilities**, not just the interception: the worker gets no credentials and
   no egress, and the watchdog is the only process holding keys.
3. The artifact that is verified **is** the artifact that executes: charts are compiled per session on live
   services, so a pure-Rust graph verifier checks the frozen transition table in-process at every session
   start. The TLA+ rendering is a shadow pass over sampled sessions plus a differential corpus, never a
   gate and never something a live session waits on.
4. Failure is **closed and sanitized**: unknown tool, unknown state, bad argument, exhausted budget or a
   panic all deny with one static error code from a closed enum.

## Checks

```bash
npm ci
npm run check      # slopbuster: score, rules, adapters
npm run pipeline   # capability report, including the planning record
npm test           # the planning checker, proven against eight mutations
npm run model:check  # NoExfilAfterUntrustedRead must hold on the safe model
npm run model:red    # the unsafe model must still be rejected; these checks fail if it is not
```

The commands above are this repository's own checks over a fixed model. They are not part of a SpecFence
deployment: a live session never runs a model checker, and no chart depends on a CI system existing.

`npm run check` exits `0` pass, `1` gate failed, `2` bad usage, `3` could not run. Treat `2` and `3` as
failures, because a gate that cannot run must not be a green check.

## The review loop

EGM review on the design, then ponytail on the plan, then the plan diagram validated by a person, and only
then code. After the code exists: the checks above, EGM again on what was built, and both diagrams in the
pull request. [`AGENTS.md`](AGENTS.md) carries the rules; the protocols are vendored under `.agents/`.

A review run in the same context as the work is not an independent review. This repository vendors the
protocol text, not the full plugin, and the record says which it got.

## Layout

| Path | What it is |
| --- | --- |
| `.agents/` | vendored review protocols read by agents |
| `.planning/` | the design record, checked by `scripts/check-planning.mjs` |
| `spec/model/` | the TLA+ model and its two configurations |
| `scripts/` | the planning-record check and its tests |
| `.github/workflows/` | `slop gate`, `planning record` and `spec model` |

Vendored files and their licences are listed in [`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md).
