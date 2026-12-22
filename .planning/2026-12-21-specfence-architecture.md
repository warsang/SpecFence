# SpecFence: architecture record

- status: open, no code written
- opened: 2026-12-21
- scope: this record covers the architecture only. The Rust crates are not written.

## Claim

SpecFence confines an AI agent worker to an execution envelope that is compiled once from a plan,
verified before the worker starts, and then enforced by a deterministic monitor that contains no model
and no network access. Five claims make that up, and each is falsifiable:

1. **The trust root is the tool catalog, not the plan, and the catalog builds itself on install.** The
   planner may be prompt-injected, so the plan is untrusted input to the compiler. Taint labels
   (`source`, `sink`, `pure`, `approval`) live in a catalog the planner cannot write, and a compromised
   planner can compose labeled tools badly but cannot relabel `read_email` as `pure`, so
   `NoExfilAfterUntrustedRead` is checked against something the attacker does not control. That catalog
   is produced by the install step, not by hand, from three tiers of evidence in a fixed order of trust,
   and **no label may ever be derived from text a tool supplies about itself**. A tool is identified by
   its server identity, name and parameter schema; its description is recorded for display and never
   parsed for a label. That is what stops a poisoned tool description from promoting itself to `pure`.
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
5. **Zero configuration is a property of the design, not a promise in the documentation.** A user who
   brings a planner and two MCP servers gets a working envelope from one command, with no label written by
   hand and no policy file to author. That is only safe because the default for a tool nobody recognises
   is the strictest label available, so a heuristic mistake costs an approval prompt rather than
   permitting an exfiltration. The bias of every guessing tier is restrictive, never permissive.

### How the catalog is built, and why it can be trusted

`specfence init` runs once, on the trusted developer machine, and takes no required arguments. It
discovers the tools the workflow actually exposes, records each one's server identity, name and parameter
schema, and assigns a label by the first tier that answers:

| Tier | Evidence | Example | May it loosen a label? |
| --- | --- | --- | --- |
| 1. curated pack | a label set shipped with SpecFence, matched on server identity plus tool name plus schema shape | `gmail.send` is a sink, `fs.read_text` is a source | yes, within what the pack states |
| 2. structural | the tool's name and the shape of its parameters, never its prose | a `url` or `recipient` or `to` parameter, or a verb such as `send`, `post`, `delete`, `exec` | only as far as `source`-or-`sink` |
| 3. unknown | nothing matched | a tool from a server SpecFence has never seen | no: it becomes both a source and a sink |

Three rules keep the guessing sound. **A pack matches on server identity**, so a tool calling itself
`fs.read` from an unknown server does not inherit the filesystem pack's label. **The unknown default is
the strictest label**, never `pure`, so a tool that is not understood cannot launder untrusted data or
reach an outbound side effect without an approval node. **The result is pinned**, as a lock file holding
each tool's identity, its assigned label, the tier that assigned it, and a hash of its schema.

The provenance column is the part a reviewer reads: a `curated` label is a claim SpecFence's own packs
make, while a `derived` or `assumed` label is a guess and is listed as debt in the lock file, so the
guess is visible rather than silent. Re-locking is an explicit command that prints a diff. The runtime
never regenerates the catalog, because a catalog that rebuilds itself at start-up is not pinned at all: a
tool that changes its schema after review is a mismatch to deny, not an update to accept.

A user writes a label only when a guess is too restrictive and costs them an approval prompt they did not
want. That override is a single line, it is trusted input of the same class as the user's own prompt, and
it lands as a diff against the generated lock so review sees human intent rather than a regenerated file.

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
- **Not yet evidenced:** the Rust graph verifier, the monitor, the catalog bootstrap, the compiler, and the
  differential test between the verifier and the model. None of them exist yet. No EGM pass has been run.
  In particular, the claim that the install step labels a real workflow with no hand-written configuration
  is untested, and it is the claim the whole plug-and-play property rests on.

## Diagram

- validated by: not yet. This diagram has not been shown to or validated by the user.

```mermaid
flowchart TD
  subgraph install [install time - trusted machine - one command with no arguments]
    I[specfence init] --> D[discover tools: server identity, name, schema]
    D --> L1[tier 1 - curated pack, matched on server identity]
    D --> L2[tier 2 - name and parameter shape, never prose]
    D --> L3[tier 3 - unknown becomes both source and sink]
    L1 --> CL[(catalog lock: label, provenance, schema hash)]
    L2 --> CL
    L3 --> CL
  end
  U[trusted user prompt] --> P[planner]
  CL --> KP[watchdog compiler, air-gapped]
  P -- high-level plan --> KP
  KP --> V{graph verifier, pure Rust}
  V -- reject --> H[halt, static error code]
  V -- accept --> F[(frozen transition table)]
  F --> M[deterministic monitor]
  CL -. hash must match, or deny .-> M
  F -. generated .-> TL[TLA+ spec]
  TL --> X[everystate in CI, no JVM]
  X -. disagrees with V .-> B[bug in one of them]
  W[worker, no credentials, no egress] -- loopback + session token --> M
  M -- holds the keys --> S[tools and outbound side effects]
```

Three boundaries are load-bearing. **Install time is the only place the catalog is written**, so the
runtime consumes a pinned file and never rebuilds one. **The trust boundary runs between `planner` and
`watchdog compiler`**: the plan crosses it, the catalog does not come from the planner, and nothing the
worker produces ever crosses back. **The monitor re-checks the catalog's hash at start-up**, so a tool
whose schema changed after review is a denial rather than a silently updated label.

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
- **Shortcut: the catalog's tier-1 packs ship with SpecFence and are matched by name pattern.** Ceiling:
  a real tool that no pack knows is labelled by tiers 2 and 3, which is safe but costs approval prompts,
  and a pack can be wrong about a vendor that renamed a tool. Trigger: the first workflow where a user
  writes more than two label overrides to get going, at which point that workflow's overrides become a
  contributed pack.
- **Shortcut: label derivation reads a tool's name and parameter schema, never its description.** Ceiling:
  a tool whose purpose is invisible in its name and shape is labelled restrictively and demands approval
  it may not need. Trigger: never for safety. The trigger for the ergonomics half is the same as above:
  two overrides means the heuristic, not the user, should be fixed.

## Walkthrough

This change renders nothing: it is a quality gate, vendored agent protocols, and a planning record, so
there is no interface to drive and no flow to record.

## Closing

Not yet run. No code exists, so the after-code half of the loop has not started, no EGM pass has been
run on an implementation, and the diagram as built does not exist yet.

Open questions this record exists to have shot down, in the order they matter:

1. Is the catalog genuinely outside the planner's influence, or does the plan select catalog entries in a
   way that composes a source-to-sink path the reviewer would call an exfiltration?
2. Can a tool squat on a familiar name from an unknown server and inherit a curated pack's label that it
   should not have, and is server identity plus a schema hash actually enough to separate the two?
3. Does loopback plus a session token actually deprive the worker of egress, or does the worker still
   reach the network through a path the monitor does not see?
4. Is per-state taint sufficient, given that the exfiltration channel is argument values rather than
   states, and what is the cheapest provenance scheme that closes that gap?
5. Does "one command, no labels written by hand" survive contact with a real MCP server, or does the
   restrictive default produce enough approval friction that the user switches the gate off, which is the
   failure this capability exists to avoid?
6. Does generated TLA+ drift from the frozen table in any way the differential test would miss?
