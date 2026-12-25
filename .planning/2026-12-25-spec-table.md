# SpecFence #7/#8: the transition table, its validation, and its hash

- status: open until the maintainer validates the diagram below
- opened: 2026-12-25
- scope: issue #7 (one crate, strict table schema, canonical table hash) and the #8 corrections it
  carries, plus the fix pass over the review of PR #27. Not in scope: the compiler, the graph verifier,
  the monitor, the catalog bootstrap, and the differential run, which arrive with the issues that
  specify them.
- reviewers: the findings this pass fixes came from a review run independently of this work. This pass
  itself is same-context, so it is not a second independent review and does not claim to be one.

## Claim

PR #27 landed the `spec` module with 11 passing tests and a clean clippy run, and it is still not safe to
build on, because the module's central promise — a hash identifies a table that passed validation — is
not enforced. Seven claims are falsifiable here, and each one is checked by a test that fails when the rule
behind it is removed: the six mutations below are that check, not a promise.

1. **No public path turns JSON into a hashed table without validation.** Today `Table` has all-public
   fields and a derived `Deserialize`, so `serde_json::from_str::<Table>` skips `validate` entirely.
   The fix is structural: fields private, deserialisation confined to a private `RawTable`, and the only
   public table type is one a fallible constructor returned. A `compile_fail` doctest is the check that
   fails on the next `Deserialize` impl.
2. **One logical table has exactly one hash.** Two acceptance holes break that today: an exact duplicate
   transition row (same table, two hashes) and two transitions sharing `(from, tool, priority)` with
   different `to` (one table, two possible successors). Both are rejected, and the sort key the encoder
   relies on is total only because of it.
3. **Exactly one successor per `(state, tool, priority)`.** A successor that depends on the order rows
   happen to appear in is not a monitor, it is a coin toss.
4. **A table hash cannot be confused with any other 32-byte hash in the system.** Approvals hash argument
   bytes into the same space with the same digest, so the canonical bytes start with the versioned tag
   `specfence.table.v1\0`. Without it, a table hash and an approval hash are the same kind of value.
5. **Identity is byte-exact.** `réad` in NFC and in NFD are one identifier spelled two ways and hash two
   ways. Identifiers are restricted to a non-empty `[a-z0-9_]` charset, which is ASCII, so NFC is a
   property of the input rather than a normalization step the encoder has to run.
6. **The declared MSRV is a toolchain that exists and builds this crate.** `rust-version = "1.100"` is not
   a Rust release, so `cargo test` refuses to run on 1.96 and the `rust` CI job could only pass by
   accident. The declared version is pinned in CI and a test compares the two declarations.
7. **The air-gap claim is a property of the tree, not of thirteen crate names.** A 13-name denylist passes
   `rustls`, `native-tls`, `openssl`, `tonic`, `tungstenite` and `minreq`; the check becomes an allowlist
   of the crates actually reviewed, so an unreviewed crate fails until someone reads it.

## Evidence

What has actually been run, not what is intended. Every line is a command whose output is quoted.

- **Both Blocker 1 and Blocker 2 reproduce on the pre-fix tree** (`cargo +1.88.0 test --offline --test
  bypass`, a throwaway probe outside this worktree, 2026-12-25):

  ```text
  BYPASS entry="ghost" hash=c5ad34f2a7f9a5de7199ec394a8e8b7622b5a6fdfde2f8d9c31b6d927802a8d6
  AMBIGUOUS accepted: 2 transitions, hash=e74885834ea2e05e7a051467b8f56b917689150690691fc8d1feee0e7a234eb4
  ```

  The first line is a table whose entry state does not exist, deserialised through the public API and
  hashed. The second is two transitions `start -go-> a` and `start -go-> b` accepted by `parse`.
- **Blocker 3 reproduces**: `cargo test` on the installed 1.96.0 prints `error: rustc 1.96.0 is not
  supported by the following packages: specfence@0.1.0 requires rustc 1.100`, and the same failure is
  what the `cargo-clippy` adapter reports, taking the SlopBuster score to 88.2 against a 90 floor.
- **The tests fail when the rule they name is removed.** Six mutations, each applied to `src/spec.rs` in a
  throwaway copy of the tree, run with `cargo test --offline`, and reverted:

  ```text
  no domain tag                    canonical_bytes_start_with_the_domain_tag, hash_is_stable_across_processes
  no identifier check              identifiers_are_a_non_empty_ascii_name
  no duplicate/ambiguity rejection an_identical_row_written_twice_is_rejected,
                                   one_successor_and_two_guards_is_rejected,
                                   two_successors_for_one_state_and_tool_are_rejected
  no canonical sorting             array_order_does_not_change_the_hash,
                                   states_and_transitions_are_stored_in_canonical_order,
                                   hash_is_stable_across_processes
  no unknown-key walk              an_unknown_field_is_reported_exactly_as_written,
                                   a_chart_that_declares_its_own_caps_is_rejected
  Deserialize on the validated     the compile-fail doctest on ValidatedTable fails, which is the class
  types                            check for claim 1 rather than one instance of it
  ```

- **The golden hash is not this crate's own opinion.** The documented layout — tag, version, length-prefixed
  entry, sorted states, sorted transitions — was reimplemented independently over the three fixtures and
  reproduces `52cf9c5f…` byte for byte, so the pinned value is not just what the first run happened to
  print.
- **The crate builds on a real toolchain, and it is the oldest one this machine has.**
  `cargo +1.88.0 test --offline` ran the 11 pre-fix tests green on rustc 1.88.0 (2025-06-23);
  serde, serde_json and sha2 declare `rust-version = "1.71"`, so 1.88.0 is above every floor in the tree.
- **The resolved dependency set is 22 packages**: `cargo metadata --format-version 1 --locked` returns 21
  external crates plus `specfence`, and `node scripts/check-dependencies.mjs` reports
  `dependencies: 22 resolved packages, every one on the reviewed allowlist`.
- **After the fix:** `cargo test` is 25 tests and 4 doctests green on 1.96.0, and `cargo +1.88.0 test
  --offline` is the same 25 and 4; `cargo clippy --all-targets -- -D warnings` exits 0 on both.
- **Not yet evidenced:** the GitHub `rust` job. Nothing is pushed in this pass, so the job that installs
  1.88.0 from `RUST_TOOLCHAIN` has not run on a runner; its first run is where "that version exists and
  builds this crate in CI" is confirmed.

## Diagram

- validated by: not yet. The maintainer validates this diagram after the fix pass is reported; silence is
  not approval.

```mermaid
flowchart TD
  J[table JSON, at most 1 MiB] --> S{within the byte limit}
  S -- no --> E1[TABLE_TOO_LARGE]
  S -- yes --> V[serde_json::Value]
  V --> K{unknown key at any level}
  K -- yes --> E2[TABLE_UNKNOWN_FIELD, the key exactly as written]
  K -- no --> R[RawTable: private, deserialise only, no hash]
  R --> N{identifier: 1..n of a-z0-9_}
  N -- no --> E3[TABLE_INVALID_NAME]
  N -- yes --> DS{state id declared twice}
  DS -- yes --> E4[TABLE_DUPLICATE_STATE]
  DS -- no --> ET{entry state declared}
  ET -- no --> E5[TABLE_MISSING_ENTRY]
  ET -- yes --> US{transition names a declared state}
  US -- no --> E6[TABLE_UNKNOWN_STATE]
  US -- yes --> UQ{one row per from, tool, priority}
  UQ -- identical row --> E7[TABLE_DUPLICATE_TRANSITION]
  UQ -- different row --> E8[TABLE_AMBIGUOUS_TRANSITION]
  UQ -- one row --> C[canonical bytes: specfence.table.v1 tag, states sorted by id, transitions sorted by key]
  C --> VT[(ValidatedTable: private fields, no Deserialize, constructible only here)]
  VT --> H[table_hash: sha256 over the tagged bytes]
```

The load-bearing part is the shape, not the list of errors. `ValidatedTable` is the only type the hash
and the canonical encoder accept, and it has no public field and no `Deserialize`, so "hash implies
validated" is a fact about the type rather than a rule a caller is trusted to follow. The domain tag is
what makes the digest self-describing: the same 32 bytes carry the tag, and the tag names the encoding
version, so a future encoding is a new tag rather than a silent reinterpretation of every stored hash.

## Ceiling and trigger

- **Shortcut: identifiers are ASCII `[a-z0-9_]`.** Ceiling: a real catalog name that carries a dot or a
  dash, such as `fs.read_text`, cannot be written into a table at all, so the catalog bootstrap has to
  rename or reject it. Trigger: the first real MCP tool name that cannot be expressed, at which point the
  charset widens to a documented set plus an explicit NFC check.
- **Shortcut: a guard's text is not validated, only carried.** Ceiling: two tables that differ only in
  guard spelling are two hashes over the same behaviour, and an empty guard is accepted. Trigger: the
  issue that makes guards executable, which has to decide whether the guard text is part of identity.
- **Shortcut: validation is a single pass over the table and does not walk the graph.** Ceiling: a table
  can be valid, unambiguous and still have a state that no path reaches, or a terminal state no path
  leaves. Trigger: the graph verifier issue, which owns reachability and the depth caps.
- **Shortcut: the canonical encoding is hand-written rather than derived from the schema.** Ceiling: a
  mistake in it is caught only by the golden hash pin, which cannot tell a wrong encoding from a changed
  one. Trigger: the first stored table hash that must survive an encoding change, which is what the
  version byte in the tag exists for.
- **Shortcut: the dependency allowlist is a reviewed list of crate names, not a licence or network audit
  of each one.** Ceiling: a crate that reaches the network under a name already on the list would pass,
  so the claim is "no unreviewed crate", not "no reachable socket". Trigger: the first dependency outside
  serde, serde_json and sha2's own trees, which needs its own entry and its own sentence.
- **Shortcut: the MSRV is verified on one installed toolchain on one OS.** Ceiling: a feature that only
  fails to build on 1.88.0 under another target is not caught here, and the CI job that would catch it
  has not run in this pass. Trigger: the first CI failure inside the `rust` job, which installs exactly
  the declared version rather than the runner's default.

## Walkthrough

This change renders nothing: it is a Rust library, a schema check and a set of Node gate scripts, so
there is no interface to drive and no flow to record. `driven:` nothing, because nothing in the change
has a surface a person operates; `recorded:` nothing, for the same reason.

The one flow that is mechanical rather than visual is the gate sequence, and it is walked by running it:
`cargo test` on both toolchains, `cargo clippy --all-targets -- -D warnings`, `node scripts/check-planning.mjs`,
`npm test`, `npm run model:check`, `npm run model:red` and `slopbuster check`. Their output is in
`## Evidence` and `## Closing`, because a gate nobody ran is not a gate.

## Closing

The review of PR #27 is the independent pass: it ran outside this work, it found two Blockers and five
Majors, and every one of them is fixed or recorded here. This document was written before the fix, so the
diagram above is the plan rather than a description of what the code turned out to be.

The gate sequence against the fixed tree, run on 2026-12-25:

- `cargo test`: 25 passed, 4 doctests passed. `cargo +1.88.0 test --offline`: the same 25 and 4.
- `cargo clippy --all-targets -- -D warnings`: exit 0 on 1.96.0 and on 1.88.0.
- `node scripts/check-planning.mjs`: exit 0. `node scripts/check-msrv.mjs`: exit 0.
  `node scripts/check-dependencies.mjs`: exit 0. `npm test`: 41 passed.
- `npm run model:check`: exit 0. `npm run model:red`: exit 12 and names `NoExfilAfterUntrustedRead`.
- `slopbuster check` on a clean tree: 100.0 / 100, floor 90, baseline 100.0, verdict PASS.

The record is still open for one reason and it is not a code reason: the diagram above has not been
validated by the maintainer. Under the review loop that is not approval, so this record is not closed and
the diagram as built does not go under `## Closing` until they answer.

### Decisions needed before the next pass

- **How wide is the identifier charset?** This pass follows the review and accepts `[a-z0-9_]` only. That
  rejects `fs.read_text`, `gmail-send` and any name with a dot or dash, which is a real shape for a
  catalog. Widening it needs a decision on where normalization runs: a documented charset plus NFC at the
  boundary, or ASCII plus a renamer in the catalog.
- **Is a guard part of a table's identity?** Today it is hashed and unvalidated. If guards become
  executable, the answer decides whether two tables that spell one guard two ways are one hash or two.
- **Is 1.88.0 the MSRV the maintainer wants?** It is the oldest toolchain installed here, so it is the
  oldest one this pass could actually run. The dependency floor is 1.71 and the code's own floor is
  lower still, so 1.88.0 is an upper bound chosen for verifiability, not the smallest possible number.
