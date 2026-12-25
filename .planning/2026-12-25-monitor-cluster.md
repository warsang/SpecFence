# The monitor cluster: a decision, a record of it, an approval bound to it, and a worker with no key

- issue: #17 "O(1) frozen-table lookup with a closed, fail-closed error enum", #18 "hash-chained audit log
  written before execution", #19 "bind approval to the exact call, single use, with a TTL", #20 "deprive the
  worker: loopback transport, per-session tokens, monitor holds the keys"
- branch: `vibe/monitor`, opened against `origin/main` at `a77ccca`
- opened: 2026-12-25
- scope: `src/monitor.rs` plus `src/monitor/{deny,call,table,audit,approval,session,wire}.rs`,
  `tests/monitor.rs`, two fixtures, and one `pub mod monitor;` line in `src/lib.rs`

## Claim

`main` holds no monitor: `git grep -n monitor origin/main -- 'src/*'` returns two doc comments and no code,
so no acceptance of #17, #18, #19 or #20 is already met and nothing here is padding. This change is the
runtime enforcement point, and it claims five things, each falsifiable by a test on this branch.

1. **Every unknown resolves to a denial from a closed set.** `Deny` has six variants, each with a stable code,
   no payload and no `#[non_exhaustive]`; `Refusal` has four for a frame that never became a decision. The
   decision has no default arm: an unknown state, an unknown tool, a tool with no row in this state, a state
   with no transition left after its guards decline, a terminal state, a caller whose claimed state is not the
   session's own, and a guard that panics all end at a code. `Deny::code` and `Refusal::code` match every
   variant without a wildcard, so a new variant fails to compile before it can reach a worker without a code,
   and `ALL` is kept honest by an in-crate match that a test walks.
2. **The record is written before the effect, and the chain catches a single line.** `prepare` resolves,
   consumes the approval, appends the admit line and advances the session; `run` executes and appends the
   completion. A `Ready` cannot be cloned and `run` takes it by value, so one admit is at most one execution.
   Each line carries the hash of the line before it and the digest of its own payload, so deleting, swapping
   or rewriting one line is reported at the first index that no longer verifies, with the reason. Arguments
   are recorded as their digest and never in clear, and a value the worker supplies is written only if every
   byte is in the log's own field alphabet, so a state name cannot forge a line.
3. **Approval is a grant for one call, not for a shape.** A grant records the session and the call hash,
   which binds the tool id to the canonicalised arguments, and consuming it is the removal, so the same grant
   cannot authorise a second call, the same call twice, or a call in another session. It expires, and an
   expired, spent or mismatched grant denies with `TRANSITION_DENIED` and is logged like any other decision.
   A grant presented for the wrong call is refused and kept, so guessing the id cannot burn it.
4. **The worker has no key and no route it does not go through.** The worker's whole surface is
   `Monitor::serve(&str) -> String`. The upstream credentials live in a `Credential` with a private field, no
   public constructor and a redacted `Debug`, and the monitor is the only thing that names one. A session is a
   `SessionId` that may be logged and a `SessionToken` that may not: no `Display`, redacted `Debug`, and the
   monitor stores only a digest of it. A missing, wrong, ended or malformed attempt is refused and logged,
   and the token and the credentials are absent from every reply and every log line.
5. **The lookup's cost does not follow the table's size.** The table is indexed once into a map of states to a
   map of tools, so a decision is two hash lookups whatever the table holds. A measurement over tables of 10,
   100 and 1000 states reports the per-decision cost, and the assertion fails at a ratio a scan would produce.

## Evidence

Everything below was run in this worktree, on the tree this record is committed with.

- `cargo test --all-features` on this branch rebased onto `6264ef3`: 2 unit, 22 `tests/catalog.rs`, 22
  `tests/compiler.rs`, 25 `tests/lock.rs`, 23 `tests/monitor.rs`, 7 `tests/relock.rs`, 16 `tests/render.rs`, 20
  `tests/shadow.rs`, 26 `tests/spec.rs`, 16 doctests: 179 passing, 0 failing. The `compiler`, `relock`,
  `render` and `shadow` suites arrived with main (#35, #36, #39, #40) after this branch was cut, which is why
  they are not this change's tests.
- `cargo clippy --all-targets -- -D warnings`: clean, no warnings.
- `node scripts/check-planning.mjs`: `planning: protocols present, every record has its six sections`.
- `node scripts/check-dependencies.mjs`: 22 resolved packages, every one on the reviewed allowlist. No
  dependency is added: the hash chain, the canonical encoder and the token source are std plus `sha2`, which
  the table hash already used.
- `npm test`: 50 passing, 0 failing (the Node suite of `scripts/*.test.mjs`, four of them new: see below).
- **Gate:** `rm -rf .desloppify && ./node_modules/.bin/slopbuster check --no-adapters` reports
  `slop pass 1.000 0 findings, 0 errors`, `SlopBuster score 100.0 / 100 floor 90 baseline 100.0`,
  `No new findings.`, `Verdict PASS`, after the four findings below were fixed. The adapter-free run is
  the local gate here: the bare `slopbuster check` stalls on its `desloppify` lane in this environment,
  and CI's `slop gate` job is the authoritative one.
  `BUDGET_EXHAUSTED`, `CATALOG_MISMATCH` at the call and at construction, and the three-size measurement.
  #18 — delete, swap and field-rewrite each named at the first bad index, the admit-without-completion crash
  window driven through `prepare`, no argument value in the log, a hostile state name that cannot forge a
  line, and a 500-entry verify whose count and head are asserted with its cost printed. #19 — a different
  call refused under one grant, the second use refused, the TTL refused, two racing threads on one grant with
  exactly one execution, key order and whitespace stable while `"1"` and `1` differ, and a grant that cannot
  cross sessions. #20 — missing, wrong, ended and malformed tokens, two sessions that do not share state, and
  five hostile frames that reach no upstream and never see a secret.
- **What was measured, not asserted:** the per-decision nanoseconds at 10/100/1000 states and the ns/entry of
  chain verification are printed by the tests. The assertions around them are smoke alarms with a wide bound,
  not proofs; see `## Ceiling and trigger`.


### The gate run, and the four findings it made me fix

The first gate run on this branch was not the pass the bullet above describes. It read `slop FAIL 0.950`,
`11 findings, 1 errors`, against a baseline of 100.0, and every finding was in code this change added:

- **SB305, an error**: `30 source files but 4 test files (ratio 0.13, required 0.15)`. The seven new
  `src/monitor/*.rs` files raised the source count and the rule recognises a Node test by `*.test.mjs`, so the
  fix is a genuine test rather than a re-baseline or a rename: `scripts/clean-tool-state.test.mjs` pins
  `scripts/clean-tool-state.mjs`, the script `npm run check` runs before every gate, which had no test at all.
  It proves the state directory goes with everything inside it, that a neighbouring tool directory, a nested
  same-name directory and a `-backup` sibling survive, that a clean tree is a silent pass, and that the
  no-argument form cleans the working directory. Pointing the script at `.desloppify-typo` fails three of the
  four tests, which is the check that they can fail.
- **SB503, one site**: the deep `match` in `Monitor::resolve` became `fn guard_admits(...) -> Result<bool, Deny>`
  called with `?`. Same three answers; the panicking-guard test still catches a regression, and admitting on
  `Err(_)` fails it.
- **SB402, nine literals with no owner**: `CATALOG_MISMATCH` is now one `pub(crate) const` in `src/catalog.rs`
  read by both `Deny::code()` and `LockError::code()`, so two types answering one condition cannot drift.
  `COMPLETED` is a constant in `src/monitor/wire.rs` with a `verb()` for the reply field. `TRANSITION_DENIED`
  left a doc comment that restated a code `Deny::code` already owns. Two identical assertion bodies became one
  `assert_codes_are_distinct` helper. The pin path and the tool name moved into `tests/support/mod.rs`, which
  already owned the other tool names. The inline table and the benchmark's state row became fixtures
  (`tests/fixtures/monitor.json`, `tests/fixtures/state.json`, `tests/fixtures/open_end.json`) read by the
  doctests instead of re-written in them.

Nothing was suppressed, no test was renamed or deleted, and the baseline was not touched. One doctest got
stronger rather than quieter: the `Monitor::new` example asserted `reply.contains("COMPLETED")` and now asserts
`assert_eq!(monitor.run(ready), Reply::Completed("done"))`, which pins the typed reply and the upstream output.
The properties the change is for were re-mutated afterwards: a panicking guard admitted, a renamed audit token,
a non-terminal fixture state and a renamed completion word each fail the suite.


## Diagram

- validated by: not yet. The maintainer has not answered on this diagram, so it records the plan this branch
  followed and nothing downstream may treat it as approved.

```mermaid
flowchart TD
  subgraph input [what arrives]
    F["frame: token, state, tool, args, approval?"]
  end
  subgraph decide [prepare: nothing executes before this returns]
    F --> TOK{"token digest names an open session?"}
    TOK -- no --> REF[Refusal: NO_TOKEN / WRONG_TOKEN / ENDED / MALFORMED]
    TOK -- yes --> DEC{"args are an object and canonicalise?"}
    DEC -- no --> DENY1[Deny: ARGUMENT_INVALID]
    DEC -- yes --> OWN{"claimed state is the session's own?"}
    OWN -- no --> DENY2[Deny: TRANSITION_DENIED]
    OWN -- yes --> CLK{"state older than its deadline?"}
    CLK -- yes --> DENY3[Deny: STATE_TIMEOUT]
    CLK -- no --> ROW{"a row for state and tool, not terminal?"}
    ROW -- no --> DENY2
    ROW -- yes --> GRD{"a guard admits a successor?"}
    GRD -- panic --> DENY4[Deny: INTERNAL_DENY]
    GRD -- no --> DENY2
    GRD -- yes --> CAT{"pinned, admitted, and the key is held?"}
    CAT -- no --> DENY5[Deny: CATALOG_MISMATCH]
    CAT -- yes --> BUD{"target state inside its visit budget?"}
    BUD -- no --> DENY6[Deny: BUDGET_EXHAUSTED]
    BUD -- yes --> APR{"approval state? then consume a grant for this call"}
    APR -- no grant --> DENY2
    APR -- yes --> LOG["append ADMIT to the chain, advance the session"]
  end
  subgraph effect [run: only from a Ready]
    LOG --> READY[Ready: not Clone, moved into run]
    READY --> UP["upstream call with the held credential"]
    UP --> DONE["append COMPLETE, reply the payload"]
    UP -- error --> FAIL["append FAILED, reply INTERNAL_DENY"]
  end
  REF --> CHAIN[(audit chain)]
  DENY1 --> CHAIN
  DENY2 --> CHAIN
  DENY3 --> CHAIN
  DENY4 --> CHAIN
  DENY5 --> CHAIN
  DENY6 --> CHAIN
```

## Ceiling and trigger

- **Shortcut: the guard language is issue #14's and this branch does not invent one.** `OpaqueGuards` admits
  only a successor that carries no guard text, so a table row with a guard is denied rather than treated as
  satisfied. Ceiling: a chart that uses guards cannot execute through this monitor at all, which is the
  conservative reading and also a real gap in coverage. **Trigger:** #14 lands the evaluator and its
  disjointness rule, at which point `OpaqueGuards` is replaced by the real implementation behind the same
  trait and a guarded row becomes executable.
- **Shortcut: the wire is a string, not a socket.** The transport is modelled as a frame in and a frame out,
  and the deployment owns the socket, the namespace and the seccomp filter. Ceiling: this branch proves the
  monitor refuses a frame it has no session for, and proves the credential cannot be named from the worker's
  side; it does not prove that a worker process cannot open a socket of its own, because that is a property of
  the deployment's sandbox and not of a library. **Trigger:** the first packaged deployment, at which point
  the transport trait gets a unix-domain implementation, the namespace and seccomp profile ship beside it, and
  a fixture test asserts the worker's own `connect` fails.
- **Shortcut: the token source is std alone.** `StdEntropy` is keyed SipHash-1-3 over a counter chained into
  itself, with a key the OS supplies once per process, and it cannot fail: a degenerate platform seed would
  still produce bytes. Ceiling: the bytes are unpredictable to anything that cannot read this process's
  memory, and nothing here proves they are unpredictable to something that can, nor that the platform seed was
  good. **Trigger:** the first deployment whose threat model includes a hostile process in the same address
  space, at which point `Entropy` is implemented over `getrandom` and `StdEntropy` is deleted rather than kept
  as a fallback.
- **Shortcut: the audit sink is whatever the deployment wires in.** `MemorySink` is in-memory by design, and
  the `Sink` contract says a line must be durable before `append` returns; nothing in this crate can enforce
  that a file sink called `fsync`. Ceiling: a deployment on `MemorySink` has a tamper-evident chain over
  entries it does not survive, and the admit-before-effect guarantee degrades to "recorded before the effect
  if the process lived". **Trigger:** the first deployment that reads the log after a crash, at which point a
  file sink with `sync_all` ships in this crate and `MemorySink` is marked test-only in the docs.
- **Shortcut: `catch_unwind` needs an unwinding build.** A panic in a guard is answered as `INTERNAL_DENY`
  only while the profile unwinds. Ceiling: under `panic = "abort"` the injected fault kills the process, which
  is still fail-closed for the call (it never executes) but is no longer a code the worker receives.
  **Trigger:** the first release profile that sets `panic = "abort"`, at which point the decision runs in a
  child process or the fault is caught at a boundary that can restart the decision.
- **Shortcut: the per-decision cost is asserted with a wide ratio on a shared runner.** Ceiling: a timing
  assertion is a smoke alarm for a scan-shaped regression, not a proof of O(1); a slower machine only makes
  the alarm quieter for a constant-factor change. **Trigger:** the first CI machine where the 10/1000-state
  ratio exceeds 3, at which point the measurement moves to a criterion-style harness with a recorded baseline
  and the ratio becomes a comparison against that baseline rather than against itself.
- **Shortcut: the chain records the arguments' digest, not the call hash.** The line carries the table id, the
  presented state and tool, and the arguments digest; the approval binds tool plus arguments. Ceiling: two
  calls to different tools with identical arguments have the same `call` field and are told apart by the `tool`
  field and the state beside it, so a reader who wants the approval's exact name recomputes it rather than
  reading it. **Trigger:** the first audit consumer that joins log lines to grants, at which point the call
  hash is added as an eleventh field under a new domain tag and the format version in the tag moves.

## Walkthrough

This change renders nothing: it is a Rust library module, a test file and two JSON fixtures. There is no
interface, no route and no page, so there is no flow to drive in a browser and nothing to look at.

driven: `cargo test`, `cargo clippy --all-targets -- -D warnings`, `node scripts/check-planning.mjs`,
`node scripts/check-dependencies.mjs`, `npm test`, and the gate. Every one is a command; none is a browser
flow. The one flow that is driven rather than asserted is the crash window: `prepare` is called, the `Ready`
is dropped, and the log is read back to show an admit with no completion behind it.

recorded: nothing, because the change renders nothing. The artifact of this walk is the command output quoted
under `## Evidence`.

## Closing

- **The EGM pass over this change is `not run`.** The code was written and read back in one context, and a
  read in the same context as the work is not an independent review; the vendored protocol under
  `.agents/skills/egm-review/` is the text, not a second reviewer. Nothing here has been through fresh eyes,
  so it is reported as an absence rather than as a pass with no findings.
- **The gate is green on the tree this record ships with:** score 100.0 against a baseline of 100.0 and a
  floor of 90, `Verdict PASS`, `slop` at 0 findings. Every finding the first run raised was fixed rather than
  baselined: no rule was suppressed, `slopbuster.baseline.json` is untouched, and no test was removed renamed
  or weakened. The shapes that had to change: `src/monitor.rs` was over 600 lines, so the transport vocabulary
  moved to `src/monitor/wire.rs`; a repeated identical `match` over `Outcome` was collapsed; `Result<_, ()>`
  on two seams became one named `Unavailable`, because a unit error is not a type a reviewer can read; and a
  hand-written `Default` became a derive.
- **The diagram is unvalidated:** `validated by: not yet` stands, and the maintainer validates it after
  reading this pass rather than before it.
- **What is not verified, deliberately.** A real socket, a namespace and a seccomp filter are absent, so "the
  worker cannot dial out" is not tested here; only "the worker cannot obtain a key and cannot reach a tool
  except through a decision" is. The token is never written to a file or an environment variable *by this
  crate*, but the process listing is a property of how the deployment passes it, which is not in this tree.
  The panic test relies on an unwinding build. The two timing assertions are smoke alarms. Nothing here has
  been fuzzed, and no mutation runner exists in this repository, so the mutation lane is `not run`.
- **A decision left to the maintainer.** Issue #19 says an approval denies with `TRANSITION_DENIED` when it is
  expired or already used, so this branch does not add a seventh `Deny` variant for it. That means an operator
  reading only the code cannot tell "there is no such transition" from "the grant was spent"; the log line
  distinguishes them by carrying the same code next to an `approval`-labelled state, but the code does not.
  A distinct variant is a deliberate change to a closed enum and belongs in a commit that accepts it.
- **Two smaller choices the maintainer may want to reverse.** A call in a terminal state denies with
  `TRANSITION_DENIED` even if the table declares a row out of it, on the reading that `terminal` means the
  envelope is over; and an `approval`-labelled state is what asks for an approval, which follows the table's
  own taint column rather than a new field. Both are tests in `tests/monitor.rs` and both are one line to
  change.
- **Knowledge that would have to move for a real deployment.** The credentials, the transport, the entropy and
  the durable sink are all seams here and all absent; each carries its own ceiling and trigger above.

### As built

The plan above, with the three things the implementation settled. The transport vocabulary became its own
module once `src/monitor.rs` passed 600 lines, so a frame and a reply are read in one file and decided in
another. A seam that fails returns one named `Unavailable` rather than `()`, because a unit error is not a
type a caller can branch on and the seams must not grow a message. And the approval is held against the
session *and* the call hash, which is stricter than #19 asks: a grant that cannot cross a session cannot be
spent by the wrong daemon either.

```mermaid
flowchart LR
  subgraph crate [src/monitor.rs, the public surface]
    MON[Monitor: table, labels, keys, inner, audit]
    CFG[Config: guards, sink, entropy, clock, upstream]
    LIM[Limits: state_ttl_ms, approval_ttl_ms]
  end
  subgraph parts [the modules it is made of]
    DENY[monitor/deny.rs: Deny x6, Refusal x4]
    CALL[monitor/call.rs: ToolCall, canonical args, two digests]
    TAB[monitor/table.rs: two-level hash index, guard order]
    WIRE[monitor/wire.rs: Frame, Prepared, Ready, Reply]
    AUD[monitor/audit.rs: Outcome, Sink, MemorySink, verify]
    APR[monitor/approval.rs: Approvals, ApprovalId]
    SES[monitor/session.rs: SessionId, SessionToken, Credential, KeyRing, Entropy, Clock]
  end
  CFG --> MON
  LIM --> MON
  MON --> DENY
  MON --> CALL
  MON --> TAB
  MON --> WIRE
  MON --> AUD
  MON --> APR
  MON --> SES
  AUD --> VERIFY["verify(text) -> Verified | ChainBreak{index, reason}"]
  TESTS["tests/monitor.rs: 23 tests"] -.-> MON
  FIX["tests/fixtures: monitor.json, budget.json"] -.-> TESTS
  PIN["tests/fixtures/catalog.lock"] -.-> MON
```

### Sweep answers (rule 7)

`sweep` reports 75 ontology candidates over 25 code files and six lanes. Every row is answered here, grouped
by the concept that owns it; no row is left silent.

**unit-name rows (22).** *Lengths and encodings* — `bytes`, `as_bytes`, `to_le_bytes`, `limit`: owned by
`src/canonical.rs`, whose invariant is one fallible length-prefixed encoder, and `src/monitor/call.rs` and
`src/monitor/audit.rs` call it rather than spelling their own. *The table's state* — `state`, `state.id`,
`from_state`, `to_state`, `StateRow`, `StateTimeout`, `state_ttl_ms`: the id and the row set are owned by
`src/spec.rs` (`State`, `Transition::from_state`, `Transition::to_state`), `StateRow` is that state's index in
`src/monitor/table.rs`, and `StateTimeout` / `state_ttl_ms` are owned by `Deny` and `Limits` in
`src/monitor.rs`; the invariant is that no state name reaches the monitor except through a validated table.
*Versions, bounds and their refusals* — `version`, `PACK_VERSION`, `LOCK_VERSION`, `UnsupportedVersion`,
`DuplicateState`, `UnknownState`, `canonical_bytes`, `of_bytes`, `MAX_TABLE_BYTES`, `status`: owned by
`src/spec.rs` and `src/lock.rs`, and this change defines none of them. `MAX_ARGUMENT_BYTES`, `TOKEN_BYTES`:
owned by `src/monitor/call.rs` and `src/monitor/session.rs`, and `MAX_FRAME_BYTES` in `src/monitor/wire.rs`
derives from the first rather than repeating the number.

**shared-literal rows (53).** *Closed codes* — `CATALOG_MISMATCH`, `TRANSITION_DENIED`, `STATE_TIMEOUT`,
`ARGUMENT_INVALID`, `BUDGET_EXHAUSTED`, `INTERNAL_DENY`, `SESSION_NO_TOKEN`, `SESSION_WRONG_TOKEN`,
`SESSION_ENDED`, `SESSION_MALFORMED`, `COMPLETED`, `ADMIT`, `COMPLETE`, `code`, `reply`: the owner is a `code()`
method — `Deny`, `Refusal` and `Reply` in the monitor, `SpecError` in `src/spec.rs`, `DocumentError` in
`src/lock.rs`. The second file is always the test that pins the literal, and each code appears in exactly one
in-crate method and one test table, so a rename fails a test rather than drifting. `TABLE_*` and
`CATALOG_PIN_MISSING` are the pre-existing spec and pin codes, untouched by this change. *The JSON schema* —
`states`, `transitions`, `entry`, `from`, `to`, `tool`, `terminal`, `taint`, `visit_budget`, `transition.from`,
`transition.to`, `transition.tool`, `state.id`, `snake_case`, `version`: owned by `src/spec.rs`; the monitor
reads the validated artifact and never parses this JSON. *The pin and its fixtures* — `fs.read`, `fs.write`,
`fs.exec`, `notes.lookup`, `notes`, `filesystem`, `sha256:`, `pin-emit`: owned by
`tests/fixtures/catalog.lock` and `catalog::ArtifactDigest`; these are tool names, not concepts.
*Fixture state names* — `start`, `read`, `nowhere`, `approval`: owned by `tests/fixtures/monitor.json`, except
`approval`, which also names the `Taint::Approval` column in `src/spec.rs`. *Standard library* —
`CARGO_MANIFEST_DIR` is cargo's.

**lane rows (6).** *mutation, 14 files*: the invariant is that the suite fails when a line changes, and the
evidence is the three tamper cases in `tests/monitor.rs` plus `npm run model:red`, which must still fail; no
mutation runner is installed and adding one is a dependency decision, so the lane itself is `not run`.
*fuzz, 5 files*: the parser boundary is `wire::decode_frame` and `call::ToolCall::decode`; the size caps and
the non-object refusal bound it and five hostile frames exercise it, but a fuzz run needs a dev-dependency
outside the allowlist, so it is `not run` and the allowlist is the maintainer's call. *model*: the chart shape
is modelled in `spec/model/SpecFence.tla` and gated by `npm run model:check`; the monitor is not in the model,
and a hash chain is the wrong thing to spend a TLA+ run on. *dst*: the clock is the `Clock` seam and the TTL
test moves it by hand, which is the only scheduler this tree can misbehave; a deterministic simulation needs a
dependency, so `not run`. *chaos*: the crash window this change owns is modelled as a dropped `Ready`, which is
a crash between the decision and the effect; a process-kill harness is `not run`. *inventory*: the deep-lane
inventory is `.planning/`, and this record adds the monitor's rows to it.
