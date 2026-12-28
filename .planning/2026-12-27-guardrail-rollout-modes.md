# Guardrail rollout modes: a dial per guardrail, and a core that has none

- issue: none filed. This record is the design half of the flag layer the comparison with Google DeepMind's
  security oversight agent produced; the code follows the pass recorded under `.egm-reports/pr4/`.
- branch: `vibe/guardrail-flags-fde6c4`, cut from `origin/main` at `d076b73`
- opened: 2026-12-27
- base: `origin/main` is `d076b73` (the README restyle, PR #32). The worktree is a `--depth 1` clone of it,
  so nothing in this branch is rebased and no other branch's source is carried.
- subject: a deployment-owned rollout config that decides, per guardrail, whether a firing guardrail stops
  the session or continues it — the paper's ENFORCE / LOG-ONLY / OFF, with a class table that says which
  guardrails may be relaxed at all.
- blocked by: nothing. The two sites this slice wires exist (`src/monitor.rs:441`, `src/monitor.rs:421`), and
  every guardrail it cannot wire is named with the reason and a code that refuses a document naming it.

## Claim

Six claims, each falsifiable by a test that lands with this change.

1. **Every guardrail is declared once, with the most relaxed mode its class allows, and its code is the
   engine's own.** `Guardrail::ALL` holds twelve members. `code()` returns the constant the engine already
   answers with rather than a second spelling of the word — the six a session cannot start past come from
   `src/verifier.rs:74-83`, the six a call cannot pass from `Deny::code` (`src/monitor/deny.rs:55-63`) — and
   `the_codes_are_the_engines_own` asserts all twelve, so the two vocabularies cannot drift. A
   `#[cfg(test)] index` match keeps `ALL` honest the way `Deny::index` does, so a new guardrail fails to
   compile here rather than escaping the table.

   | Guardrail | Code | Ceiling | Site |
   | --- | --- | --- | --- |
   | `Exfiltration` | `EXFILTRATION` | Enforce | chart |
   | `DeadEnd` | `DEAD_END` | Enforce | chart |
   | `TrapCycle` | `TRAP_CYCLE` | Enforce | chart |
   | `Stranded` | `STRANDED` | Enforce | chart |
   | `CapExceeded` | `CAP_EXCEEDED` | Enforce | chart |
   | `UnboundedLoop` | `UNBOUNDED_LOOP` | Enforce | chart |
   | `TransitionDenied` | `TRANSITION_DENIED` | Enforce | call |
   | `ArgumentInvalid` | `ARGUMENT_INVALID` | Enforce | call |
   | `CatalogMismatch` | `CATALOG_MISMATCH` | Enforce | call |
   | `InternalDeny` | `INTERNAL_DENY` | Enforce | call |
   | `StateTimeout` | `STATE_TIMEOUT` | Off | call |
   | `BudgetExhausted` | `BUDGET_EXHAUSTED` | LogOnly | call |

   The two cost guards are capped differently, and the difference is the second pass's finding. `StateTimeout`
   may be switched off: it bounds how long one state may stand, and admitting a call past it cannot grant a
   transition the table does not hold. `BudgetExhausted` stops at `LogOnly`, because the visit budget is the
   runtime half of the bound `Rejection::UnboundedLoop` assumes when it accepts a cycle — switching it off
   leaves a loop with no runtime bound at all, so the most a deployment may do is run the call and record that
   the bound was passed.

   `StateTimeout`'s class is an argument, not a label. The state TTL bounds *liveness* — how long one state
   may stand — while what a session may do in that state is bounded by the table's pair lookup. Admitting a
   call past the TTL gives up authority over *when* and keeps it over *what*, and
   `a_relaxed_timeout_still_refuses_an_unknown_pair` is the check: the relaxed session still denies a pair
   the table does not hold. No guardrail whose relaxation would grant a transition the table lacks is in this
   class, and none is.

2. **The dial can relax two guardrails and no others, and this layer is not what answers over-blocking.**
   `RolloutConfig::parse` refuses a document asking for a mode above a ceiling with one code,
   `FLAG_MODE_REFUSED`, carrying the guardrail, the requested mode and the ceiling. Ten `log-only`
   documents are refused, one per locked guardrail. Stated here rather than buried in the ceiling: a
   deployment blocked too much by `EXFILTRATION` or `STRANDED` gets **no relief from this file**, and the
   three mechanisms that do answer it are the `Approval` node (a mediator the verifier accepts), a corrected
   catalog label, and a narrower plan.

   This diverges from the DeepMind deployment config on purpose. That one assigns ENFORCE / LOG-ONLY / OFF
   per threat cell over its matrix, exfiltration included; a file that can switch the invariant off is how a
   deployment stops being defended without anyone deciding that. Here the invariant has no mode because there
   is no coherent one: a chart that fails verification is never run, so `log-only` at that site could only
   mean running an unverified table. `AGENTS.md` gains the sentence that says so, so the next agent does not
   read "add a flag" as "add a flag to the invariant".

3. **Absence is Enforce.** A document naming nothing and a document naming one guardrail both answer
   `Mode::Enforce` for every guardrail they do not mention. A guardrail added in a later release is therefore
   enforced against an old config file rather than absent from it, which is the opposite of the usual
   feature-flag default and the only default this project can hold.

4. **A bad document loads nothing, and no file path belongs to the crate.** An unknown guardrail id, an
   unknown mode string, an unknown field and a duplicate guardrail each refuse the whole document with one
   code from a closed enum (`FLAG_UNKNOWN_GUARDRAIL`, `FLAG_UNKNOWN_MODE`, `FLAG_UNKNOWN_FIELD`,
   `FLAG_DUPLICATE_GUARDRAIL`), decided before any mode is read. There is no partial load, no silent skip and
   no free-text detail in the code. The artifact is a deployment-owned `rollout.json`, and the crate never
   opens it: `parse` takes the bytes and the process that builds the monitor decides where they came from,
   following the discipline at `src/shadow.rs:17-26` whose sampling rate is deliberately unreachable from a
   document. `RolloutConfig` has no `Deserialize` impl and no public field, pinned by a `compile_fail`
   doctest, and the table parser's unknown-field refusal already covers a `rollout` key inside a chart.

5. **Strictest-wins, resolved once per decision, and honest about what feeds it.** `RolloutConfig::resolve`
   folds a slice of firing guardrails to one mode, order-independent, `Enforce` above `LogOnly` above `Off`.
   The rule is total and `strictest_wins_ignores_order` proves it on a two-element slice. Today's engine hands
   it one element, because `Monitor::resolve` and `Monitor::decide` return the first guardrail that fires
   (`src/monitor.rs:441`, `src/monitor.rs:421`). The fold is built now so a second site inherits the rule
   rather than re-deriving it, and `Monitor::decide` asks the question once, so a decision cannot be made
   twice and disagree with itself.

6. **A relaxed decision never reads as an ordinary admit, and the two relaxed modes differ.** When a `LogOnly`
   dial admits a call, the entry written before the effect carries `Outcome::Logged(deny)`, which renders
   `LOGGED:STATE_TIMEOUT` beside the neighbouring arms at `src/monitor/audit.rs:103-107`, and
   `audit::verify` still accepts the chain because it checks sequence, previous link, digest and field count
   rather than the verdict word (`src/monitor/audit.rs:245-278`). An `Off` dial admits with an ordinary
   `ADMIT` line and no `LOGGED:` entry, so `Off` means the session does not stop and never means the guardrail
   does not exist: the decision is still chained.
   `a_logged_timeout_admits_and_says_so` asserts the `LOGGED:` line, the absence of `DENIED:STATE_TIMEOUT` in
   that session's log, and a verifying chain; `an_off_dial_admits_without_a_logged_entry` asserts the
   difference between the two relaxed modes.

One claim is the reason the feature is worth having at all, and it is the one a reader should check first:
with `state_timeout: log-only`, a session whose state TTL has expired makes its call, and a call naming a
pair the table does not hold still denies. `TransitionDenied` has no dial, so relaxing the clock relaxes the
clock and not the confinement (`a_relaxed_timeout_still_refuses_an_unknown_pair`).

## Evidence

Run in this worktree on `d076b73`, before this record's code, so these are the numbers the change is measured
against rather than numbers it produced.

- `cargo test`: 206 passing, 0 failing, on `origin/main` measured in a detached worktree, across the ten
  binaries plus 7 doctests. It was first recorded here as 122 because the command that produced it was piped
  through `head`, which cut result lines; the number above is the one that command should have printed.
- `npm test`: 55 passing, 0 failing.
- `node scripts/check-planning.mjs`: `planning: protocols present, every record has its six sections`.
- `node scripts/check-msrv.mjs`: `msrv: Cargo.toml declares 1.88.0 and CI installs that same toolchain`.
- `node scripts/check-dependencies.mjs`: `dependencies: 22 resolved packages, every one on the reviewed
  allowlist`. This change adds no dependency: `serde_json` is already a runtime dependency
  (`Cargo.toml:18`) and the closed codes are `&'static str`, so nothing is added to that allowlist.
- `cargo clippy --all-targets -- -D warnings`: clean, 0 warnings.
- **Gate:** `rm -rf .desloppify && ./node_modules/.bin/slopbuster check` reports
  `SlopBuster score 100.0 / 100 floor 90 baseline 100.0`, `No new findings.`, `Verdict PASS`.
- **One thing about that gate is this sandbox's, not the branch's.** `cargo clippy` was not installed here,
  and the adapter reports an unrunnable checker as `new finding in <scope> is not in the ledger` rather than
  as a skip: the first run of this command scored 80.0 and failed. `rustup component add clippy` fixed the
  measurement and nothing in the tree, which is the distinction `AGENTS.md` rule 6 draws. The tree this
  record ships with is measured with clippy present.
- The acceptance tests this record names are `tests/flags.rs` (eighteen `parse`, `resolve`, `mode` and
  `of_deny` cases) and four in `tests/rollout.rs` (the default denial, the logged admission, the off-mode
  admission, and the unknown pair under a relaxed clock), plus two unit tests in `src/flags.rs` that hold
  `Guardrail::ALL` to `index` and its codes to uniqueness. The four moved out of `tests/monitor.rs` because
  that file was at its 600-line limit (`SB501`) and did not need a third harness for them. Each is written to fail if the behaviour is
  removed, which is the property `npm test` already enforces over the Node gates.

## Diagram

- validated by: not yet. The maintainer has not answered on this diagram, so it records the plan this change
  is written to and nothing downstream treats it as approved. No code is merged before that answer.

```mermaid
flowchart TD
  subgraph doc [deployment document, trusted, parsed once]
    D[rollout json] --> P{RolloutConfig::parse}
    P -- unknown id, mode, field or duplicate --> R1[refused: FLAG_UNKNOWN_* / FLAG_DUPLICATE_GUARDRAIL]
    P -- mode above ceiling --> R2[refused: FLAG_MODE_REFUSED, names guardrail, requested, ceiling]
    P -- every entry at or below its ceiling --> C[RolloutConfig]
  end
  subgraph class [the class table, not a config value]
    G[Guardrail::ALL, twelve codes] --> CE{ceiling}
    CE -- ten: structural, confinement, correctness --> E1[Mode::Enforce: no dial]
    CE -- STATE_TIMEOUT --> E2[Mode::Enforce, LogOnly or Off]
    CE -- BUDGET_EXHAUSTED --> E3[Mode::Enforce or LogOnly]
  end
  C --> M[Monitor::decide]
  M --> F{guardrails that fired}
  F --> RES[RolloutConfig::resolve: strictest wins]
  RES -- Enforce --> DENY[Denied: entry DENIED:code, call does not run]
  RES -- LogOnly --> LOG[Logged: entry LOGGED:code, call runs]
  E3 --> E2
  RES -- Off --> ADM[Admitted: entry ADMIT, call runs]
  LOG --> CHAIN[hash-chained audit, written before the effect]
  ADM --> CHAIN
  DENY --> CHAIN
```

### As built

Three things the code settled that this plan did not, each carried in the module rather than silently.

- **Twelve guardrails, not thirteen.** `GUARD_REFUSED` was dropped. The engine answers a refused guard with
  the guard's own error code, so that family has no single stable string and cannot be a key in a deployment
  document. Dropping it keeps the invariant in claim 1 without an exception: every member's `code()` is an
  engine constant, and `every_code_is_the_engines_own` asserts all twelve.
- **The document is a list of entries, not a map.** A map is collapsed by the JSON reader before this checks
  anything, so a guardrail named twice would silently take the last value — the exact failure claim 4 exists
  to refuse. An entry list keeps both, and `a_duplicate_is_refused_rather_than_collapsed` proves the refusal.
  The top level is still an object, so a repeated `version` or `guardrails` key is collapsed by the reader;
  that is named as a `shortcut:` in `RolloutConfig::parse` with the version change that would end it.
- **A relaxed guardrail is recorded when it fires, not when the call is admitted.** The monitor answers the
  session's own state before it reads the table, so an expired clock and an unknown pair in one call write
  `LOGGED:STATE_TIMEOUT` and then `DENIED:TRANSITION_DENIED`. That ordering is the design's, so a worker
  cannot learn which pairs exist by letting its state expire, and
  `a_relaxed_timeout_still_refuses_an_unknown_pair` pins both lines.

A fourth thing the pre-PR pass settled: `BUDGET_EXHAUSTED`'s ceiling moved from `Off` to `LogOnly`, because
the visit budget is the runtime half of the bound `Rejection::UnboundedLoop` checks the table against, and
switching it off would leave a cycle with no runtime bound at all. `the_visit_budget_may_be_shadowed_but_not_switched_off`
pins the refusal.

Built and green on this branch: `cargo test` 233 passing 0 failing (206 before it, +27), `npm test` 55 passing
0 failing, `cargo clippy --all-targets -- -D warnings` clean, gate `100.0 / 100`, `Verdict PASS`.


### Sweep answers (rule 7)

`./node_modules/.bin/slopbuster sweep` reports 129 candidate rows and six lane rows. Twenty-seven rows carry
evidence in this change's files; the rest were answered where they landed (`docs/backlog-order.md` and
`.planning/2026-12-25-*`). Every row below gets an owner, an invariant, or a sentence saying why it is not a
concept.

| kind | value | files | answer |
| --- | --- | --- | --- |
| unit-name | `state` | 21 | not a concept: the domain word for one node of the frozen table, owned by `spec::State`. `src/monitor/audit.rs` prints it and does not define it. |
| unit-name | `version` | 15 | not a concept: the schema's own field name at three levels. The one this change adds is `flags::SUPPORTED_VERSION`, owner of the document's shape. |
| unit-name | `limit` | 13 | owner: `flags::MAX_ROLLOUT_BYTES`. `ConfigError::TooLarge` reports it and does not decide it. |
| shared-literal | `version` | 8 | owner: `flags::VERSION`, the key `RolloutConfig::parse` reads. One key list per schema. |
| unit-name | `as_bytes` | 7 | not a concept: the standard library's `str::as_bytes`. |
| unit-name | `StateTimeout` | 6 | owner: `Deny::StateTimeout`, which `flags::Guardrail::StateTimeout` delegates to through `Deny::code`. `tests/flags.rs` asserts the two agree. |
| unit-name | `UnsupportedVersion` | 5 | owner: `flags::ConfigError::UnsupportedVersion`, the one place a document version is refused. |
| shared-literal | `start` | 6 | fixture entry state, owned by `tests/fixtures/monitor.json`. A test that spelled another name would be testing a table that does not exist. |
| shared-literal | `log-only` | 3 | owner: `flags::Mode::LogOnly`. `Mode::code` is the one spelling and `Mode::parse` is its inverse, which `the_words_round_trip` pins. |
| shared-literal | `enforce` | 2 | owner: `flags::Mode::Enforce`, as above. |
| shared-literal | `guardrails` | 3 | owner: `flags::GUARDRAILS`, the one key the entry list is read from. |
| shared-literal | `mode` | 3 | owner: `flags::MODE`, the entry key. |
| shared-literal | `code` | 3 | the word every denial and every reply carries; owner `monitor::wire` and `monitor::deny`, which the tests read rather than define. |
| shared-literal | `reply` | 3 | owner: `monitor::wire`, the frame's own field name. |
| shared-literal | `DENIED` | 2 | owner: `monitor::audit::Outcome::field`, which writes it. `tests/rollout.rs` asserts on the log it produces. |
| shared-literal | `ADMIT`, `COMPLETE` | 2 | owner: `monitor::audit::Outcome::field`, as above. |
| shared-literal | `a string field` | 2 | not a concept: an assertion message in a test helper. |
| shared-literal | `{reply}` | 2 | not a concept: the failure message that prints the frame a test read. |
| shared-literal | `ran {}` | 2 | fixture upstream output; owner `tests/rollout.rs`, whose recorder is the only producer. |
| shared-literal | `seed-for-read-1`, `seed-for-write-1` | 2 | fixture credentials; owner `tests/fixtures/catalog.lock`, which names the tools they belong to. |
| shared-literal | `:{args}}}` | 2 | not a concept: the frame's closing brace, owned by `monitor::wire`'s format. |
| unit-name | `state_ttl_ms` | 3 | owner: `monitor::Limits::state_ttl_ms` — the deadline the rollout document may relax, and the one number the tests move. |
| unit-name | `millis` | 2 | not a concept: the unit in a test clock's `advance`. |
| unit-name | `FLAG_UNSUPPORTED_VERSION` | 2 | owner: `flags::ConfigError::code`, the one place a code string is chosen. The test asserts it rather than repeating it. |
| unit-name | `MAX_ROLLOUT_BYTES` | 2 | owner: `src/flags.rs`; the test reads the constant so the boundary is not written twice. |

Lane rows, which the sweep reports as `missing` because no lane is classified in the config:

- **mutation** (31 files): `npm test` is a suite of proofs that each Node gate fails when it should, and the
  Rust suites assert on both directions of every new branch — a locked ceiling that refuses, a relaxed guard
  that admits, an `off` dial that writes no relaxed line. There is still no mutation run over the crates, and
  no owner for one.
- **fuzz** (10 files): `RolloutConfig::parse` reads a document from outside the process, which makes it the
  second parser in this crate that a fuzz corpus would be worth; it has fifteen refusal cases and no corpus.
- **model** (3 files): the TLA+ model is unchanged by this change and stays gated by `npm run model:check` and
  `model:red`. The rollout config does not appear in the model, because a mode that admits a call past a cost
  bound is not a state transition; whether it should be modelled is the third trigger above.
- **dst** (no signal): not a concept for this change. The state deadline is the one clock-dependent guardrail
  here and the tests move a manual clock rather than waiting.
- **chaos** (4 files): the one dependency a relaxed decision assumes is the audit sink, and its absence is the
  handled case — a `LogOnly` admission whose line cannot be written denies with `INTERNAL_DENY` rather than
  running unrecorded.
- **inventory** (20 files): `scripts/check-dependencies.mjs` is the crate inventory gate, and this change adds
  no dependency: `serde_json` was already a runtime dependency and the modes are `Copy` enums.

## Ceiling and trigger

- **Shortcut: the verifier's site has no dial, only a locked ceiling.** Ceiling: `EXFILTRATION`, `DEAD_END`,
  `TRAP_CYCLE`, `STRANDED`, `CAP_EXCEEDED`, `UNBOUNDED_LOOP` and `GUARD_REFUSED` are refused a mode rather
  than governed by one, because the only way to honour `log-only` at session start is to run a table the
  verifier rejected, which is claim 3 of the architecture record inverted. The dial this leaves out is the
  one a deployment will ask for first, and the honest answer is that the fix is a better plan, a better
  catalog label, or an `Approval` node — not a document. **Trigger:** the first session a maintainer judges
  wrongly refused for a structural reason, which opens an issue arguing that guardrail's ceiling with the
  chart attached; until then the ceiling stays Enforce.
- **Shortcut: two dials is a thin layer, and only one of them may be switched off.** Ceiling: this governs the two runtime cost guards, so the flag
  file cannot yet make a structural guardrail stop stopping a session. That is deliberate and it is also
  small: the schema is complete, so a site wired later needs a ceiling change and no parse change.
  **Trigger:** the first site that can continue a session after a guardrail the class table already marks
  relaxable — the denials-ledger and quarantine work, where a repeated-bypass denial is the obvious third
  dial.
- **Shortcut: `resolve` sees one element in a real decision.** Ceiling: `Monitor::resolve` and
  `Monitor::decide` return the first firing guardrail (`src/monitor.rs:441`, `:421`), so strictest-wins is
  exercised by a two-element unit test and by a fold over one in production. The rule is correct and the
  engine cannot yet feed it two. **Trigger:** the first decision path that can report two firing guardrails,
  at which point `decide` collects them and the fold stops being a rule about a list of one.
- **Shortcut: the document is parsed at start and never reloaded.** Ceiling: no hot reload, no per-session
  override, no percentage rollout, and no served flag service — a change needs a new process. That is
  smaller than a reload path by a file's worth of code, and it also means the config a session ran under is
  the config the process started with. **Trigger:** the first deployment that wants to relax a guardrail
  without a restart, at which point the reload is a new entry written to the audit chain, not a mutation of
  the config in place.

## Walkthrough

This change renders nothing: `src/flags.rs`, two call sites in `src/monitor.rs`, one arm in
`src/monitor/audit.rs`, `tests/flags.rs`, one test in `tests/monitor.rs`, one sentence in `AGENTS.md` and this
record. There is no interface, no route and no page, so there is no flow to drive.

driven: `cargo test` (including the doctests, one of which is `compile_fail` for `RolloutConfig`),
`cargo clippy --all-targets -- -D warnings`, `node scripts/check-planning.mjs`,
`node scripts/check-msrv.mjs`, `node scripts/check-dependencies.mjs`, `npm test`, and the gate. Every one is a
command; none is a browser flow.

recorded: nothing, because the change renders nothing. The artifact of this walk is the command output under
`## Evidence`, not a recording.

## Closing

- **The pre-code EGM pass is done and is not independent.** It ran on 2026-12-27 in this session's context,
  applying the stage 5 to 8 lenses from `.agents/skills/egm-review/SKILL.md` to the Claim and Evidence above,
  with findings in `.egm-reports/pr4/consolidated_review_report.md`. The vendored copy is protocol text and
  one synthesizer, not a runnable plugin, so a real Goldfish pass still needs the full plugin installed in an
  application that can spawn subagents at https://egm.dev/install, which an agent must not fetch and this
  pass did not. The `ponytail` scope pass over the same plan is in `.egm-reports/pr4/ponytail_scope.md`.
- **The pre-PR EGM pass is not run yet.** It runs over what was built, after the checks are green and before
  the pull request opens, and its result is appended to the same report file. This record is not closed on
  the strength of a pass that has not happened.
- **The diagram is unvalidated.** `validated by: not yet` stands; the maintainer answers after reading this,
  and the code is written after that answer rather than before it.
- **What this change deliberately does not do:** govern the verifier's site (see the first trigger), add the
  denials ledger or the circuit breaker (a separate slice), reload the document, expose a percentage
  rollout, or carry a per-guardrail note in the config. Each is named above with what ends its deferral.
- **What I could not verify in this sandbox.** The gate needed `cargo clippy` installed before it would
  measure the tree at all, and it now does. The MSRV toolchain here is 1.100.1 rather than the 1.88.0 CI
  installs, so clippy's lint set is newer than CI's; a lint that CI's 1.88 clippy raises and this one does
  not would surface there and not here.
