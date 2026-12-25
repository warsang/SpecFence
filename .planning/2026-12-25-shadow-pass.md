# Shadow pass: a disagreement is an alarm, and the quarantine is reversible

- issue: #21, "Shadow pass: sampled out-of-band re-verification with alarm and quarantine"
- branch: `vibe/shadow`, cut from `origin/main` at `a77ccca`
- opened: 2026-12-25
- base: `origin/main` was `a77ccca` when the worktree was cut and `2e5299d` when this record was
  written; the only movement between them is PR #34's planning record and review report, so this branch
  carries no rebase and no source file another branch touched
- subject: the disagreement path of #21 — the re-check boundary, the alarm, the hold and its reversal
- blocked by: #16 still carries the renderer and the `everystate` runner, so this change builds the half
  that decides what a disagreement does and leaves the half that produces one to that issue

## Claim

Five things, each falsifiable by a test in this branch.

1. **A disagreement is reported with both decisions and both names.** `AlarmKind::Disagreement` carries
   the fast path's decision and the re-check's, `Alarm::describe` prints "decided allow by the fast path
   and deny by the re-check", and the record carries the table hash and the catalog hash, which is what
   makes it reproducible offline. `a_corrupted_renderer_raises_an_alarm_naming_both_decisions` fails if no
   alarm is raised; both disagreement directions are walked.
2. **The quarantine is reversible in both directions.** A disagreement holds the session;
   `ShadowPass::release` lifts the hold and reports whether it lifted one; a released session can be held
   again by the next disagreement. `a_disagreement_quarantines_and_release_lifts_it` walks hold → release →
   hold, and `releasing_one_session_leaves_the_others_held` checks the reversal is one session wide.
3. **The sampling fraction is a compiled setting with one documented owner.** `DEFAULT_ONE_IN` is 1000,
   `SampleRate::DEFAULT` and `ShadowConfig::DEFAULT` are built from it, and
   `the_default_rate_is_one_session_in_a_thousand` pins every one of those three.
4. **No document can move the rate.** `ShadowConfig` has no `Deserialize` impl and no public field, both
   asserted as `compile_fail` doctests; the table parser refuses a `sample_rate` key at the table level and
   at the state-row level (`TABLE_UNKNOWN_FIELD`), and a `Pack` document carrying one does not parse.
5. **With sampling off, the session path re-checks nothing.** `Mode::Off` is the first arm of
   `ShadowConfig::samples`, `ShadowPass::select` returns before a table hash is taken, and
   `off_re_checks_nothing` asserts zero re-check calls across 500 sessions.

One behaviour from the issue's details that is built here because the acceptance depends on it: a table
that has disagreed once is re-checked on every later session whatever the rate says, and only that table.
`a_table_that_disagreed_is_checked_on_every_later_session` proves the first half,
`escalation_is_per_table_not_global` the second.

## Evidence

Run in this worktree on the tree this record is committed with.

- `cargo test`: 0 unit, 22 in `tests/catalog.rs`, 19 in `tests/lock.rs`, 20 in `tests/shadow.rs`, 26 in
  `tests/spec.rs`, 7 doctests — 94 passing, 0 failing.
- `cargo clippy --all-targets -- -D warnings`: clean, no warnings.
- `node scripts/check-planning.mjs`: `planning: protocols present, every record has its six sections`.
- `node scripts/check-msrv.mjs`: `Cargo.toml declares 1.88.0 and CI installs that same toolchain`.
- `node scripts/check-dependencies.mjs`: `22 resolved packages, every one on the reviewed allowlist`; no
  crate was added, and `rust-version` is unchanged.
- `npm test`: 46 passing, 0 failing.
- **Gate:** `rm -rf .desloppify && ./node_modules/.bin/slopbuster check` reports
  `SlopBuster score  100.0 / 100   floor 90   baseline 100.0`, `No new findings.`, `Verdict  PASS`, with
  `slop pass 1.000 0 findings, 0 errors` and every adapter that has a marker in this tree at 1.000. eslint,
  biome, tsc, ruff, mypy, go-vet, semgrep and specular-findings are reported `Not checked` because no marker
  matched, which this record repeats rather than counting as a pass.
- The acceptance test is
  `tests/shadow.rs::a_corrupted_renderer_raises_an_alarm_naming_both_decisions`. The double it uses is a
  `Recheck` that answers `Ok(Decision::Deny)` while the fast path decided `Allow`, which is the shape of a
  renderer whose bytes are not the bytes the verifier read; the assertion is on the alarm, so the test
  cannot pass by the pass staying silent.

## Diagram

- validated by: not yet. The maintainer has not answered on this diagram, so it records the plan this
  change was written to and nothing downstream may treat it as approved.

```mermaid
flowchart TD
  subgraph session [session path]
    F[fast path decision: allow] --> S{ShadowConfig::samples}
  end
  subgraph pass [shadow pass, after the decision was returned]
    S -- off --> Z[no hash, no re-check, no alarm]
    S -- sampled hit, or this table already disagreed --> H[table hash of the table in hand]
    H --> R[Recheck::recheck renders the table and checks it]
  end
  R -- agrees --> N[nothing recorded, session untouched]
  R -- contradicts --> A[Alarm: both decisions, table hash, catalog hash]
  R -- cannot run --> U[Alarm: no verdict, and no hold]
  A --> Q[Quarantine::hold session]
  A --> E[escalate this table hash: checked on every later session]
  Q --> L[operator: ShadowPass::release]
  E --> S
```

## Ceiling and trigger

- **Shortcut: the re-check has no implementation in this change.** Ceiling: `Recheck` is a boundary, so
  this proves what happens to an answer and not that the TLA+ renderer produces a trustworthy one; a
  deployment that wires a `Recheck` calling the fast path's own functions gets guaranteed agreement, and
  nothing here can tell. **Trigger:** the commit that lands the renderer and the `everystate` runner of
  #16, at which point `tests/shadow.rs` gains one test that renders the safe fixture, one that renders a
  flipped byte, and the `Renderer` double stops being the only implementation.
- **Shortcut: the default rate is a policy number, not a measurement.** Ceiling: 1 in 1000 against the
  110 ms per check that #16 measured on small fixtures is 0.11 ms amortised and about one check per
  thousand sessions, and neither number is measured end to end here. **Trigger:** the first deployment
  with a measured session rate and re-check latency, at which point the rate is derived from the mean time
  to detect a bad table and written next to `DEFAULT_ONE_IN`.
- **Shortcut: quarantine is in-process memory.** Ceiling: a restart forgets every hold, and the operator's
  release leaves no record of who released what, so the hold's reversibility is real within one process
  and silent across a restart. **Trigger:** the first deployment that runs the pass as a restartable
  service, at which point holds move into the monitor's durable state and `release` writes to the
  hash-chained audit log of #18.
- **Shortcut: the pass cannot make a session wait.** Ceiling: `Mode::Strict` records that a deployment
  chose to pay the latency, but nothing here orders `observe` before the reply, so it enforces
  re-checking, not waiting, and the strict-mode test counts calls rather than clock time. **Trigger:** the
  first monitor that serves decisions over the loopback transport of #20, at which point strict mode calls
  `observe` inside the request and the sampled mode queues it after the reply.

## Walkthrough

This change renders nothing: it is one library module, one integration test file and one line in
`src/lib.rs`. There is no interface, no route and no page, so there is no flow to drive and nothing to
look at.

driven: `cargo test` (including the seven doctests, two of which are `compile_fail` for `ShadowConfig`),
`cargo clippy --all-targets -- -D warnings`, `node scripts/check-planning.mjs`,
`node scripts/check-msrv.mjs`, `node scripts/check-dependencies.mjs`, `npm test`, and the gate. Every one is
a command; none is a browser flow.

recorded: nothing, because the change renders nothing. The artifact of this walk is the command output
under `## Evidence`, not a recording.

## Closing

- **The EGM pass is not run over this change.** The module was written and read back in one context,
  which is same context and never independent, so there is no fresh-eyes review of it here. The protocol
  vendored at `.agents/skills/egm-review/SKILL.md` is the protocol text and not a runnable plugin; a real
  pass needs the full plugin installed in an application that can spawn subagents.
- **The gate is green on the tree this record ships with:** score 100.0 against a floor of 90 and a
  baseline of 100, `Verdict PASS`, and the built-in slop gate at 0 findings. No rule was suppressed, no
  `#[allow]` was added, `slopbuster.baseline.json` is untouched, and no test was deleted or renamed. The
  first pass of this work added four `SB402` rows to the tree — two `snake_case` attributes, one doc-test
  line reading `").expect("`, one `CARGO_MANIFEST_DIR` and one assertion message shared with `tests/lock.rs`
  — and every one was removed from this change's own files rather than baselined: the serde renames are now
  written on the variant, and the pin fixture is addressed from the package root.
- **One thing about that gate is not this change's to settle.** `desloppify` is a third-party tool the gate
  runs only when it is installed, and CI does not install it: `.github/workflows/slopbuster.yml` has no step
  for it. On the run this record ships with, its scan picked the JavaScript lane (objective 99.7) and the
  blocking `desloppify-score` adapter passed. An earlier run of the same command in this same worktree
  picked the Rust lane instead and scored 80.3, below that adapter's 90 floor; scanning `origin/main` alone
  with `--by-language` reports 57 open issues and an 82.5% mechanical pool for the Rust lane, so that lane is
  under the floor before this change as well. Which lane desloppify measures is decided by counting files,
  so adding two `.rs` files can move it. I did not re-baseline, did not touch `slopbuster.baseline.json` and
  did not change the adapter's config; that call is the maintainer's.
- **Issue #21 is served, one half by this change and one by #16.** Built here: the sample, the alarm, the
  quarantine and its reversal, the documented default, the refusal of a rate in any document, and the
  escalation of a table that disagreed. Not built here: the TLA+ renderer and the `everystate` runner,
  which are still `OPEN` as #16, and the in-process verifier whose decision would be the fast path, which
  is #11–#15. The disagreement path is therefore proven against a double, not against a renderer.
- **M9's three questions, answered for what exists.** *Recipient:* an `Alarm` is a value in the process;
  this module names no log sink, no pager, no on-call and no dedup window, so a real deployment still
  needs a durable place to put it and a person who reads it. *Reversibility:* `Quarantine::release` is the
  one reversal, it reports whether it restored anything, it is tested in both directions, and it is
  memory-only, so a restart reverses every hold without telling anyone. *Blast radius:* a disagreement
  holds one session and escalates one table hash to "always re-checked" — it does not stop the worker,
  revoke a key or change a decision, because the pass returns an alarm and never a decision.
- **What this change deliberately does not do:** feed a disagreeing shape into the differential corpus of
  #16 (the escalation set is in memory and is not a corpus), expire a hold on a timer, bound the alarm
  list except by `take_alarms`, or report a quarantine that had to refuse because the set is full — the
  set has no capacity, which is the ceiling above.
- **What I did not verify.** No browser walk exists for this change and none could: it renders nothing.
  The re-check it compares against is a double, not a renderer (#16). Strict-mode latency is not measured,
  because the pass has no clock and no caller to wait on. The gate's `Not checked` lanes above stayed
  unchecked. The one measurement I could not make stable is the desloppify lane choice described above.
- **The diagram is unvalidated** — `validated by: not yet` stands, and the maintainer validates it after
  reading this, not before.

### Sweep answers (rule 7)

`./node_modules/.bin/slopbuster sweep` reports 47 candidate rows and 6 lane rows over 18 code files.
Nothing here fails a run; every row is answered, and each answer is an owner, an invariant, or a sentence
saying why the row is not a concept.

| kind | value | files | answer |
| --- | --- | --- | --- |
| unit-name | `version` | 8 | not a concept: the schema's own field name at three levels, each document owning its own value through its `version()` accessor. |
| unit-name | `bytes` | 6 | not a concept: a suffix on encoding names (`canonical_bytes`, `of_bytes`, `as_bytes`), each naming its own byte source. |
| unit-name | `limit` | 4 | owner: `canonical::LengthOverflow::limit` — the one place an encoding limit is decided; the three error fields only report it. |
| unit-name | `PACK_VERSION` | 3 | owner: `tests/support/mod.rs` — the one fixture constant the other two test files import. |
| unit-name | `canonical_bytes` | 3 | two artifacts, two encoders (frozen table, pin). The shared invariant is "one length-prefixing encoder", owned by `src/canonical.rs`. |
| unit-name | `of_bytes` | 3 | owner: `catalog::ArtifactDigest::of_bytes`; the tests call it. |
| shared-literal | `CARGO_MANIFEST_DIR` | 2 | not a concept: cargo's environment variable, owned by the toolchain. |
| shared-literal | `CATALOG_PIN_MISSING` | 2 | owner: `lock::DocumentError::code` — the string an operator reads, pinned by the test that asserts it. |
| shared-literal | `TABLE_AMBIGUOUS_TRANSITION` | 2 | owner: `spec::SpecError::code` — one owner per stable code, and the test that names it is the guard against a rename. |
| shared-literal | `TABLE_DUPLICATE_STATE` | 2 | owner: `spec::SpecError::code` — one owner per stable code, and the test that names it is the guard against a rename. |
| shared-literal | `TABLE_DUPLICATE_TRANSITION` | 2 | owner: `spec::SpecError::code` — one owner per stable code, and the test that names it is the guard against a rename. |
| shared-literal | `TABLE_INVALID_NAME` | 2 | owner: `spec::SpecError::code` — one owner per stable code, and the test that names it is the guard against a rename. |
| shared-literal | `TABLE_MALFORMED` | 2 | owner: `spec::SpecError::code` — one owner per stable code, and the test that names it is the guard against a rename. |
| shared-literal | `TABLE_MISSING_ENTRY` | 2 | owner: `spec::SpecError::code` — one owner per stable code, and the test that names it is the guard against a rename. |
| shared-literal | `TABLE_TOO_LARGE` | 2 | owner: `spec::SpecError::code` — one owner per stable code, and the test that names it is the guard against a rename. |
| shared-literal | `TABLE_UNENCODABLE` | 2 | owner: `spec::SpecError::code` — one owner per stable code, and the test that names it is the guard against a rename. |
| shared-literal | `TABLE_UNKNOWN_FIELD` | 2 | owner: `spec::SpecError::code` — one owner per stable code, and the test that names it is the guard against a rename. |
| shared-literal | `TABLE_UNKNOWN_STATE` | 2 | owner: `spec::SpecError::code` — one owner per stable code, and the test that names it is the guard against a rename. |
| shared-literal | `allow` | 2 | owner: `shadow::Decision` — the word `Display` and the serialised alarm use, asserted as JSON in the test. |
| shared-literal | `approval` | 2 | owner: `spec::Taint` — the taint spelling the fixtures write. |
| shared-literal | `deny` | 2 | owner: `shadow::Decision`, as above. |
| shared-literal | `disagreement` | 2 | owner: `shadow::AlarmKind` — the wire word for the variant, compared against the serialised record in the test. |
| shared-literal | `entry` | 2 | owner: `spec::TABLE_KEYS` — the schema's key list; the test writes the same key. |
| shared-literal | `filesystem` | 2 | fixture pack id; owner `tests/support/mod.rs`. |
| shared-literal | `fs.read` | 2 | fixture tool name; owner `tests/support/mod.rs`. |
| shared-literal | `notes` | 2 | fixture pack name; owner `tests/lock.rs`. |
| shared-literal | `pin-emit` | 2 | cargo feature name; owner `Cargo.toml`. |
| shared-literal | `sha256:` | 2 | owner: `catalog::ArtifactDigest` — one digest prefix, and the test writes a digest. |
| shared-literal | `snake_case` | 2 | not a concept: a serde attribute string, owned by serde. |
| shared-literal | `state.id` | 2 | owner: `spec::validate` — a field label in a refusal, one call site per field. |
| shared-literal | `tool` | 2 | owner: `spec::TRANSITION_KEYS`; the catalog test writes a pack entry. |
| shared-literal | `transition.from` | 2 | owner: `spec::validate` — the field label a refusal carries. |
| shared-literal | `transition.to` | 2 | owner: `spec::SpecError::code` — one owner per stable code, and the test that names it is the guard against a rename. |
| shared-literal | `transition.tool` | 2 | owner: `spec::SpecError::code` — one owner per stable code, and the test that names it is the guard against a rename. |
| shared-literal | `version` | 2 | two schemas, two key lists; each list owns its own `version` key. |
| unit-name | `DuplicateState` | 2 | owner: `spec::SpecError`; the test matches the variant. |
| unit-name | `LOCK_VERSION` | 2 | owner: `src/lock.rs`; `pin_emit` reads it. |
| unit-name | `MAX_TABLE_BYTES` | 2 | owner: `src/spec.rs`; the test reads the constant rather than repeating the number. |
| unit-name | `SampleRate` | 2 | owner: `shadow::SampleRate`; the test imports it. |
| unit-name | `UnknownState` | 2 | owner: `spec::SpecError`. |
| unit-name | `UnsupportedVersion` | 2 | owner: `lock::DocumentError`. |
| unit-name | `as_bytes` | 2 | not a concept: the standard library's `str::as_bytes`. |
| unit-name | `from_state` | 2 | owner: `spec::Transition::from_state`. |
| unit-name | `rate` | 2 | not a concept: a local binding for a `SampleRate`; the type owns the value. |
| unit-name | `state` | 2 | the domain word for one node of the frozen table; owner `spec::State`. |
| unit-name | `status` | 2 | not a concept: node's `spawnSync().status`, owned by each script. |
| unit-name | `to_le_bytes` | 2 | not a concept: the standard library's integer method. |

Lane rows, which the sweep reports as `missing` because no lane is classified in the config:

- **mutation** (10 files): partly answered and the lane stays unclassified. `npm test` is a suite of
  proofs that each Node gate fails when it should, and `tests/shadow.rs` asserts on the alarm and on both
  directions of the hold, so a wrong comparison fails a test. There is no mutation run over the Rust
  crates, and no owner for one.
- **fuzz** (3 files): `spec::parse` refuses an oversized document before parsing and has 26 tests over
  malformed tables, but there is no fuzz corpus; the renderer from #16 is the next parser that wants one.
- **model** (1 file): the TLA+ model is checked in CI by `npm run model:check` and stays red-detecting by
  `model:red`. The shadow pass calls no model, and no invariant is modelled for it.
- **dst** (no signal in this tree): not a concept for this change. The pass has no clock, no scheduler and
  no network — there is nothing for a clock or a scheduler to misbehave against, which is why
  `escalation` and holds are in memory rather than timed.
- **chaos** (2 files): the one dependency this module assumes is the re-check, and its absence is the
  handled case: `Recheck::Failure` raises `SHADOW_RECHECK_UNAVAILABLE` instead of reading as agreement.
  The crate itself opens no socket and reads no file at run time.
- **inventory** (6 files): `scripts/check-dependencies.mjs` is the inventory gate for crates, and each
  concept this record names has a file owner — `src/shadow.rs` for the pass, its alarm and its holds,
  `tests/shadow.rs` for the disagreement path. Nothing in the sweep's inventory lane is unowned.

### As built

The plan above with what the implementation settled: the table hash is computed by the pass rather than
handed in, so an alarm cannot name a different table than the one the re-check saw; and a re-check that
cannot run is its own alarm rather than a silent agreement.

```mermaid
flowchart LR
  subgraph entry [one entry point]
    O[observe facts] --> SEL{selected}
    SEL -- no --> NONE[None: no hash, no call]
    SEL -- yes --> HASH[table_hash of facts.table]
  end
  subgraph answer [one answer]
    HASH --> REQ[RecheckRequest: session, table, both hashes, fast]
    REQ --> CALL[recheck]
    CALL -- same decision --> NONE
    CALL -- other decision --> DIS[AlarmKind::Disagreement]
    CALL -- Err --> UNAV[AlarmKind::Unavailable]
  end
  DIS --> HOLD[Quarantine::hold + escalate table hash + record alarm]
  UNAV --> REC[record alarm only]
  HOLD --> OUT[Some alarm]
  REC --> OUT
  OUT --> REL[release lifts one hold, and reports whether it did]
```
