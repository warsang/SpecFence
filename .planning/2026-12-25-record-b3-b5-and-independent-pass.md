# Answer B3 and B5 in the record, and record a genuinely separate review

## Claim

Two Blockers from PR #2's review are closed in the architecture record rather than only decided, and the
independent pass issue #4 asked for now exists as an artifact a reader can check instead of a claim in a
conversation.

## Evidence

- **B3 is closed by narrowing the invariant.** The record said no label may be derived from text a tool
  supplies, then keyed tier 2 on the tool name and parameter schema, which the server also supplies. It now
  says `no label may ever be derived from a tool's description` and, in the same paragraph, that a server
  naming an exfiltration tool `notes.lookup(query, id)` is labelled a source, that a source needs no approval
  node, and that the graph therefore stays green while data leaves. The ceiling bullet that used to read
  "Trigger: never for safety" now names the trigger that would move tier 1 onto a launch artifact digest.
- **B5 is closed by writing the section.** `## Rejected alternatives` costs OPA/Cedar, restrictive MCP
  annotations, OS or container isolation, OAuth scope downscoping, and an interpreter with a monitor, against
  the two novel bets, and says which of them is strongest and why it loses. That also closes issue #26.
- **B1 and B4 needed no edit here.** PR #28 had already named the compiler and the monitor as separate roles
  and spelled out the primitives: a network namespace whose only interface is loopback, a unix domain socket
  with no TCP listener anywhere, and a seccomp filter denying `socket(2)` for `AF_INET` and `AF_INET6`.
- **The independent pass is real and its limit is written down.** Four reviewers, one process each, started
  with no history of the record and no sight of each other or of the earlier reviews; a fifth consolidated
  them without having written any of the findings. The report says plainly that this is independent of the
  record and not independent of the project.

## Diagram

validated by: not yet

```mermaid
flowchart LR
  R[architecture record] --> B3{labels from a tool's own text?}
  B3 -- "was: forbidden in general" --> N["now: forbidden for descriptions, risk stated"]
  R --> B5{are alternatives costed?}
  B5 -- "was: one strawman clause" --> A["now: five alternatives, each costed"]
  P["four reviewers, fresh contexts"] --> S["fifth synthesizes"]
  S --> E[".egm-reports/independent/"]
```

## Ceiling and trigger

The ceiling is that B3 is narrowed, not solved. Tier 2 still keys on a name and a schema the server chooses,
so the residual risk is stated in the record rather than removed.

Trigger: the first catalog entry whose assigned label disagrees with what its schema actually does, at which
point tier 1 moves onto the launch artifact digest and `ArtifactDigest` stops being shape-checked only.

A second ceiling: the independent pass reviewed the record at 06032d2 and did not review the Rust that landed
afterwards.

Trigger: the first change to the verifier, at which point a pass over the code rather than the record is the
thing worth commissioning.

## Walkthrough

The change renders nothing: it edits two planning records and adds one review artifact. There is no interface
to drive and no flow to record.

## Closing

Not yet run. This record's own after-code half is not run, and the reviews cited above are of the architecture
record, not of this edit, so calling them a review of this change would be false.

The four prose decisions were the maintainer's, taken in conversation: name both roles and the primitive,
narrow the invariant and state the risk, and write the alternatives. B1 and B4 were already satisfied by #28
when the edit was attempted, which is why this change touches only B3 and B5.

### Sweep answers (rule 7)

- `notes.lookup`, `gmail.send`, `fs.read_text` — example tool names in prose, not concepts. They exist to
  make a labelling failure concrete, and no code reads them.
- `socket(2)`, `AF_INET`, `AF_INET6`, `seccomp`, loopback, unix domain socket — the primitives claim 2 names.
  Owner: claim 2 of the architecture record. A change to any of them changes that claim, and nothing in the
  code asserts them yet because the confinement is not built (#20).
- mutation, fuzz, chaos, dst, model, inventory lanes — no signal in this change: it is two Markdown records
  and one report. The lanes stay unclassified for the code, which the sibling records answer where the code
  exists.
