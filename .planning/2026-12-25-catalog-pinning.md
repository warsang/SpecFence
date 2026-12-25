# Catalog pinning: the pin is checked against the key the catalog resolves on

- issue: #10, "pin the catalog and deny on any drift"
- branch: `vibe/catalog-pinning-6152ad2`
- opened: 2026-12-25
- rebuilt on: PR #29's rewritten head (`429a718`), not the head `633993f` was written against
- subject: re-applying `633993f` and `145fb5b` after PR #29 changed what a catalog key is

## Claim

PR #30 was written against a catalog that resolved by first match over a slice of packs, keyed on a
`String` digest and a unit `Provenance`. PR #29 then made resolution fallible and order-independent,
turned the digest into a newtype that refuses anything but `sha256:` and 64 lowercase hex, and moved the
pack id and version inside `Provenance::Curated`. The pin is re-applied onto that, and it claims four
things, each falsifiable by a test in this branch:

1. **The pin is keyed on the key the resolver uses.** A `LockEntry` holds an `ArtifactDigest` and a tool
   name — the same pair `Packs::try_from_packs` refuses to see twice — so a key the catalog rejects as
   ambiguous cannot be pinned as if it were settled.
2. **Every pinned field is compared.** Labels, tier, and the pack id and version behind a curated label
   are all denials of their own when they move under an unchanged `(digest, tool)`. Presence alone is not
   a pin: a runtime that gates on a weaker label than the one reviewed has drifted.
3. **A `Lock` exists only if a validated document produced it.** `Lock::load` is the only constructor.
   Missing file, empty document, empty entry list, unknown version, malformed digest and contradictory
   duplicates are refusals, so "deny" is the default and "pass" needs a document that parsed.
4. **The pin's name is one encoding and cannot be truncated.** Every field is length-prefixed by the same
   encoder the table hash uses, entries are sorted by `(digest, tool)`, and a field too long for the
   prefix is an error rather than a cast that collides two pins into one name.

## Evidence

Run on the tree this record is committed with, in this worktree.

- `cargo test`: 22 in `tests/catalog.rs`, 19 in `tests/lock.rs`, 26 in `tests/spec.rs`, 0 unit, 4 doc —
  71 passing, 0 failing.
- `cargo test --features pin-emit`: the same plus the six install-time tests, 25 in `tests/lock.rs` — 77
  passing.
- `cargo clippy --all-targets -- -D warnings` and `--all-features -- -D warnings`: clean, no warnings.
- `node scripts/check-planning.mjs`: `planning: protocols present, every record has its six sections`.
- `node scripts/check-msrv.mjs`: `Cargo.toml declares 1.88.0 and CI installs that same toolchain`.
- `node scripts/check-dependencies.mjs`: 22 resolved packages, every one on the reviewed allowlist.
- `npm test`: 41 passing, 0 failing.
- **Gate:** `rm -rf .desloppify && ./node_modules/.bin/slopbuster check` reports
  `SlopBuster score 100.0 / 100 floor 90 baseline 100.0`, `slop pass 1.000 0 findings, 0 errors`,
  `Verdict PASS`, exit 0. The first run of this pass scored 99.7 with eight info findings — four
  duplicated-literal, one oversized-file, two deep-nesting, one mixed-line-endings — and every one of
  them was a shape this merge introduced, so each was fixed rather than re-baselined: the pin documents
  in the tests are now serialised from `LockEntry` instead of hand-written, `spec.rs` lost two comment
  lines, and the two nested match arms became early returns and one-line helpers.
- **What this pass did check, and how:** every claim above is a test that runs in the suite. What it did
  not check is listed in `## Closing`, and the gate's own `Not checked` section is part of the report.

## Diagram

- validated by: not yet. The maintainer has not answered on this diagram, so it records the plan this
  re-application followed and nothing downstream may treat it as approved.

```mermaid
flowchart TD
  subgraph parent [what PR #29 settled and this keeps]
    D[ArtifactDigest: sha256: plus 64 lowercase hex, no other shape]
    K[(key = digest, tool)]
    R[try_from_packs: refuses duplicate and conflicting keys in any order]
  end
  subgraph pin [what PR #30 adds on top of it]
    LE[LockEntry: digest, tool, labels, provenance]
    P[Provenance::Curated carries pack id and version]
    ENC[one length-prefixed encoder, fallible]
    LOAD[Lock::load, the only constructor]
    V[verify compares labels, tier, pack, and the pair itself]
    EMIT[pin_emit, behind the non-default pin-emit feature]
  end
  D --> K
  K --> R
  K --> LE
  P --> LE
  LE --> ENC
  ENC --> LOAD
  LOAD --> V
  EMIT --> LOAD
  R --> V
  V --> DENY[CATALOG_MISMATCH: appeared, digest, label, tier, pack, missing, ambiguous]
```

## Ceiling and trigger

- **Shortcut: the digest is a shape-checked claim, and nothing here hashes a schema.** Ceiling: a server
  that swaps the schema it serves but keeps the same digest string pins clean, so the pin proves the
  catalog's claim did not move, not that the bytes did. **Trigger:** the first adopter whose tools
  SpecFence fetches itself, at which point the `tools/list` response is canonicalised and hashed, and
  `ArtifactDigest::parse` becomes crate-private because `of_bytes` is the only honest way in.
- **Shortcut: emission is compiled behind `pin-emit`, which is not a default feature.** Ceiling: a
  consumer that enables the feature in the process that verifies can mint a pin from its own
  observation, so the pin proves internal consistency rather than provenance; a feature is a build-time
  fence, not a capability the code enforces against itself. **Trigger:** the first binary that must emit
  at install time and verify at session start, at which point emission moves to its own crate and the
  feature is deleted.
- **Shortcut: the pin is unsigned and the loader checks no ownership or permissions.** Ceiling: anything
  that can rewrite `catalog.lock` passes, which closes "the catalog writes its own pin" and not "someone
  else rewrites the file". **Trigger:** the first deployment that puts the pin outside the installer's
  private directory, at which point the pin is signed at install time and `Lock::load` refuses one whose
  signature does not verify.
- **Shortcut: `verify` trusts the caller to have labelled with the shipped packs.** Ceiling: the
  comparison is only as good as the observation handed in; a caller that passes labels it made up is
  compared against the pin and tells the pin nothing. **Trigger:** the first consumer that labels from a
  catalogue it fetched itself, where the labels and the descriptors arrive together and `verify` takes
  the raw descriptors and labels them itself.

## Walkthrough

This change renders nothing: it is a library module, a feature-gated emitter, a fixture document and two
test files. There is no interface, no route and no page, so there is no flow to drive and nothing to
look at.

driven: `cargo test`, `cargo test --features pin-emit`, `cargo clippy --all-targets` with and without
`--all-features`, `node scripts/check-planning.mjs`, `node scripts/check-msrv.mjs`,
`node scripts/check-dependencies.mjs`, `npm test`, and the gate. Every one is a command; none is a
browser flow.

recorded: nothing, because the change renders nothing. The artifact of this walk is the command output
pasted under `## Evidence`, not a recording.

## Closing

- **No independent EGM pass ran over this change.** The code was written and read back in one context,
  which is a same context read and not a fresh-eyes review, so it is reported as `not driven` rather
  than as "no findings". The review that opened PR #30 was independent, and it reviewed a draft written
  against a parent that no longer exists.
- **The gate is green on the tree this record ships with:** score 100.0 against a baseline of 100.0 and
  a floor of 90, `Verdict PASS`, and the built-in `slop` gate at 0 findings. Eight info findings from the
  first run of this pass were fixed, not baselined: no rule was suppressed, the baseline file is
  untouched, and no test was removed or renamed.
- **What PR #30 lost in the merge, and what it costs.** `PackRef` and `LabelledTool.pack` are gone
  because `Provenance::Curated { pack, version }` already carries that pair; keeping both would give the
  pack two homes that can disagree. The distinct `PackChanged` reason is still reported, but it is now
  derived by comparing the curated provenance, so a pack id and a version change arrive as one reason
  rather than two. The `outbound` spelling in PR #30's fixtures is PR #29's
  `carries_data_out`, and the old spelling survives only as a rejected-document test.
- **What PR #30's tests lost.** Its catalog tests were rewritten by the parent into stronger ones —
  order-reversal, digest validation, a curated dual call that is denied — so only the two it added that
  the parent lacked were carried: the document-level pack parse and the one-pack-two-versions refusal.
  Its "dual tool is identifiable so a call can be gated" test was not carried, because PR #29 decided a
  dual call is denied outright and a test asserting it is gateable would assert the opposite.
- **A decision left to the maintainer:** a pack that declares one id at two versions is refused with
  `CATALOG_UNSTABLE_PACK`, which is new behaviour this merge keeps from PR #30. The parent refuses a
  *key* claimed twice and says nothing about a pack id claimed twice at different versions. Refusing is
  the conservative reading, but it is a resolution rule, and issue #25 was left to the maintainer
  precisely so no rule is invented in code. If #25 decides that a later version wins, this refusal is
  the first thing to change.
- **Issue #10 is served, not closed.** The pin, its loader, its emitter and the drift gate exist and are
  tested; what does not exist is a consumer that calls `Lock::load` at start-up, so today the deny is a
  verdict an empty set of callers reads.
- **The diagram is unvalidated** — `validated by: not yet` still stands, and the maintainer validates it
  after reading this pass, not before.

### As built

The plan above, with the two things the implementation settled: the encoder is the one the table hash
already used, made fallible, and `PackChanged` is read off the curated provenance instead of a second
field.

```mermaid
flowchart LR
  subgraph load [load, the only way in]
    F[catalog.lock] --> L[Lock::load]
    L --> C1{parses?}
    C1 -- no --> E1[CATALOG_PIN_INVALID]
    C1 -- yes --> C2{version is 1, entries non-empty?}
    C2 -- no --> E1
    C2 -- yes --> C3{collapse by digest and tool}
    C3 -- equal keys, different contents --> E1
    C3 -- folded --> LOCK[Lock: private fields]
  end
  subgraph compare [verify, field by field]
    LOCK --> X{entry for this digest and tool?}
    X -- no, same tool --> E2[CATALOG_MISMATCH: digest changed]
    X -- no, no such tool --> E3[CATALOG_MISMATCH: tool appeared]
    X -- yes --> Y{labels equal?}
    Y -- no --> E4[CATALOG_MISMATCH: label changed]
    Y -- yes --> Z{tier equal?}
    Z -- no --> E5[CATALOG_MISMATCH: provenance changed]
    Z -- yes --> W{pack id and version equal?}
    W -- no --> E6[CATALOG_MISMATCH: pack changed]
    W -- yes --> OK[accept]
  end
  subgraph emit [install-time half, feature gated]
    OBS[LabelledTool list] --> EM[pin_emit::emit]
    EM --> LOCK2[Lock] --> W2[pin_emit::write]
  end
  EMITX[default build] -. carries no emit function .-x EM
```
