# Architecture review: SpecFence

- date: 2026-12-22
- target: `.planning/2026-12-21-specfence-architecture.md`
- protocol: adversarial review of the claim set
- **nature: same-context review. The reviewer is the context that wrote the record.**
- **SUPERSEDED 2026-12-22:** a real EGM pass has since run and its reports are in `.egm-reports/pr2/`.
  It found 7 Blockers, 25 Majors and 15 Minors, and the record remains unapproved. Read that, not this.
  This file is kept because it is the review the maintainer accepted as a substitute, and because the
  comparison is instructive: it reached some of the same conclusions and missed B3 entirely.
- This is **not** an EGM Goldfish review. The Goldfish protocol requires a reviewer that did not write
  the change and cannot run in the author's context. This document is a substitute, accepted explicitly
  by the maintainer, and it cannot see the blind spot that made the author write the record this way.

Findings are ranked by what happens if the design ships unchanged.

## Blocker 1 — the approval prompt is inside the trust boundary and is unspecified

The chart's only barrier between an injected read and an exfiltration is a `HumanApproval` node. The record
says approval is bound to a hash of the canonical arguments, single use, with a TTL. It never says **what
the human is shown**.

If the approval UI summarises the call, truncates the body, renders it in Markdown, or lets an LLM write the
prompt, then the injected payload chooses what the approver reads. The approval node then launders the
attack: the approval is cryptographically bound to the real call while the human consented to a description
of it.

Until this is specified, `NoExfilAfterUntrustedRead` is a graph property that holds while the human is
misled. The fix is a rendering rule: the approver sees the exact canonical bytes being approved, as inert
text, with no truncation the approver cannot expand, and the hash they approve is displayed and checked
against the executed call. This is the highest-value change in the record.

## Blocker 2 — capability deprivation names a property without naming a mechanism

"The worker holds no tool credentials and has no outbound network" is the claim the whole enforcement story
rests on. A loopback socket and a session token give **authentication**, not **deprivation**: a worker
process that can open any socket, resolve DNS and reach the internet is not deprived of anything.

The record needs to name the mechanism, because each choice has different failure modes:
- a separate network namespace with no egress route,
- an egress firewall or proxy that only the monitor may pass,
- seccomp or `pledge` restricting `connect` to the loopback address.

Without one of these, the monitor is a suggestion that a compromised worker simply ignores. The token stops
a *different* process speaking to the monitor; it does not stop the worker calling the tool API directly.

## Major 3 — the taint model's soundness rests entirely on label correctness

Graph reachability is sound given correct labels. The residual risk is mislabelling, and the record's own
three-tier scheme produces labels from names and parameter shapes. A tool that reads content but is named
`expand` and takes a `query` parameter can land in tier 2 as `pure`, and a `pure` node launders taint
silently.

This is not fixable by more graph analysis. It is only reduced by (a) never deriving `pure` from a
heuristic — tier 2 and tier 3 should be unable to emit `pure` at all, only `curated` packs may, and
(b) a per-pack test corpus whose expected labels are written by hand.

Worth noting the record already defaults unknown tools to source-and-sink, which is the right instinct; the
gap is that tier 2 can still produce `pure`.

## Major 4 — the catalog lock is checked at start-up but nothing says it is unwritable

The monitor re-checks the catalog hash at session start and denies on mismatch. That is only meaningful if
the lock file is not writable by the process that reads it, or by the worker. A worker with write access to
the lock replaces it and the check passes.

The record needs an ownership and permission rule, and a test that the monitor refuses a lock it can write.

## Major 5 — the shadow pass cannot catch a shared misreading

The differential check compares the Rust verifier against the TLA+ rendering. Both are ours, and a shared
misunderstanding of what an approval node is produces agreement and a false green. This is why the corpus in
#16 must carry hand-written expected verdicts, established before either implementation exists, or the
differential test measures consistency rather than correctness.

## Minor 6 — O(1) is true of the table lookup and false of the guard evaluation

Lookup is a hash of `(state, tool)`. Guard evaluation is linear in argument length, which is bounded, so the
cost is bounded but not constant. The claim should say "bounded", not "O(1)", or a reader will benchmark it
and find the first argument-sized surprise.

## Minor 7 — the state count and budget caps compose

Per-state budgets bound loops, but a chart may carry `S` states each with budget `B`, giving `S * B` tool
calls. The meta-policy must bound their product, not each independently, or the ceiling is not a ceiling.

## Minor 8 — what was checked and found already sound

- Reachability over a taint tag does catch the read-then-send shape across intermediate states, not just
  adjacent pairs, so the simplest exfiltration pattern is genuinely caught.
- Defaulting unknown tools to source-and-sink means a heuristic error costs approval prompts, not exfiltration.
- Compiled caps rather than runtime configuration means a plan cannot negotiate its own ceiling.
- The frozen table as the single artifact avoids the translation gap that a separately authored spec would
  introduce.

## What this review could not do

It cannot supply fresh eyes. Every finding above comes from the same mind that accepted the record's framing,
which is why the approval-prompt gap (Blocker 1) survived four revisions of review feedback from the
maintainer, who caught other things this reviewer wrote and did not catch.
