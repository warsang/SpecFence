# EGM review — independent pass over the architecture record

Target: `.planning/2026-12-21-specfence-architecture.md` on `main` at 06032d2, 221 lines.
Format: consolidated report over stages 5–8. Plugin: the full `egm` plugin, mounted at
`~/.vibe/plugins/egm`, not the vendored protocol text under `.agents/skills/egm-review/`.

## How this pass differs from the earlier ones

`.egm-reports/pr2/` and `.egm-reports/pr3/` are same-context reviews: the protocol text was vendored into the
repository but the plugin was not, so one process read the record and wrote its own findings. The pr3 report
states this plainly and leaves issue #4 open for it.

This pass ran the personas instead. Four reviewers, one process each, each started with no history, no sight
of the record's earlier reviews, and no sight of each other. Each read its own persona definition from
`plugins/egm/.claude-plugin/agents/<persona>.md` and the record from `git show origin/main:`. A fifth process
synthesized the four reports without having written any of them.

That is a genuinely separate context. It is not independence from the *project*: the same session that
started those reviewers had already written code in this repository, and a reviewer whose questions are
chosen by someone who has a stake in the answers is not fully independent. Issue #4 asked for a pass; this
is one, and its residual limitation is stated here rather than left for a reader to infer.

## Reviewers

| Stage | Persona | Headline |
| --- | --- | --- |
| 5 | `zoom_out` | The design budget goes to the speculative half |
| 7 | `design_critic` | Every safety claim reduces to "server identity is trustworthy" |
| 7 | `structural` | Compliance is unfalsifiable: two schemas, neither named |
| 7 | `implementation_readiness` | Nothing tells an implementer what to create first |

## Blockers that survived consolidation

Each was reached independently by the number of reviewers in brackets. A finding three or four of them
reached separately is one finding with several witnesses, not several findings.

**B1 — Deployment, monitor and adversary are undefined.** [3/4] `#L194-L204`. The record states that what is
deployed, what the monitor does and who the adversary is are unanswerable, then specifies the catalog, the
caps, the shadow pass and approval binding as settled. `structural` supplies the aggravating fact: AGENTS.md
scopes the standing review to Claim and Evidence, so `#L149-L221` — where the risks live — sits outside the
reviewed range by construction.

**B2 — The trust root rests on an unauthenticated, self-declared identity.** [1/4 explicit] `#L18-L26`,
`#L54-L68`, conceded at `#L203-L204` and `#L210-L211`. Tier 1 matches on "server identity" and the pin is
built from what the server asserts at install. `zoom_out` and `implementation_readiness` reach the
neighbouring hole from different directions: nothing has a byte-level definition.

**B3 — The verification apparatus does not exist, and its two evidence bullets cannot both hold.** [3/4]
`#L31-L41`, `#L84-L96`. No renderer, no differential corpus, and no schema, encoding or hash for the frozen
table at the time this pass read it; the shadow pass duplicates semantics it concedes cannot catch a shared
bug.

**B4 — No implementable surface, and no numbers.** [3/4] `#L10`, `#L33-L34`, `#L43-L44`, `#L128`,
`#L151-L153`, `#L168-L170`. Four caps named, none valued; canonicalisation named, no algorithm.

**B5 — Two schemas, neither governing.** [1/4] No `Alternatives Considered`, no Problem/Goals/Non-Goals, and
"Not yet evidenced" (`#L102-L106`) sitting inside a slot whose contract is what has been evidenced.

## Where the reviewers disagreed

`implementation_readiness` said "no detail" and `zoom_out` said "inverted altitude". Both are true: detail
exists, and it is unbuildable detail. `zoom_out`'s "four states" is wrong; the model has five node values.
Two reviewers disagreed about the deadlock configuration, which is resolved below.

## The deadlock configuration, settled by measurement

`design_critic` held that the safe model terminates at `done` with nothing enabled, so a third configuration
would report exit 11 rather than exit 0. `structural` and `zoom_out` took the earlier reading that a `Done`
self-loop was what bought the safe pass.

Measured, not argued. On `main` at 06032d2 the model has no `Done` action and both configurations set
`CHECK_DEADLOCK FALSE`. Turning deadlock checking on for the safe configuration exits **11** with
`Error: Deadlock reached.` — the model genuinely stops dead at `done`, and the safe run only ever passed
because the check was off. The branch that became PR #28 adds a `Done` action enabled only at `done`; that
model with `CHECK_DEADLOCK TRUE` exits **0**. Its `SpecFence.Deadlock.cfg` exits **11**, and stops doing so
when the detector is disabled.

So `design_critic` was right about the tree it read, and the earlier reading was right about the branch it
read. The thing neither said plainly is the consequential one: on `main`, the deadlock check was disabled
because the model deadlocks.

## Verdict on issue #4

Delivered, with the limitation above stated. What this pass is not: a review by someone with no stake in the
project. What it is: four reviewers who had never read the record, whose findings were consolidated by a
fifth process that wrote none of them.

## What this pass did not do

It did not review the Rust that landed afterwards. It read the record at 06032d2; the record has since been
revised by PR #28 and again to answer B3 and B5. It did not execute `everystate` for the model claims — the
deadlock measurements above were taken separately, by hand, and are recorded with their exit codes.
