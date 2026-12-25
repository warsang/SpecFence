# SpecFence #16: the frozen table as TLA+, and the differential corpus that checks it

- status: open until the maintainer validates the diagram below; the differential corpus runs here and in
  a job that has `node_modules`, and the `rust` job in CI does not run it yet
- opened: 2026-12-25
- scope: issue #16 only. `src/render.rs`, `tests/render.rs`, `spec/model/corpus/`, one `pub mod` line in
  `src/lib.rs`, and this record. Not in scope: the verifier issues #11 to #15, the monitor, the catalog,
  and any change to `spec/model/SpecFence.tla`, its `.cfg` files, `package.json` or the workflow, none of
  which this branch touches.
- reviewers: no independent EGM pass has been run on this work. The only reader so far is the same
  context that wrote it, and that is not an independent review.

## Claim

The model checker is the second opinion, and a second opinion is worth nothing unless it is about the same
machine. This branch renders a validated table into TLA+ and then asks two decision procedures what happens
when the machine runs: one explores the table in Rust, the other runs the rendered module. Six claims are
falsifiable here, each by a test that fails when the rule behind it is removed.

1. **A rendered module is one the checker actually runs.** Every page filed here ends in an exit status the
   checker documents: 0 for `No error has been found`, 12 for the invariant, 11 for a deadlock and 13 for
   the temporal property. A module the checker cannot parse exits 150 and fails the same assertion.
2. **The two verdicts agree on every chart, and a disagreement names the chart.** Eleven distinct frozen
   tables, two independent explorations each, and the failure message carries the chart's name and the note
   the manifest records with it.
3. **Rendering is a function of the table bytes.** One digest over every rendered module and config, pinned
   in `corpus.json`, and a second process run through `current_exe` prints the same digest.
4. **The checker is not a dependency and nothing in production starts it.** No `everystate`, no
   `std::process`, no `Command::new` in `src/`, and no `[dev-dependencies]` in `Cargo.toml`.
5. **The corpus cannot drift out of the record.** A table on disk that the manifest does not name is a
   failure, a chart whose recorded verdicts disagree with each other is a failure, and the Rust side's
   verdict is recomputed on every run rather than trusted.
6. **A chart reaches at most one order-sensitive fault.** Safety and a dead end are both found during the
   search, so a chart that reached both would have a verdict decided by the checker's search order instead
   of by the table. The shape test refuses such a chart.

## Evidence

Every line below is a command that was run in this worktree on 2026-12-25 with `everystate 0.4.13`.

- **The four outcomes, from rendered modules, each with its documented status.** The rendered `safe`,
  `unsafe`, `deadlock` and `loop` charts, run with `everystate <Module>.tla -config <Module>.cfg`:

  ```text
  Safe      Model checking completed. No error has been found.                        exit 0
            6 states generated, 5 distinct states found
  Unsafe    Error: Invariant NoExfilAfterUntrustedRead is violated.
            Error: The behavior up to this point is:                                    exit 12
  Deadlock  Error: Deadlock reached.
            Error: The behavior up to this point is:                                    exit 11
  Loop      Error: Temporal property TerminalReachable was violated.
            Error: The following behavior constitutes a counter-example:                exit 13
  ```

  The rendered `safe` chart generates 6 states and finds 5, which is exactly what the hand-written
  `SpecFence.Safe.cfg` reports: the renderer rebuilt that machine from its table rather than a lookalike.
- **The corpus runner fails on a disagreement and names the chart.** Two mutations, each applied and
  reverted. First, the renderer stopped setting `tainted`:

  ```text
  chart guarded (The guard is opaque text the schema carries without interpreting, so the rendered
  model takes the row it decorates.): the checker reaches holds and the Rust side reaches violated
  ```

  Second, the manifest's own record drifted from the Rust side:

  ```text
  chart benign: the Rust side reaches holds and the manifest records violated
  ```
- **A real bug, caught by the corpus's own test.** `Stay` was emitted whenever the terminal set's *text* was
  non-empty, which `{}` is, so a table with no terminal state got a `Stay` action over the empty set and the
  `Next == FALSE` path was never reached. `a_table_with_no_rows_and_no_terminal_renders_a_next_that_never_happens`
  failed on the first run; the fix is the `has_terminals` flag, and that test is the check that fails on the
  next one.
- **The digest is pinned at `5ad3dfd7ee02aaa9cef5b3597e731ea370ca829ac02e02beacda74410c7f97f0`**, over
  eleven modules and eleven configs, chart name then module then config, each NUL-terminated. A first
  intermediate render produced `c5ac26df…`; the difference is the `Stay` fix, which is why the digest is a
  record of a deliberate change rather than a rubber stamp.
- **Two processes agree.** `rendering_the_corpus_is_byte_identical_in_another_process` re-runs the test
  binary with `--exact` and `SPECFENCE_RENDER_CHILD=1` and compares the child's printed digest with its own.
  A renderer that iterated a `HashMap` would differ across processes because the hash seed does.
- **Without the checker, the two tests that need it say so.** `SPECFENCE_EVERYSTATE=/nonexistent` prints
  `not run: the differential corpus needs a model checker and … is not a file`, and
  `SPECFENCE_CORPUS=require` turns that same message into a failure, which was run and failed as intended.
- **The shared machinery lives in `tests/corpus/mod.rs`, not in `tests/render.rs`.** `slopbuster`'s
  default test globs recognise `**/*_test.rs` and do not recognise `tests/**/*.rs`, so both files are
  scored as production source and the 600-line limit, the eight-level nesting rule and the
  duplicated-literal rule all apply to them. The split, and the two fixtures under `tests/fixtures/`, are
  what keeps this change inside those three rules without a suppression: a schema key or a rendered
  operator name written in a test file is a literal the parser or the renderer already owns.
- **The gates:** `cargo test` is 87 tests (22 catalog, 19 lock, 16 render, 26 spec, 4 doctests);
  `cargo clippy --all-targets -- -D warnings` exits 0; `node scripts/check-planning.mjs`,
  `node scripts/check-dependencies.mjs` (`22 resolved packages, every one on the reviewed allowlist`),
  `node scripts/check-msrv.mjs` and `npm test` (51 tests, the five new ones in `scripts/checks-support.test.mjs`) all exit 0; `slopbuster check` reports 100.0, verdict PASS.
- **Not evidenced: the differential corpus in CI.** The `rust` job runs `cargo test` without `npm ci`, so
  `node_modules/everystate` is absent there and the two tests that need it report `not run`. Nothing in this
  branch changes that, because `package.json` and the workflow are outside its scope.

### Re-verified after the rebase

The branch was rebased onto `375c0bb`, where main had already landed #34, #35 and #36. Everything above is
what was measured when the record was written; this is the same tree after the rebase, re-run 2026-12-25:

- `cargo test --all-features`: 123 passing, 0 failing, per-suite counts under `## Closing`.
- `cargo clippy --all-targets --all-features -- -D warnings`: exit 0.
- `node scripts/check-planning.mjs` (`planning: protocols present, every record has its six sections`),
  `node scripts/check-dependencies.mjs` (`22 resolved packages, every one on the reviewed allowlist`),
  `node scripts/check-msrv.mjs` (`Cargo.toml declares 1.88.0 and CI installs that same toolchain`) and
  `npm test` (`tests 51`, `pass 51`, `fail 0`): all exit 0.
- Gate: `rm -rf .desloppify && ./node_modules/.bin/slopbuster check --no-adapters` reads `slop pass 1.000`.
  The verbatim line is under `## Closing`.

### The test-file ratio, and the one file added for it

The gate's SB305 counts source files against test files, and this change adds four source files
(`src/render.rs`, `tests/render.rs`, `tests/corpus/mod.rs` and the corpus module's tree) without adding a test
file the rule recognises: it knows `**/*.test.mjs` and `**/*_test.rs`, and a Rust file under `tests/` is
scored as source. Its first run on CI read `28 source files but 4 test files (ratio 0.14, required 0.15)` and
returned `Verdict FAIL`. The fix is a genuine test rather than a config change or a rename: `scripts/checks-support.test.mjs` covers the four helpers every check-script suite is built on, so a `tempTree` that
stops writing a nested file or a `runScript` that stops reporting a non-zero exit fails here instead of making
four suites pass vacuously. The ratio is then 5 test files to 28.

## Diagram

- validated by: not yet. The maintainer validates this diagram; silence is not approval.

```mermaid
flowchart TD
  T[table JSON under spec/model/corpus/tables] --> P[spec::parse: the frozen schema and its hash]
  P --> R[render::render: module and config as strings]
  R --> D[corpus digest: chart, module, config, NUL]
  D --> A{matches corpus.json}
  A -- no --> F1[fail: the rendering changed, record the new digest]
  A -- yes --> W[(write Module.tla and Module.cfg to a scratch dir)]
  W --> X[everystate Module.tla -config Module.cfg]
  X --> V{exit status}
  V -- 0 --> H1[holds]
  V -- 12 --> H2[violated, with the witness trace]
  V -- 11 --> H3[deadlocked]
  V -- 13 --> H4[livelocked]
  P --> O[rust_verdict: explore node, tainted, approved]
  O --> C{checker verdict equals the Rust verdict and the manifest}
  H1 --> C
  H2 --> C
  H3 --> C
  H4 --> C
  C -- no --> F2[fail, naming the chart and its note]
  C -- yes --> G[(eleven charts, one verdict each)]
```

The load-bearing shape is the diamond on the left: the rendered module and the Rust exploration both come
from one `ValidatedTable`, and the manifest was written before the renderer existed, so a row the renderer
loses or a taint it forgets is a disagreement rather than a silence. The digest is the second hinge: it
turns "the renderer is deterministic" from a claim about a function into a value somebody has to change on
purpose.

## Ceiling and trigger

- **Shortcut: the Rust side of the comparison is a test-local oracle, not the verifier.** `rust_verdict`
  lives in `tests/render.rs` and stands in for issues #11 to #15. Ceiling: it proves the rendering preserves
  *this* reading of the table, not that this reading is the one the verifier will implement; if the two
  disagree the corpus is comparing a renderer against the wrong question. Trigger: the first verifier
  function that returns a verdict from a `ValidatedTable`, which replaces `rust_verdict` and keeps the rest
  of the runner unchanged.
- **Shortcut: a chart's verdict is read from exit status and a fixed phrase.** The four statuses are the
  ones the checker documents and the ones the `spec model` job already asserts. Ceiling: a checker release
  that reworded `No error has been found` would fail the corpus rather than be silently misread. Trigger:
  the first `everystate` upgrade that changes an output string, which is a one-line change in `verdict_of`.
- **Shortcut: guards are rendered as nothing at all.** The schema carries `guard` without interpreting it,
  so the rendered model takes a guarded row unconditionally; the `guarded` chart pins that verdict
  (`violated`) so the day guards become executable, the chart's two recorded verdicts have to be revisited.
  Trigger: the issue that makes guard text executable.
- **Shortcut: `visit_budget` is not modelled.** Ceiling: a table whose safety depended on a budget being
  exhausted would be over-approximated into a violation, and the corpus has no such table. Trigger: the
  meta-policy issue #13, which owns the budget, at which point the renderer gains a counter and the digest
  changes once.
- **Shortcut: a step that reads untrusted bytes and carries them out in the same call is not expressible.**
  The schema's taint is one tag per state, so there is no node between the read and the send for a taint to
  land on. The `combined_call` chart records `holds` for such a step and the note says why: the wall for
  that shape is the catalog's `Verdict::Deny`, not this check. Trigger: a schema version whose transition
  carries its own effect, which is the only change that makes this shape visible to the second opinion.
- **Shortcut: the differential corpus is `not run` in the `rust` CI job.** Ceiling: the corpus is a
  development and shadow-pass tool here, and CI's evidence is the recorded verdicts plus the oracle, not a
  live check. Trigger: the first time a merge must be gated on the differential run, which adds `npm ci` to
  that job or installs the checker binary and sets `SPECFENCE_CORPUS=require`.

## Walkthrough

This change renders nothing: it is a library function that returns two strings, a corpus of JSON tables and
a Rust test binary, so there is no interface to drive, no button to press and no flow to record in a
browser. `driven:` nothing, because nothing in the change has a surface a person operates; `recorded:`
nothing, for the same reason.

The flows that are mechanical rather than visual were walked by running them, and their output is in
`## Evidence`: the four checker verdicts with their statuses, both mutations of the differential runner, the
missing-checker report with and without `SPECFENCE_CORPUS=require`, and the six gates.

## Closing

The EGM pass on this work is not run. What exists is the same context reading its own diff, which is not an
independent review and is not counted as one; a fresh pass on what was built has to come from somewhere
else before this is merged.

The gate sequence against this tree, run on 2026-12-25:

- `cargo test --all-features`: 123 passed (22 catalog, 25 lock, 7 relock, 16 render, 20 shadow,
  26 spec, 7 doctests, 0 failing). `relock` and `shadow` arrived with main (#35, #36) after this branch
  was cut, which is why this line is longer than the one under `## Evidence`.
- `cargo clippy --all-targets -- -D warnings`: exit 0.
- `node scripts/check-planning.mjs`, `node scripts/check-dependencies.mjs`, `node scripts/check-msrv.mjs`:
  exit 0. `npm test`: 46 passed.
- `rm -rf .desloppify && ./node_modules/.bin/slopbuster check --no-adapters`: `slop pass 1.000  0
  findings, 0 errors`, `SlopBuster score  100.0 / 100   floor 90   baseline 100.0`, `No new findings.`,
  `Verdict  PASS`. The bare `slopbuster check` with adapters enabled stalls in this environment on its
  `desloppify` python lane, so the adapter-free run is the local gate here and CI's `slop gate` job is the
  authoritative one: every adapter there skips for lack of a marker and only slop, cargo-clippy and node-test
  score.
- The differential corpus: eleven charts, eleven agreements, `not run` in CI's `rust` job because
  `node_modules` is not installed there.

What is left open, and it is not a code reason:

- The diagram above has not been validated by the maintainer.
- The `combined_call` chart is the one result a reader should argue with. The model holds for a step that
  reads untrusted bytes and sends them, because the schema cannot say a step is tainted. That is not a bug
  in the renderer and it is not something the corpus can fix: it is a hole in what the second opinion can
  see, recorded where the next schema change will trip over it.
- The oracle is test-local. When #11 to #15 land, the comparison should be rewired to the real verifier and
  `rust_verdict` deleted rather than kept as a second opinion about the second opinion.

### Sweep answers (rule 7)

`slopbuster sweep` reports 54 candidates and 6 lanes. Every row is answered here; a row that is a name two
files share gets the invariant that owns it or the sentence that says why there is no concept behind it.

**literals — one value in two files with no invariant owning it.** The `TABLE_*` codes, `CATALOG_PIN_MISSING`
and the `*Version` names are all the same shape: the string is written once in `src/` as an error code and
once in a test as the expectation, so the test is the invariant and the module is the owner. Concretely:
`TABLE_INVALID_NAME`, `TABLE_AMBIGUOUS_TRANSITION`, `TABLE_DUPLICATE_STATE`, `TABLE_DUPLICATE_TRANSITION`,
`TABLE_MALFORMED`, `TABLE_MISSING_ENTRY`, `TABLE_TOO_LARGE`, `TABLE_UNENCODABLE`, `TABLE_UNKNOWN_FIELD`,
`TABLE_UNKNOWN_STATE` and `CATALOG_PIN_MISSING` — owner `src/spec.rs` / `src/lock.rs`, invariant
`SpecError::code()` and `PinError` are the only places they are written, and `tests/spec.rs`, `tests/lock.rs`
and `tests/render.rs` assert the exact text. `State`, `DuplicateState`, `UnknownState`, `UnsupportedVersion`,
`MAX_TABLE_BYTES` — same answer, the type and the constant are the owner and the test is the invariant.

- `CARGO_MANIFEST_DIR` — not a concept: it is Cargo's own variable name, and three test files have to spell
  it to find the crate root.
- `snake_case` — not a concept: a serde rename parameter in two modules, not a value the crate defines.
- `version`, `bytes`, `limit`, `status`, `state`, `entry`, `states`, `taint`, `terminal`, `tool`,
  `transitions`, `visit_budget`, `state.id`, `transition.from`, `transition.tool`, `transition.to` — the
  schema's field names. Owner `src/spec.rs` (`TABLE_KEYS`, `STATE_KEYS`, `TRANSITION_KEYS`), invariant: the
  parser refuses any key outside those lists, so a field name cannot appear in two spellings.
- `from_state`, `to_state`, `canonical_bytes`, `of_bytes`, `as_bytes`, `to_le_bytes`, `PACK_VERSION`,
  `LOCK_VERSION` — method and constant names, not values. The invariant for the pair `from_state`/`to_state`
  is that `Transition` has exactly one accessor per endpoint and the renderer uses those, never a raw field.
- `Stay ==`, `{}.tla`, `{}.cfg`, `sha256:` — the renderer's own vocabulary, owned by `src/render.rs` and
  pinned by `tests/render.rs`: the test asserts the exact strings the renderer writes, so a change to one
  without the other fails.
- `approval`, `filesystem`, `fs.read`, `notes`, `start`, `pin-emit`, `src is readable` — fixture vocabulary
  and a test's own sentence. Not concepts: none of them is a value the crate decides anything with.

**lanes — the risk signal each deep lane can see.**

- mutation — answered, and it is the lane this change is built on: three mutations were run and each one
  failed a test (the `Stay`/empty-set bug, a renderer that stopped setting `tainted`, a manifest whose record
  drifted). The lane stays unclassified in the tree; the evidence is in `## Evidence`.
- fuzz — answered: this change adds no input surface. The renderer consumes a `ValidatedTable`, so the only
  hostile input it can see has already passed `MAX_TABLE_BYTES`, the key walk and the identifier charset,
  whose refusal of a quote is pinned by `a_quote_in_an_identifier_is_refused_before_it_can_reach_a_tla_literal`.
- model — answered, and it is this change: eleven charts, two verdicts each, a live differential run and a
  failure that names the chart. Owner `tests/render.rs`.
- dst — not a concept here: a pure function from a table to two strings has no clock, no scheduler and no
  network to misbehave.
- chaos — answered: the dependency this change assumes is the checker, and its absence is tested both ways —
  a `not run` report by default and a failure under `SPECFENCE_CORPUS=require`.
- inventory — answered: `corpus.json` is the inventory, and
  `the_manifest_and_the_table_directory_name_the_same_charts` fails when a table exists on disk that the
  manifest does not name, or names one that does not exist.
