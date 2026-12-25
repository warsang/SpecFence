# SpecFence: catalog labels

- opened: 2026-12-25
- scope: `src/catalog.rs` and `tests/catalog.rs`, on top of the work PR #27 landed in `src/spec.rs`. One
  draft pull request, #29, on branch `catalog-labels-6152ad`.
- relationship to the issues: this delivers the label vocabulary and the pack resolver that issue #9
  describes. **It does not close #9**: #9 says "Blocked by #7", #7 is still open because no graph verifier
  exists, and nothing in this tree consumes a `Verdict` yet.
- EGM: **not run for this pass, and this record does not claim one.** The findings this pass fixes came
  from a review independent of the authoring context; its report is not in this repository. The fixes ran in
  the same context as the code, so this half is not an independent review either.

## Claim

The catalogue is a total function of the descriptor, and every failure it can see is closed.

1. **A tool label is two independent capability bits** — `reads_untrusted` and `carries_data_out` — and
   nothing else. `carries_data_out` covers both exits that matter to the invariant: a network send and a
   local filesystem write. There is no third bit and no prose field: a pack entry is strict JSON, so a pack
   cannot argue for its own labels.
2. **Only a curated pack may clear a bit.** The key is the artifact digest plus the tool name, never a
   server-asserted identity, and never a name-shape heuristic. Nothing unmatched is labelled
   `ToolLabels::RESTRICTIVE`, which is both bits set.
3. **Resolution cannot depend on pack order.** Pack construction is fallible: a key that two entries claim
   is rejected with `CATALOG_DUPLICATE_KEY` (same labels) or `CATALOG_CONFLICTING_KEY` (different labels),
   carrying the key and the two pack ids in a sorted pair so the error itself is order-independent. A
   well-formed pack set therefore resolves identically under every permutation, and a test reverses pack and
   entry order to prove it.
4. **An absent digest does not exist and a malformed one is rejected at parse.** `ArtifactDigest` is a
   newtype whose only states are "64 lowercase hex characters" and "`sha256:` plus those 64"; the empty
   string, a short digest, and an uppercase digest are deserialization errors, not labels.
5. **A dual call is denied, not silently labelled.** A call with both bits set cannot be mediated: there is
   no point inside one call at which to place an approval node. `ToolLabels::verdict` and
   `LabelledTool::verdict` answer `Verdict::Deny` for it and `Verdict::Admit` otherwise, so the
   unmediatable case has a verdict rather than a name. `spec/model/SpecFence.tla` grows `DualCall`, the
   action the model could not previously see, and a config pair proves the invariant catches the unfenced
   shape and holds when the call is refused.
6. **The tier that assigned a label is kept.** `Provenance` carries `Tier` (`Curated` or `Unrecognised`,
   with tier 2 deleted) and, for a curated label, the pack id and version, because issue #10 must pin the
   tier and the pack that claimed it.

What it does not claim is in `## Ceiling and trigger`, and the two open questions are named there rather
than answered: **issue #25 (the join rule for two packs that key the same tool) remains OPEN**, and issue
#9 stays blocked by #7.

## Evidence

Measured on this tree, 2026-12-25, after the change. Commands are the ones the gates run; the
`--ignore-rust-version` flag and why it is needed are recorded under `## Closing`.

- `cargo test --ignore-rust-version`: 30 tests green, 19 of them in `tests/catalog.rs` and 11 in
  `tests/spec.rs`. The catalogue's 19 cover the order-reversal pair, the duplicate and conflicting keys, the
  digest table (empty, `sha256:` alone, 4 hex, 63, 65, uppercase, non-hex, `0x`, double prefix, padding), the
  bare-versus-prefixed key, the absent digest field, the old `outbound` name, the description field, the third
  label field, the unnamed pack and tool, the dual deny fixture, and the tier/pack pin.
- `cargo clippy --ignore-rust-version --all-targets -- -D warnings`: clean, exit 0.
- `npm run model:check` exits 0 on `SpecFence.Safe.cfg`, unchanged.
- `npm run model:red` exits 12 naming `NoExfilAfterUntrustedRead` on `SpecFence.Unsafe.cfg`, unchanged.
- `npm run model:dual` exits 12 naming `NoExfilAfterUntrustedRead` on `SpecFence.Dual.cfg`: the model now
  has `DualCall`, a single call that reads untrusted bytes and reaches the sink, and it is caught.
- `npm run model:fenced` exits 0 on `SpecFence.Fenced.cfg`, where `DenyDualCall` refuses that call and the
  run halts: the deny is a path the model checks, not the absence of an action.
- `./node_modules/.bin/slopbuster check`: the slop gate reports 1.000 with 0 findings, so this change adds
  no finding to the tree. The run as a whole fails on the pre-existing MSRV pin described under
  `## Closing`.
- **Not evidenced:** no compiler consumes `Verdict` or `Provenance` (#7 open); `ArtifactDigest` proves a
  digest's shape, not that it was computed from the bytes that execute; packs carry no signature; no lock
  file is written yet (#10); the model renders one call shape and not the catalogue's pack algebra.

## Diagram

- validated by: not yet. Plan diagram; the user has not answered on it.

```mermaid
flowchart TD
  J[pack JSON] --> PE{entry parses?}
  PE -- digest empty, short, uppercase or non-hex --> D1[rejected at parse]
  PE -- unknown field such as outbound or approval --> D2[rejected at parse]
  PE -- ok --> PK{Pack id and version named, tool named?}
  PK -- no --> D3[CATALOG_UNIDENTIFIED_PACK / CATALOG_UNNAMED_TOOL]
  PK -- yes --> KEY{digest + tool already keyed?}
  KEY -- same labels --> D4[CATALOG_DUPLICATE_KEY, packs sorted]
  KEY -- different labels --> D5[CATALOG_CONFLICTING_KEY, packs sorted]
  KEY -- no --> M[(BTreeMap: key to pack, version, labels)]
  D[descriptor: digest + tool] --> L{key in map?}
  M --> L
  L -- no --> A[Assumed: RESTRICTIVE, both bits set]
  L -- yes --> C[Curated: bits from the pack, tier and pack pinned]
  A --> V{both bits set?}
  C --> V
  V -- yes --> DN[Verdict::Deny - no node fits inside one call]
  V -- no --> AD[Verdict::Admit]
  DN -.-> MDL[SpecFence.tla: DualCall is caught, DenyDualCall keeps the invariant]
```

The load-bearing edges are the three rejections before the map and the single deny after it. Everything a
caller can supply goes through the top half; the bottom half is a lookup with no ordering left in it.

## Ceiling and trigger

The review asked for these to be recorded rather than papered over.

- **Shortcut: the join rule for two packs that key the same tool is not decided here.** Issue #25 is OPEN
  and the maintainer owns the answer, so this change refuses to guess: a duplicate key is an error and a
  well-formed set resolves identically under any order. **The assumption on loan is exactly that** — that
  the only well-formed input is the one with no key claimed twice, so no precedence rule is needed.
  Ceiling: a legitimate pair of packs that both claim a tool cannot be combined until #25 decides what
  "combine" means, and pack composition is unavailable in the meantime. Trigger: the maintainer's ruling on
  #25, at which point `try_from_packs` grows the precedence rule it names and the order-reversal test
  becomes the check that the rule is total and order-independent.
- **Shortcut: `ArtifactDigest` validates the shape of a digest, not its provenance.** Ceiling: the digest
  is supplied by the caller, so the key holds only if the caller computed it from the artifact's bytes;
  `ArtifactDigest::of_bytes` and `ToolDescriptor::of_artifact` are the honest path, and nothing compiles if
  a caller takes the `parse` path instead. Trigger: the install-time discovery step (#7), where the digest
  is computed by hashing the artifact that is then executed, and a pack entry whose digest matches no
  discovered artifact is a hard error.
- **Shortcut: a pack bundle is trusted input with no signature.** Ceiling: packs ship with SpecFence and a
  contributor who can land a pack can clear a bit for an artifact of their choosing; `Pack::id` and
  `Pack::version` are required and recorded so a wrong claim is attributable, but attribution is not
  authentication. Trigger: the first contributed pack, which must be signed and verified before it may
  clear a bit.
- **Shortcut: a dual call is denied outright because no call-level gate exists.** Ceiling: an unknown tool
  is `RESTRICTIVE`, so it is dual, so it is denied on the first use — that is stronger than the record's
  promise that a guess "costs an approval prompt", and it costs the zero-configuration property in claim 5
  of the architecture record until a gate exists. Trigger: the first workflow whose plan needs a dual call,
  at which point the gate is a human approval bound to the canonical arguments of that one call, and
  `Verdict` grows the variant that asks for it.
- **Shortcut: tier 2, structural inference from a tool's name and parameter shape, is deleted.** Ceiling: a
  tool whose purpose is obvious from its name and shape is unrestricted-labelled and denied until a pack
  names it. Trigger: the architecture record's existing one — the first workflow where a user writes more
  than two overrides, at which point that workflow's overrides become a contributed pack.
- **Shortcut: `Pack::version` is recorded but does not participate in resolution.** Ceiling: two pack
  versions of the same pack id that disagree are a conflicting-key error, not a version negotiation; a
  re-lock cannot express "newer pack wins". Trigger: the first pack that ships a second version, at which
  point the lock file (#10) names the version it resolved against and resolution pins it.

## Walkthrough

This change renders nothing: it is a library module, its tests, a TLA+ action and two model configs. There
is no interface to drive and no flow to record.

driven: none — no browser-reachable surface exists in this tree, so the walk is `not run` by construction
rather than skipped.

recorded: none — there is no operator flow to record; the evidence is the test list and the four model
exit codes above.

## Closing

Open, and it will stay open in this pull request.

- **The diagram has not been validated.** The architecture record's diagram was never validated either, and
  under the review loop silence is not approval. The plan above is the one the code was written against;
  `validated by: not yet` stands, the maintainer validates it after this pass, and the as-built diagram is
  below with the gates this run observed.
- **EGM was not re-run.** not independent: this pass fixes findings another review raised, and re-running
  EGM needs the full plugin from https://egm.dev/install in an application that can spawn subagents, which
  this environment does not have. A reviewer that did not run is `not run`, never "no findings".
- **Issue #25 remains OPEN.** Nothing here decides the join rule; see the first ceiling above for the
  assumption on loan.
- **Issue #9 is not closed.** It is blocked by #7 and #7 is open: no verifier consumes `Verdict::Deny`, so
  today the deny is a value an empty set of callers reads. What this delivers is the vocabulary, the pack
  resolver, the deny verdict and the model action that can see the unmediatable shape.
- **Issue #10 is served, not closed.** The tier and the pack are on `Provenance` and serialise into a pin;
  no lock file is written here.
- **A blocker this pass could not clear without a decision:** `Cargo.toml` pins `rust-version = "1.100"`
  and the toolchain in this environment is 1.96.0, so `cargo test` and `cargo clippy` fail in the resolver
  ("rustc 1.96.0 is not supported by the following packages") before compiling a line, which takes the
  SlopBuster `cargo-clippy` adapter to 0.0 and the score to 88.2 against a floor of 90. Every Rust gate in
  this record was run with `--ignore-rust-version`, which skips the MSRV check and compiles the same code.
  Lowering the pin is a maintainer decision about the supported toolchain, not a fix to a review finding,
  so the pin is untouched.

### As built

The plan above, with the two things the implementation settled: the refusal is one shared sentence over a
sorted pack pair, and the deny is checked by the model in both directions.

```mermaid
flowchart LR
  subgraph boundary [what a pack file can supply]
    P1[PackEntry.artifact_digest: ArtifactDigest] --> P2{64 lowercase hex, optional sha256: prefix?}
    P2 -- no --> PX[serde error, the pack does not parse]
    P2 -- yes --> P3[canonical sha256:hex, private field]
    P4[labels: reads_untrusted, carries_data_out] --> P5{description, third field, or old outbound?}
    P5 -- yes --> PX
  end
  subgraph resolver [Packs::try_from_packs, fallible]
    R0[require_named: id and version] --> R1[insert entry]
    R1 --> R2{key already held?}
    R2 -- same labels --> R3[CATALOG_DUPLICATE_KEY, sorted pack pair]
    R2 -- different labels --> R4[CATALOG_CONFLICTING_KEY, sorted pack pair]
    R2 -- no --> R5[(BTreeMap ToolKey to pack, version, labels)]
  end
  subgraph answer [label and verdict]
    A0[ToolDescriptor, or of_artifact bytes] --> A1{key in the map?}
    R5 --> A1
    A1 -- no --> A2[Assumed, Tier::Unrecognised, RESTRICTIVE]
    A1 -- yes --> A3[Curated, Tier::Curated, pack and version pinned]
    A2 --> A4{is_dual?}
    A3 --> A4
    A4 -- yes --> A5[Verdict::Deny]
    A4 -- no --> A6[Verdict::Admit]
  end
  A5 -. the shape DualCall exercises .-> M1[SpecFence.Dual.cfg: caught, exit 12]
  A5 -. the shape DenyDualCall refuses .-> M2[SpecFence.Fenced.cfg: holds, exit 0]
```

```text
$ rm -rf .desloppify && ./node_modules/.bin/slopbuster check
slop               pass   1.000  5.0    0 findings, 0 errors
cargo-clippy       FAIL   0.000  2.0    rustc 1.96.0 is not supported by the following packages: specfence@0.1.0 requires rustc 1.100
SlopBuster score  88.2 / 100   floor 90   baseline 100.0, lower than recorded
Verdict  FAIL
  (the only finding is the pre-existing MSRV pin; the change adds none)

$ node scripts/check-planning.mjs
planning: protocols present, every record has its six sections   exit 0

$ npm test
tests 19 · pass 19 · fail 0   exit 0

$ cargo test --ignore-rust-version
tests/catalog.rs: ok. 19 passed   tests/spec.rs: ok. 11 passed

$ cargo clippy --ignore-rust-version --all-targets -- -D warnings
Finished dev profile   exit 0

$ npm run model:check | model:red | model:dual | model:fenced
exit 0 | exit 12 | exit 12 | exit 0
```

