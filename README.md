# SpecFence

Confines an AI agent worker to an execution envelope that is compiled once from a plan, verified before
the worker starts, and enforced afterwards by a deterministic monitor that contains no model and no
network.

## Status

**One slice is implemented.** `src/spec.rs` holds the transition table (#7): strict JSON with unknown
fields rejected at every level, identifiers drawn from `[a-z0-9_.-]` with no leading or trailing separator,
and duplicate state ids, undeclared states, repeated rows and ambiguous successors all refused. A table hash
is taken over a domain-separated canonical encoding, and only a validated table has one. There is no
compiler, verifier, monitor or catalog yet, so nothing here runs a session. The architecture is under
review, not settled: read
[`2026-12-21-specfence-architecture.md`](.planning/2026-12-21-specfence-architecture.md) for the claim, the
evidence gathered so far, and the open questions that matter most, and
[`2026-12-25-spec-table.md`](.planning/2026-12-25-spec-table.md) for what this slice covers and what it
deliberately does not.

## What the design commits to

1. The trust root is the **tool catalog**, not the plan. The planner may be prompt-injected, so taint
   labels live in a catalog the planner cannot write, built by one install command with no hand-written
   configuration: curated packs matched on server identity, then name and parameter shape, and the
   strictest label for anything unrecognised. No label is ever read from a tool's own description.
2. The monitor holds the **capabilities**, not just the interception: the worker gets no credentials and
   no egress, and the monitor is the only process holding keys. The compiler that builds the table is the
   other half of that split and has neither keys nor network.
3. The artifact that is verified **is** the artifact that executes: charts are compiled per session on live
   services, so a pure-Rust graph verifier checks the frozen transition table in-process at every session
   start. The TLA+ rendering is a shadow pass over sampled sessions plus a differential corpus, never a
   gate and never something a live session waits on.
4. Failure is **closed and sanitized**: unknown tool, unknown state, bad argument, exhausted budget or a
   panic all deny with one static error code from a closed enum.

## Checks

```bash
npm ci
npm run check        # slopbuster: score, rules, adapters
npm run pipeline     # capability report, including the planning record
npm test             # every Node gate, and a proof that each one fails when it should
npm run planning     # the planning record's own contract
npm run msrv         # the declared MSRV is the toolchain CI installs
npm run dependencies # the resolved dependency tree is the reviewed allowlist
npm run model:check  # NoExfilAfterUntrustedRead must hold on the safe model, which must not deadlock
npm run model:red    # the unsafe model must still be rejected; these checks fail if it is not
npm run model:dual   # a call that both reads and carries out must be caught
npm run model:fenced # the same plan with the call refused must pass
npm run model:deadlock  # a specification that strands its worker must be reported, exit 11
cargo test           # the table schema, its rejections, and the pinned table hash
cargo clippy --all-targets -- -D warnings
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
| `.planning/` | the design records, checked by `scripts/check-planning.mjs` |
| `spec/model/` | the TLA+ model and its five configurations: safe, unsafe, dual, fenced and the deadlock trap |
| `src/` | the crate; `spec` is the transition table, its validation and its hash |
| `tests/` | the crate's integration tests, including the pinned table hash |
| `scripts/` | the planning, waiver, MSRV and dependency checks, each with its tests |
| `.github/workflows/` | `slop gate`, `rust`, `planning record` and `spec model` |

Vendored files and their licences are listed in [`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md).
