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
- EGM, third pass: run 2026-12-24 in one context by an agent that did not write this record, with the stage 5
  to 8 lenses and no reviewer personas, no plugin and no subagent tool. That is a single review, not a Goldfish
  review, and it says so. Findings are in `.egm-reports/pr3/consolidated_review_report.md`, and the scope pass
  that follows it in `.egm-reports/pr3/ponytail_scope.md`.
- opened: 2026-12-21
- scope: this record covers the architecture. The `spec` module exists (#7/#8) and is described by
  `.planning/2026-12-25-spec-table.md`; everything else written here, from the catalog and the compiler to
  the monitor, the shadow pass and the caps, is a design claim with no implementation behind it yet.

## Claim

SpecFence confines an AI agent worker to an execution envelope that is compiled once from a plan,
verified before the worker starts, and then enforced by a deterministic monitor. Two components do that and
they have opposite properties: the **compiler** turns the plan into the table, holds no credentials and reaches
no network, while the **monitor** holds the tool credentials and is the only egress the worker has. Five claims
make that up, and each is falsifiable:

1. **The trust root is the tool catalog, not the plan, and the catalog builds itself on install.** The
   planner may be prompt-injected, so the plan is untrusted input to the compiler. Taint labels
   (`source`, `sink`, `pure`, `approval`) live in a catalog the planner cannot write, and a compromised
   planner can compose labeled tools badly but cannot relabel `read_email` as `pure`, so
   `NoExfilAfterUntrustedRead` is checked against something the attacker does not control. That catalog
   is produced by the install step, not by hand, from three tiers of evidence in a fixed order of trust,
   and **no label may ever be derived from a tool's description**. That is the invariant, and it is
   narrower than an earlier draft of this record made it sound: a tool is identified by its server
   identity, name and parameter schema, and all three are text the server chooses. So a server that names
   an exfiltration tool `notes.lookup(query, id)` is labelled a source, a source needs no approval node,
   and the graph stays green while data leaves. Keying tier 1 on a launch artifact digest is the narrowing
   that closes this, and it is not built: #10 carries the digest type and nothing in the framework hashes a
   schema yet. The residual risk is stated here rather than hidden behind a rule that reads stronger than
   it is.
2. **The monitor holds the capabilities, not just the interception.** The worker process receives no tool
   credentials and no outbound network, and the primitives that make that true are named rather than implied:
   the worker runs in its own network namespace whose only interface is loopback, it reaches the monitor over
   a **unix domain socket with no TCP listener anywhere in the session**, and a seccomp filter denies
   `socket(2)` for `AF_INET` and `AF_INET6`, so a worker that ignores its brief and tries to dial out fails at
   the syscall rather than at a proxy. The monitor is the only process holding API keys and the only one that
   reaches a tool. A middleware that observes tool calls but sits next to a worker that can make them itself
   is advisory, not control flow integrity. This replaces the earlier "loopback socket", which was the same
   claim in a form that could not be true: loopback is a network.
3. **The artifact that is verified is the artifact that executes, and the check happens where the chart is
   born.** A chart is one compiled envelope: the frozen transition table plus the entry state, the terminal set
   and the per-state budgets, which is the unit the verifier reads and the monitor executes. Charts are
   compiled per session on live agent services, so no pipeline outside the service sees most of them. The
   gate is therefore the pure-Rust graph verifier running in-process at session start against the exact bytes
   of the frozen transition table, bounded by the state and depth caps. The model checker is not a gate on a
   running session and is not in its path: the same table is rendered to TLA+ and checked again in the two
   places that cost a live session nothing — a shadow pass over sessions after the decision has already been
   made, where a disagreement with the graph verifier raises an alarm and can quarantine, and a differential
   run over a chart corpus whenever the compiler or verifier changes. **Strict mode is the default**: every
   session is re-checked synchronously unless a deployment opts out into sampling, because a shape that only
   occurs outside the sample is found late or never.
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

### Revision under way: claim 4's no-return rule was rejected

The user answered the four diagram decisions on 2026-12-24. Decision 4 — "nothing flows back: no worker output,
stack trace or raw error reaches the planner or the compiler" — was rejected and sent back to a design revision
rather than straight to a redraw, on the ground that an agent loop has to branch on what a tool returned. Claim 4
therefore stands as written only for the half that is not in dispute: a failure, a panic, a malformed argument or
an exhausted budget returns one static code from a closed enum, never free text.

The candidate revision, which is not approved and is not in the claims above:

- **Results return, text does not.** A tool's declared result type, named in the frozen table, is the only thing
  that crosses back. Worker stdout, stderr, stack traces and transport errors never do, which is what the old
  sentence was protecting.
- **The planner stays untrusted, so nothing is granted by returning a result to it.** A result re-enters planning
  as labelled data, and the next plan is compiled and verified from scratch, exactly like a first plan. The loop
  is a sequence of verified envelopes, not one envelope extended by an unverified continuation.
- **A result that reaches a sink's arguments is a tainted argument, not a tainted state.** This is the gap the
  record already names against per-state taint: the verifier sees a legal `source -> approval -> sink` chart while
  the injected instruction travels inside an argument value. So an argument derived from a result must carry its
  provenance into the call hash that approval binds to (issue #19), and the approval prompt must render that
  argument **unelided and in the tool's declared shape**: an approval cannot be spent while any derived value is
  collapsed, truncated or summarised. Without that, approval becomes the click that authorises whatever arrived.
- **Bounded at the boundary.** Results are size-capped and depth-capped like plans, are never templated or
  evaluated, and a result that exceeds its declared shape is denied with a code from the closed enum rather than
  truncated. If that adds a member, it is added to issue #17's enum deliberately and in that one place; an enum
  that grows by sentence is not closed.

`.egm-reports/pr3/claim4_revision.md` records the EGM pass over that revision. It is a revision, not a redraw:
claims 1, 2, 3 and 5 are untouched. The decision goes back to the user before any code depends on it.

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
  models `start -> read_untrusted` setting `tainted`. The safe specification offers that state one successor,
  through `RequestApproval`, and the unsafe one offers `SendFromTainted` instead, so the pair differs by the
  approval node and not by a nondeterministic choice. Against `SpecFence.Unsafe.cfg` the checker reports
  `Error: Invariant NoExfilAfterUntrustedRead is violated.` with the trace
  `tainted = TRUE / node = "sink" / approved = FALSE`, exit status 12.
- **The safe envelope is accepted, and it does not deadlock.** Against `SpecFence.Safe.cfg`, where `sink` is
  reachable only through the approval node and the terminal `done` state stutters through `Done`, the checker
  reports `Model checking completed. No error has been found.`, exit 0, with
  `CHECK_DEADLOCK TRUE` and the temporal property `TerminalReachable` both checked over the complete state
  space. The stutter is what makes the check meaningful: without it the safe model ends in a state with no
  enabled action, and a deadlock check could only be left off.
- **Deadlock is detected from this tree.** `TrapSpec` offers one successor, into a `trap` state with no
  enabled action, and `npm run model:deadlock` runs it with `CHECK_DEADLOCK TRUE`: the checker reports
  `Error: Deadlock reached.`, exit status 11. The `spec model` job requires that status and that line, so a
  checker that stopped reporting deadlocks can no longer pass. All three configurations now set
  `CHECK_DEADLOCK TRUE`; the safe one passes because `Done` stutters at the terminal.
- **The checker needs no JVM.** `everystate` 0.4.13 is a pure-Rust binary; 10 consecutive runs of the
  model above took 1.10s total, roughly 110ms each including process start.
- **The harness itself is proven.** The `spec model` job fails unless `npm run model:red` exits 12 and
  names `NoExfilAfterUntrustedRead`, so a missing binary, a usage error or a deadlock can no longer pass
  for a detected violation, and a model that stopped detecting exfiltration cannot report green. It also
  requires exit 0 and the line `No error has been found` from the safe model, so an exploration that stopped
  early no longer reads as a pass, and exit 11 with `Error: Deadlock reached` from the trap model.
- **The first implementation slice exists.** `src/spec.rs` holds the transition table, its validation and
  its canonical hash (#7/#8); `.planning/2026-12-25-spec-table.md` is that slice's record, including the
  independent review of it and what the review left open. Everything in the next bullet is what that slice
  does not do.
- **Not yet evidenced:** the Rust graph verifier, the monitor, the catalog bootstrap, the compiler, and the
  differential test between the verifier and the model. None of them exist yet. The EGM pass over this
  record has run; no EGM pass has been run on an implementation.
  In particular, the claim that the install step labels a real workflow with no hand-written configuration
  is untested, and it is the claim the whole plug-and-play property rests on.

## Rejected alternatives

Two bets are novel here: a catalog that builds itself and pins on a digest, and a graph verifier that runs
in-process before a worker starts. Both are only defensible against the things they could have been.

**A hand-authored policy in OPA or Cedar.** The strongest of the alternatives, and the one this design
borrows its shape from: a policy engine already exists, is audited, and has an evaluator people trust.
Rejected because the artifact would be a policy a human writes per deployment, and the failure mode here is
precisely a human writing one more line than they meant to. SpecFence's claim is that the envelope is
derived from the plan rather than reviewed by a person; an OPA policy is reviewed by a person by
construction. If that derivation turns out to be as error-prone as a policy, OPA wins, and the trigger for
reconsidering is a chart whose derived table disagrees with what a competent operator would have written.

**Restrictive use of MCP tool annotations.** Free — the protocol already carries read-only and destructive
hints. Rejected because they are the exact thing claim 1 forbids trusting: text a server supplies about
itself. Using them restrictively (a hint may only make a label stricter, never looser) is defensible and is
what tier 2 already does with names and shapes; it cannot be the trust root, because a server that lies
about its tool is the threat model.

**OS or container isolation instead of a monitor.** This is a solved problem, and the strongest competing
answer to the egress half: no bespoke monitor needed if the worker is confined well enough. Rejected as
insufficient rather than wrong: isolation bounds what the worker can reach, not what it does with a tool the
monitor grants it. A perfectly confined worker can still be talked into calling `send_email` with the wrong
recipient. Isolation is adopted where it helps (the network namespace and the seccomp filter in claim 2);
it does not replace the graph.

**OAuth scope downscoping per tool.** Also mostly free, and already what a well-built MCP deployment does.
Rejected as necessary but not sufficient for the same reason as isolation: scope says which tools may be
called, not in what order relative to a read of untrusted data. The exfiltration property is a property of
the sequence, and no per-tool scope expresses a sequence.

**An interpreter with a monitor, no compilation.** The simplest architecture on the table: run a reference
monitor beside the worker and check each step at runtime, with no frozen table and no verifier. Rejected
because it makes every check a runtime cost and, more importantly, because a monitor that decides step by
step has no artefact to verify before the session starts. The claim being made is about what is checked
*before* the worker runs; an interpreter can only check after each step, which is a different and weaker
property.

What none of these alternatives is claimed to be worse at: cost. A policy engine, OS isolation and OAuth
scopes all exist today and all cost less to operate than this. The bet is that none of them can state the
property this project exists to state.

## Diagram

- validated by: the user, 2026-12-24, decision by decision rather than as a picture:
  - decision 1, the planner/compiler trust boundary and the catalog built outside the planner's reach:
    **approved as stated**;
  - decision 2, the monitor holds the credentials and the worker has no network: **approved on condition that
    the primitive is named now**, which is the network namespace, the unix domain socket and the seccomp filter
    in claim 2, and the matching ceiling entry;
  - decision 3, the in-process verifier is the only gate and the model checker is a shadow pass: **approved, with
    strict mode as the default** so every session is re-checked synchronously unless a deployment opts out into
    sampling;
  - decision 4, nothing flows back: **rejected**, and sent to the revision under the Claim rather than redrawn.
  The diagram is therefore validated in three parts and one part short: no code may depend on decision 4 until the
  revision is approved.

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
    P -- high-level plan --> KP[compiler: no credentials, no network]
    CL --> KP
    KP --> KH{catalog hash still matches?}
    KH -- no --> DN[deny CATALOG_MISMATCH]
    KH -- yes --> F[(frozen transition table, canonical hash)]
    F --> GV{graph verifier, pure Rust}
    GV -- reject --> H[halt on a static error code]
    GV -- accept --> OK[session admitted]
  end
  F --> M[monitor: holds the keys, sole egress]
  W[worker: loopback-only netns, seccomp denies AF_INET] -- unix socket + session token --> M
  M -- holds the keys --> S[tools and outbound side effects]
  F -. copy after the decision, strict mode by default .-> SH[shadow pass: TLA+ model checker, pure Rust]
  SH -. disagrees with the graph verifier .-> AL[critical alarm and quarantine]
```

Six things are load-bearing. **Install time is the only place the catalog is written**, so the runtime
consumes a pinned file and never rebuilds one. **The trust boundary runs between `planner` and `compiler`**:
the plan crosses it, the catalog does not come from the planner, and nothing the worker
produces ever crosses back. **Every session compiles its own chart on the service that runs it**, so the
gate has to run there too, in-process and bounded by the caps; nothing in the session path shells out to a
model checker or waits on any pipeline. **The table is frozen by the compiler and verified after it is
frozen**, so the bytes the verifier reads are the bytes the monitor executes; the verifier never accepts a
table that is then built. **The compiler and the monitor are separate components with opposite properties**:
the compiler has no credentials and no network, the monitor has both, and that split is what makes claim 2 a
statement about capability rather than about logging. **The shadow pass reads a copy of the frozen table after the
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
- **Shortcut: strict mode checks every session synchronously, and sampling is an opt-out.** Ceiling: a
  deployment that pays the latency pays it on every session, so a slow chart costs throughput rather than one
  late alarm. Trigger: a deployment whose measured p99 session latency crosses its own budget, at which point
  it opts into sampling at a fraction it has measured rather than guessed. The switch is a compiled
  per-deployment setting, never a per-plan option a planner could influence.
- **Shortcut: a returning result costs one verification and up to one approval per turn.** Ceiling: a ten-turn
  loop is ten compiled envelopes and up to ten approvals, and that friction is the failure mode claim 5 exists to
  avoid. Trigger: the first workflow abandoned because of the approval count, at which point approval covers a
  bounded batch declared in the chart's turn budget, never a weaker per-call check. Registered here because the
  revision under the Claim creates the loop; nothing else in this record is billed per turn.
- **Shortcut: the worker is deprived of egress by a network namespace, a unix socket and a seccomp filter**,
  rather than by a proxy the worker is asked to obey. Ceiling: a deployment that cannot create a namespace or
  install a seccomp profile has capability deprivation on paper only, and the monitor's only real guarantee is
  then the credentials it holds. Trigger: the first supported deployment that cannot use both primitives, at
  which point the record states which half of claim 2 that deployment does not get.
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
  the name and the schema are still text the server chooses, so this does not stop a server that calls an
  exfiltration tool something innocuous; it only stops the cheapest version of that attack, which is
  writing it in the description. A tool whose purpose is invisible in its name and shape is labelled
  restrictively and demands approval it may not need. Trigger for the safety half: the first catalog
  entry whose label and whose schema disagree, at which point tier 1 moves onto a launch artifact digest.
  Trigger for the ergonomics half is the same as above: two overrides means the heuristic, not the user,
  should be fixed.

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

The third pass, on 2026-12-24, is recorded in `.egm-reports/pr3/`. It ran in one context, with no reviewer
personas, no plugin and no subagent, so it is a single review and not a Goldfish review, and it is not counted
as one here. Its findings are checkable even so, and the record's own defects were fixed rather than listed:
the component that enforces is no longer named two ways with opposite properties, the diagram no longer freezes
the table after the verifier has accepted it, the evidence bullet no longer claims two competing successors
where each specification offers one, and the deadlock bullet is reproducible from this tree instead of `not
run`. The pass still returns **not approved**: the two questions below are unanswered, and the label algebra,
the tier-2 derivation rule, the worker's egress primitive and the scope of what the model proves are open in it
as Blockers. `.egm-reports/pr3/ponytail_scope.md` then orders the work: the table and the verifier before the
catalog, the catalog before the compiler, the second opinion after the table is frozen, and the transport last.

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
