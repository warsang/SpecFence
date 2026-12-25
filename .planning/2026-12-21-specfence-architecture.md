# SpecFence: architecture record

- status: open, and the architecture is not approved. The first implementation slice exists: issues #7/#8
  landed `src/spec.rs`, the transition table with its validation and its canonical hash. Its own record is
  `.planning/2026-12-25-spec-table.md`. The compiler, verifier, monitor, catalog bootstrap and differential
  run are still design.
- EGM: run 2026-12-23 with the full plugin (`google/elephant-goldfish-model` 0.2.0), stages 5 to 8, each
  reviewer in a fresh context with no drafting history. Findings are in `.egm-reports/pr2/`:
  `consolidated_review_report.md` for stages 5 to 7 and `intermediate_zoom_out_report.md` for the stage 8
  audit that folded them. The vendored copy under `.agents/skills/egm-review/` is still the protocol text
  and one synthesizer, not a runnable plugin, which is why the pass used the full plugin.
- opened: 2026-12-21
- scope: this record covers the architecture. The `spec` module exists (#7/#8) and is described by
  `.planning/2026-12-25-spec-table.md`; everything else written here, from the catalog and the compiler to
  the monitor, the shadow pass and the caps, is a design claim with no implementation behind it yet.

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
3. **The artifact that is verified is the artifact that executes, and the check happens where the chart is
   born.** Charts are compiled per session on live agent services, so no pipeline outside the service sees
   most of them. The gate is therefore the pure-Rust graph verifier running in-process at session start
   against the exact bytes of the frozen transition table, bounded by the state and depth caps. The model
   checker is not a gate on a running session and is not in its path: the same table is rendered to TLA+
   and checked again in the two places that cost a live session nothing — a shadow pass over a sampled
   fraction of sessions after the decision has already been made, where a disagreement with the graph
   verifier raises an alarm and can quarantine, and a differential run over a chart corpus whenever the
   compiler or verifier changes.
   Independent agreement between the two is what catches a bug neither of them shares. A bug they share is
   invisible to the differential check and rests on the corpus instead; the runtime never waits for it.
4. **Failure is closed and sanitized.** A tool the frozen table does not hold, a state with no enabled
   action, a malformed argument, an exhausted budget or an internal panic all resolve to a deny and one
   static error code from a closed enum. No worker output, stack trace or error text is ever fed back into
   the planner or the compiler.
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
| 3. unrecognised at install | nothing matched at install time | a tool from a server SpecFence has never seen | no: it becomes both a source and a sink |

Three rules keep the guessing sound. **A pack matches on server identity**, so a tool calling itself
`fs.read` from an unknown server does not inherit the filesystem pack's label. **The unrecognised default is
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
- **Deadlock is detected when the check is left on.** Run outside this repository with `CHECK_DEADLOCK`
  enabled, a model whose only successor leads to a state with no enabled action reports
  `Error: Deadlock reached.`, exit status 11. Neither committed config reproduces it: both set
  `CHECK_DEADLOCK FALSE`, and the safe model terminates in a state with no enabled action, so this bullet
  is `not run` from this tree until a third config lands with the check on.
- **The checker needs no JVM.** `everystate` 0.4.13 is a pure-Rust binary; 10 consecutive runs of the
  model above took 1.10s total, roughly 110ms each including process start.
- **The harness itself is proven.** The `spec model` job fails unless `npm run model:red` exits 12 and
  names `NoExfilAfterUntrustedRead`, so a missing binary, a usage error or a deadlock can no longer pass
  for a detected violation, and a model that stopped detecting exfiltration cannot report green.
- **The first implementation slice exists.** `src/spec.rs` holds the transition table, its validation and
  its canonical hash (#7/#8); `.planning/2026-12-25-spec-table.md` is that slice's record, including the
  independent review of it and what the review left open. Everything in the next bullet is what that slice
  does not do.
- **Not yet evidenced:** the Rust graph verifier, the monitor, the catalog bootstrap, the compiler, and the
  differential test between the verifier and the model. None of them exist yet. The EGM pass over this
  record has run; no EGM pass has been run on an implementation.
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
  subgraph session [every session start - in process - bounded by the caps]
    U[trusted user prompt] --> P[planner]
    P -- high-level plan --> KP[watchdog compiler, air-gapped]
    CL --> KP
    KP --> KH{catalog hash still matches?}
    KH -- no --> DN[deny CATALOG_MISMATCH]
    KH -- yes --> GV{graph verifier, pure Rust}
    GV -- reject --> H[halt on a static error code]
    GV -- accept --> F[(frozen transition table)]
  end
  F --> M[deterministic monitor]
  W[worker, no credentials, no egress] -- loopback + session token --> M
  M -- holds the keys --> S[tools and outbound side effects]
  F -. sampled copy, after the decision .-> SH[shadow pass: TLA+ model checker, pure Rust]
  SH -. disagrees with the graph verifier .-> AL[critical alarm and quarantine]
```

Four things are load-bearing. **Install time is the only place the catalog is written**, so the runtime
consumes a pinned file and never rebuilds one. **The trust boundary runs between `planner` and `watchdog
compiler`**: the plan crosses it, the catalog does not come from the planner, and nothing the worker
produces ever crosses back. **Every session compiles its own chart on the service that runs it**, so the
gate has to run there too, in-process and bounded by the caps; nothing in the session path shells out to a
model checker or waits on any pipeline. **The shadow pass reads a copy of the frozen table after the
decision**, sampled rather than exhaustive, which is the only reason it can afford to be slow, and its
disagreement is an alarm rather than a per-session delay.

## Ceiling and trigger

- **Shortcut: the meta-policy caps are constants compiled into the verifier**, not configuration read at
  runtime. Ceiling: a user with a legitimate run longer than the cap cannot raise it without a rebuild.
  Trigger: the second real workflow that needs more than the compiled budget, at which point the caps
  move to a signed policy file rather than to user-editable config.
- **Shortcut: the model checker runs as a shadow pass, never as the gate.** Ceiling: the gate that admits a
  session is the graph verifier alone, so a bug the verifier shares with its own TLA+ rendering is invisible
  to a differential check and rests on the corpus instead. Trigger: the first shadow disagreement in
  production, at which point the sampled fraction rises.
- **Shortcut: the shadow pass samples live sessions rather than checking all of them.** Ceiling: a shape
  that only occurs outside the sample is found late or not at all, and a rare chart may never be sampled.
  Trigger: the first disagreement, or a deployment whose sensitivity justifies checking every session,
  which is a compiled per-deployment setting rather than a per-plan option a planner could influence.
- **Shortcut: the EGM protocol is vendored as the skill file and the synthesizer, not the full plugin.**
  Ceiling: a review run in the same context is not an independent review, and the vendored copy cannot
  claim otherwise. Trigger: the first review that reports a Blocker, at which point the full plugin from
  https://egm.dev/install is used so the finding is attributable to a separate context. Fired on
  2026-12-23: that pass reported Blockers, so the full plugin was installed and run in separate contexts.
- **Shortcut: approval is bound to a hash of the canonicalized call arguments with a single use and a
  short TTL.** Ceiling: a legitimate retry of an identical call needs a second approval. Trigger: the
  first workflow where re-approval blocks the operator, at which point approval covers a bounded batch.
- **Shortcut: the catalog's tier-1 packs ship with SpecFence and match on server identity plus tool name
  plus schema shape.** Ceiling: a real tool that no pack knows is labelled by tiers 2 and 3, which is safe
  but costs approval prompts, and a pack can be wrong about a vendor that renamed a tool. Trigger: the
  first workflow where a user writes more than two label overrides to get going, at which point that
  workflow's overrides become a contributed pack.
- **Shortcut: label derivation reads a tool's name and parameter schema, never its description.** Ceiling:
  a tool whose purpose is invisible in its name and shape is labelled restrictively and demands approval
  it may not need. Trigger: never for safety. The trigger for the ergonomics half is the same as above:
  two overrides means the heuristic, not the user, should be fixed.

## Walkthrough

This change renders nothing: it is a quality gate, vendored agent protocols, and a planning record, so
there is no interface to drive and no flow to record.

## Closing

The record is still open, and the reason has not changed: the EGM pass over it on 2026-12-23 is recorded in
`.egm-reports/pr2/` and raised open Blockers, and the two decisions below are unanswered. Every reviewer in
that pass ran in a fresh context with no drafting history, so the pass was independent.

What has changed is what exists behind the design. The after-code half of the loop has started on one
slice: #7/#8 landed the transition table and its hash, and `.planning/2026-12-25-spec-table.md` is that
slice's record, carrying the independent review of it and the three decisions that review leaves open. The
diagram above is still the design rather than the system as built, so a built diagram belongs to this
record's next pass rather than to this one.

### Decisions needed before the next pass

Neither of these is answerable from the record, and everything in the catalog, shadow-pass and caps
material is downstream of them.

- **What is deployed, and what does the monitor do?** Is SpecFence a runtime the agent runs inside, or a
  component an existing agent framework calls? What are the monitor's inputs, the state it keeps, and its
  rule for arguments? The record specifies three catalog tiers in a table and the enforcing component in
  one sentence.
- **Who is the adversary?** Can it install or name a server, choose the plan, supply tool descriptions, or
  talk to the worker? The answer decides whether the catalog is the trust root or decoration.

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
6. Does the TLA+ rendering drift from the frozen table in a way both the shadow pass and the corpus run
   would miss, and what fraction of live sessions must be sampled before a disagreement is likely to be
   seen at all rather than after the fact?
