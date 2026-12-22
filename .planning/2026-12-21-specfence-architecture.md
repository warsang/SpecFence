# SpecFence: architecture record

- status: open, no code written
- opened: 2026-12-21
- scope: this record covers the architecture only. The Rust crates are not written.

## Claim

SpecFence confines an AI agent worker to an execution envelope that is compiled once from a plan,
verified before the worker starts, and then enforced by a deterministic monitor that contains no model
and no network access. Four claims make that up, and each is falsifiable:

1. **The trust root is the tool catalog, not the plan.** The planner may be prompt-injected, so the plan
   is untrusted input to the compiler. Taint labels (`source`, `sink`, `pure`, `approval`) live in a
   human-curated catalog file that the planner cannot write. A compromised planner can compose labeled
   tools badly, but it cannot relabel `read_email` as `pure`, so `NoExfilAfterUntrustedRead` is checked
   against something the attacker does not control.
2. **The monitor holds the capabilities, not just the interception.** The worker process receives no tool
   credentials and no outbound network. It speaks to the watchdog over a loopback socket with a
   per-session token; the watchdog is the only process holding API keys. A middleware that observes tool
   calls but sits next to a worker that can make them itself is advisory, not control flow integrity.
3. **The artifact that is verified is the artifact that executes.** The frozen transition table is the
   single source of truth. A pure-Rust graph verifier checks those exact bytes at every session start.
   The TLA+ specification is generated from the same table and checked in CI as a second opinion.
   Agreement between the two is what catches a bug in either.
4. **Failure is closed and sanitized.** An unknown tool, an unknown state, a malformed argument, an
   exhausted budget or an internal panic all resolve to a deny and one static error code from a closed
   enum. No worker output, stack trace or error text is ever fed back into the planner or the compiler.

## Evidence

What has actually been run, not what is intended.

- **The taint invariant is expressible and the checker catches a violation.** `spec/model/SpecFence.tla`
  models `start -> read_untrusted` setting `tainted`, with two competing successors out of the tainted
  state. Against `SpecFence.Unsafe.cfg` the checker reports
  `Error: Invariant NoExfilAfterUntrustedRead is violated.` with the trace
  `tainted = TRUE / node = "sink" / approved = FALSE`, exit status 12.
- **The safe envelope is accepted.** Against `SpecFence.Safe.cfg`, where `sink` is reachable only through
  the approval node, the checker reports `Model checking completed. No error has been found.`, exit 0,
  with the temporal property `TerminalReachable` also checked over the complete state space.
- **Deadlock is detected without extra configuration.** A model whose only successor leads to a
  state with no enabled action reports `Error: Deadlock reached.`, exit status 11.
- **The checker needs no JVM.** `everystate` 0.4.13 is a pure-Rust binary; 10 consecutive runs of the
  model above took 1.10s total, roughly 110ms each including process start.
- **The harness itself is proven.** `npm run model:red` must exit non-zero and the `spec model` job fails
  if it does not, so a model that silently stopped detecting exfiltration cannot report green.
- **Not yet evidenced:** the Rust graph verifier, the monitor, the catalog schema, the compiler, and the
  differential test between the verifier and the model. None of them exist yet. No EGM pass has been run.

## Diagram

- validated by: not yet. This diagram has not been shown to or validated by the user.

```mermaid
flowchart TD
  U[trusted user prompt] --> P[planner]
  C[catalog: taint labels, pinned] --> KP[watchdog compiler, air-gapped]
  P -- high-level plan --> KP
  KP --> V{graph verifier, pure Rust}
  V -- reject --> H[halt, static error code]
  V -- accept --> F[(frozen transition table)]
  F --> M[deterministic monitor]
  F -. generated .-> T[TLA+ spec]
  T --> X[everystate in CI, no JVM]
  X -. disagrees with V .-> B[bug in one of them]
  W[worker, no credentials, no egress] -- loopback + session token --> M
  M -- holds the keys --> S[tools and outbound side effects]
```

The trust boundary runs between `planner` and `watchdog compiler`: the plan crosses it, the catalog does
not come from the planner, and nothing the worker produces ever crosses back.

## Ceiling and trigger

- **Shortcut: the meta-policy caps are constants compiled into the verifier**, not configuration read at
  runtime. Ceiling: a user with a legitimate run longer than the cap cannot raise it without a rebuild.
  Trigger: the second real workflow that needs more than the compiled budget, at which point the caps
  move to a signed policy file rather than to user-editable config.
- **Shortcut: TLA+ runs in CI only, not at session start.** Ceiling: a chart frozen at runtime is proven
  by the graph verifier alone until the next CI pass. Trigger: the first time a frozen chart is produced
  by a path CI does not exercise, such as a locally regenerated catalog.
- **Shortcut: the EGM protocol is vendored as the skill file and the synthesizer, not the full plugin.**
  Ceiling: a review run in the same context is not an independent review, and the vendored copy cannot
  claim otherwise. Trigger: the first review that reports a Blocker, at which point the full plugin from
  https://egm.dev/install is used so the finding is attributable to a separate context.
- **Shortcut: approval is bound to a hash of the canonicalized call arguments with a single use and a
  short TTL.** Ceiling: a legitimate retry of an identical call needs a second approval. Trigger: the
  first workflow where re-approval blocks the operator, at which point approval covers a bounded batch.

## Walkthrough

This change renders nothing: it is a quality gate, vendored agent protocols, and a planning record, so
there is no interface to drive and no flow to record.

## Closing

Not yet run. No code exists, so the after-code half of the loop has not started, no EGM pass has been
run on an implementation, and the diagram as built does not exist yet.

Open questions this record exists to have shot down, in the order they matter:

1. Is the catalog genuinely outside the planner's influence, or does the plan select catalog entries in a
   way that composes a source-to-sink path the reviewer would call an exfiltration?
2. Does loopback plus a session token actually deprive the worker of egress, or does the worker still
   reach the network through a path the monitor does not see?
3. Is per-state taint sufficient, given that the exfiltration channel is argument values rather than
   states, and what is the cheapest provenance scheme that closes that gap?
4. Does generated TLA+ drift from the frozen table in any way the differential test would miss?
