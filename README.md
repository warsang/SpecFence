<div align="center">

<a href="#specfence"><img src="assets/logo.svg" alt="SpecFence, an execution fence around an AI agent worker" width="128"/></a>

# SpecFence

### Confine the worker, not just the plan.

A **plan is compiled once into an execution envelope**, the envelope is verified before the worker starts,<br/>and a deterministic monitor that holds no model and no network enforces it afterwards.

One slice implemented · twelve modules in one crate · five TLA+ configurations · four checks in CI<br/>
SlopBuster quality gate · vendored review protocols · Node 22.18 or newer · Rust 1.88

**The slice runs end to end in process.** A plan is parsed into a bounded form and joined to a pinned
catalog, the frozen table is checked for liveness, exfiltration, caps, determinism and argument guards, and
the monitor executes it with one hash lookup, a hash-chained audit entry written before the call, and a
closed error enum that denies everything it does not recognise. What is **not** built: the `init` command
that would build a catalog from a live MCP server, and any operator interface. The architecture is under
review, not settled, and the record's `## Closing` still lists two decisions it cannot answer itself.

**[Status](#status)** · **[The design commits to](#what-the-design-commits-to)** · **[Checks](#checks)** · **[The review loop](#the-review-loop)** · **[Layout](#layout)** · **[Order](docs/backlog-order.md)** · **[Design record](.planning/2026-12-21-specfence-architecture.md)** · **[Issues](https://github.com/warsang/SpecFence/issues)**

[![specfence](https://github.com/warsang/SpecFence/actions/workflows/slopbuster.yml/badge.svg)](https://github.com/warsang/SpecFence/actions/workflows/slopbuster.yml)
[![Node](https://img.shields.io/badge/node-22.18%2B-339933?logo=node.js&logoColor=white)](package.json)
[![Rust](https://img.shields.io/badge/rust-1.88-000000?logo=rust&logoColor=white)](Cargo.toml)
[![TLA+](https://img.shields.io/badge/model-TLA%2B-1f6feb)](spec/model/)
[![status](https://img.shields.io/badge/status-one%20slice%20implemented-f5a524)](#status)

</div>

An agent that can call tools can be talked into calling the wrong one. A plan that reads correctly can
still compose `read_email` into `send_http`, and nothing in the prompt, the trace or the test suite says
so. A guardrail that watches tool calls from beside the worker is advice, because the worker can make the
call itself whenever it likes.

SpecFence answers that with an envelope the worker cannot leave: what the plan may do is written down once,
checked before the worker starts, and enforced afterwards by a monitor that contains no model.

| What a reviewer asks | Why a plan alone cannot answer it | What SpecFence commits to |
| --- | --- | --- |
| Who decides what this agent may touch? | The plan is untrusted input, so its own text cannot carry the labels | A **tool catalog** built on install, which the planner cannot write |
| Can the worker go around the monitor? | An observer beside the worker is advisory | The monitor holds the **credentials and the egress**, the worker holds neither |
| Is the verified artifact the one that runs? | Charts are compiled per session, so no outside pipeline sees them | The verifier runs **in-process at session start**, against the frozen table |
| What happens on an unknown tool or a bad argument? | Improvising at the edge is how the boundary leaks | **Closed and sanitized** denial from one static enum |

## Contents

- [Status](#status)
- [What the design commits to](#what-the-design-commits-to)
- [Checks](#checks)
- [The review loop](#the-review-loop)
- [Layout](#layout)
- [Docs and records](#docs-and-records)

---

## Status

| | Today |
| --- | --- |
| Rust crate | one crate, `specfence`: `spec`, `taint`, `flags`, `catalog`, `lock`, `relock`, `verifier`, `monitor`, `compiler`, `render` and `shadow` |
| A session | a plan compiles to a frozen table, the verifier checks it in process, the monitor executes it and writes the audit entry before the call |
| Labels | the catalog owns two capability bits per tool; a call that both reads untrusted bytes and carries data out is denied, because no approval node fits inside one call |
| Architecture | under review, not settled: the record's `## Closing` still lists the two decisions it cannot answer itself |
| Model | five TLA+ configurations plus a corpus of eleven rendered charts, gated in CI as a second opinion |
| Gate | SlopBuster, the planning record, the Rust suite and the model check, on every pull request |
| Order | [the backlog order](docs/backlog-order.md): the step each issue was, what it retired, and what is still deferred |
| EGM review | recorded per pull request under [`.egm-reports/`](.egm-reports/) |

Two things are deliberately absent, and the records name each as a ceiling with the trigger that ends it:
an `init` command that builds a catalog from a live MCP server, and any operator interface for approving,
holding or releasing a session. Nothing in the slice waits on the record's two open decisions — every step
is a pure function over a document, and every default takes the restrictive answer.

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
cargo test           # the table, the labels, the verifier, the monitor, the compiler, the renderer and the shadow pass
cargo clippy --all-targets -- -D warnings
```

| Command | What it settles | In CI |
| --- | --- | --- |
| `npm run check` | the score, the findings and the adapters of the slop gate | `slop gate` |
| `npm run planning` | every record has its six sections, its diagram and its closing | `planning record` |
| `npm run model:check` | the invariant holds on the safe model | `spec model` |
| `npm run model:red` | the unsafe model is still rejected, and names the invariant | `spec model` |
| `cargo test`, `cargo clippy` | the crate, including the guard matcher's deadline and the pinned table hash | `rust` |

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
| `.egm-reports/` | the EGM review report recorded for each pull request |
| `docs/` | the backlog order, and the reviews kept outside the records |
| `spec/model/` | the TLA+ model and its five configurations: safe, unsafe, dual, fenced and the deadlock trap, plus the rendered corpus |
| `src/` | the crate: the table and its hash, the taint vocabulary, the catalog, the pin, the verifier, the monitor, the compiler, the renderer and the shadow pass |
| `tests/` | the crate's integration tests, including the pinned table hash and the corpus |
| `scripts/` | the planning, waiver, MSRV and dependency checks, each with its tests |
| `assets/` | the logo |
| `.github/workflows/` | `slop gate`, `rust`, `planning record` and `spec model` |

Vendored files and their licences are listed in [`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md).

## Docs and records

| Page | What it answers |
| --- | --- |
| [The architecture record](.planning/2026-12-21-specfence-architecture.md) | the claim, the evidence, the four open questions |
| [The backlog order](docs/backlog-order.md) | which issue was next, what each step retired, and what is still deferred |
| [`AGENTS.md`](AGENTS.md) | the rules that bind an agent working here, and the review loop |
| [`.agents/skills/egm-review/`](.agents/skills/egm-review/SKILL.md) | the EGM review protocol, vendored |
| [`.egm-reports/`](.egm-reports/) | what each review pass reported |
| [`.github/workflows/`](.github/workflows/) | the four checks, as they run |

---

<p align="center">
  <sub>One slice implemented · four checks on every pull request · the records live in <a href=".planning/">.planning/</a>, the model in <a href="spec/model/">spec/model/</a>.<br/>
  Built with ❤ by <a href="https://cyber.merovea.tech">Merovea</a></sub>
</p>
