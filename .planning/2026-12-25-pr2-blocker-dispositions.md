# Dispositions for the seven Blockers PR #2 merged with

## Claim

Every Blocker in `.egm-reports/pr2/consolidated_review_report.md` now has a disposition. Two are closed by
work already pushed, three are settled by the maintainer's ruling recorded here, and two are closed by
prose this branch specifies but deliberately does not apply, because PR #28 rewrites the same record.

This record exists because PR #27's own body says it must not merge before these are decided, and PR #2
merged with all seven open.

## Evidence

- **B6, deadlock evidence — fixed by PR #28, measured.** On `origin/main`, `spec/model/SpecFence.tla` has no
  `Done` action and both configs set `CHECK_DEADLOCK FALSE`. Turning deadlock checking on for the safe
  model exits **11** with `Error: Deadlock reached.`: the model really does stop dead at `done`. PR #28 adds
  a `Done` action enabled only at `done`, and its safe model with `CHECK_DEADLOCK TRUE` exits **0**. Its
  `SpecFence.Deadlock.cfg` (`TrapSpec`, `CHECK_DEADLOCK TRUE`) exits **11** and stops doing so when the
  detector is disabled, which is the committed, checkable command B6 asked for. B6's premise was right and
  #28 is its fix.
- **B2, label algebra — partly closed by PR #29.** A tool that both reads and carries out is now
  `catalog::Verdict::Deny`, with a fixture, and the model gains `DualCall`/`DenyDualCall`. The lattice
  itself is issue #25 and stays open; PR #29's record says so rather than assuming it.
- **B7, the model proves a toggle — partly closed.** The model remains a five-state design artifact. PR
  #28's ceiling states that, so the record no longer implies more than the artifact shows. Restating the
  Evidence bullets it is cited for is #28's remaining prose work.
- **B1 and B4 — closed by #28.** The record calls one process "the only process holding API keys" (line 29) and
  the diagram labels a `watchdog compiler, air-gapped` (line 125) while claim 2 says the worker has "no
  network access" (line 16). Ruling: name the two roles separately and name the isolation primitive.
  Compiler: holds no credentials and has no network. Monitor: holds the credentials and drives egress.
  Worker: reaches the monitor over loopback only, inside a namespace with egress denied and
  `seccomp`-filtered syscalls. Both roles get their own label in the diagram, and claim 2 stops asserting a
  property that no mechanism names.
- **B3 — closed on top of #28.** Lines 24-26 forbid labelling from text a tool supplies, then
  key tier 2 on the tool name and parameter names, which the server chooses. Ruling: narrow the invariant to
  descriptions and state the residual risk. The invariant becomes "no label is derived from a tool's
  description", and the record says in the same paragraph that a server naming an exfiltration tool
  `notes.lookup(query, id)` is labelled a source, that a source needs no approval node, and that tier 1 on a
  launch artifact digest is the intended narrowing rather than the current one.
- **B5 — closed on top of #28.** Ruling: write the section now, closing B5 and issue #26 together. It
  costs five rejected designs against the two novel bets: OPA/Cedar hand-authored policy; restrictive use of
  MCP tool annotations; OS or container isolation; OAuth scope downscoping; and an interpreter with a
  monitor.

## Diagram

validated by: not yet

```mermaid
flowchart LR
  B1[B1 two roles] --> R1[name compiler, monitor, worker]
  B4[B4 no mechanism] --> R1
  B3[B3 self-declared names] --> R2[narrow to descriptions, state risk]
  B5[B5 no alternatives] --> R3[add Rejected Alternatives]
  B2[B2 label algebra] --> R4[#29 denies the dual call; lattice is #25]
  B6[B6 deadlock] --> R5[#28: Done action plus Deadlock.cfg, measured]
  B7[B7 toggle] --> R6[#28 ceiling states the ceiling]
```

## Ceiling and trigger

The ceiling is that this record decides and specifies; it does not apply the four prose changes. Applying
them on top of PR #28 is deliberate: #28 already rewrites `2026-12-21-specfence-architecture.md`, and two
branches editing one record is how a decided sentence gets lost in a conflict resolution.

Trigger: the moment PR #28 merges, the four edits land in a single follow-up commit, and this record's
Closing names that commit instead of describing it.

A second ceiling: B3's narrowing leaves tier 2 keyed on a name the server chooses. That residual risk is
stated rather than closed, and it closes when tier 1 keys on a launch artifact digest, which PR #30's
`ArtifactDigest` is the first half of.

## Walkthrough

The change renders nothing. It adds one planning record and edits no interface, so no flow is driven and no
browser walk applies. Driven: not applicable. Recorded: not applicable.

## Closing

The independent pass this project was waiting for exists now, and it reviewed the architecture record rather
than this decision log. So this record is still not a review result — it is a decision log — and its own
after-code half remains not run.

All four prose edits have landed. #28 merged first and had already named the compiler and the monitor
separately and spelled out the isolation primitives — a network namespace whose only interface is loopback, a
unix domain socket with no TCP listener anywhere, and a seccomp filter denying `socket(2)` for `AF_INET` and
`AF_INET6` — which closes B1 and B4. With #28 in, the record stopped moving, so B3 and B5 were applied on top
of it: the label invariant is narrowed to tool descriptions with the residual risk stated in the same
paragraph, and a `## Rejected alternatives` section costs OPA/Cedar, restrictive MCP annotations, OS
isolation, OAuth scope downscoping and an interpreter-with-monitor.

An independent pass — four reviewers in fresh contexts, consolidated by a fifth that wrote none of their
findings — is recorded in `.egm-reports/independent/consolidated_review_report.md`. It is independent of the
record, and not independent of the project; that report says so.

One item this record does not decide, raised by the re-apply of PR #30: `CATALOG_UNSTABLE_PACK`, refusing one
pack id at two versions, is a resolution rule that issue #25 says the maintainer owns. It stays as shipped
until #25 rules, and if "the later version wins" is the ruling, that refusal is the first thing to go.
