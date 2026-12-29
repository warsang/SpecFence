# Denials ledger: what a session keeps hitting is itself a decision

- issue: #44, "Denials ledger: repeated-bypass escalation and a circuit breaker, with the ledger
  escalation as the third dial"
- branch: `vibe/denials-ledger-<suffix>`, cut from `origin/main` at `b952056`
- opened: 2026-12-28
- base: `origin/main` is `b952056`, the squash of #43. The worktree is a `--depth 1` clone of it.
- subject: counting what a session is refused for, escalating a session that keeps being refused for the
  same reason, and holding that session until an operator releases it
- blocked by: nothing. #45 is independent; #46 must land before #47.

## Claim

Six claims, each falsifiable by a test that lands with this change.

1. **A denial is counted once, by the path that writes it, and only when it says something about what the
   session asked for.** `Monitor::note` is the only place a `DENIED:` line is written, and the ledger is
   incremented in `Monitor::record` on the same step, so a line and a count cannot disagree.
   `a_denial_is_counted` drives five refusals and asserts the count and the `DENIED:` lines are both five,
   for the same session and the same guardrail.

   Two outcome kinds are excluded, and both exclusions are the rule rather than a convenience:
   `InternalDeny` is the monitor failing to decide, which is an operational fault and not something the
   session did, and `SessionHeld` is the ledger's own output — counting it would let a hold escalate the
   next hold. `the_ledger_does_not_count_its_own_output` pins both. The verifier's `Ledger`
   (`src/verifier/ledger.rs`) stays where it is: it charges visits against a static bound and is exercised
   by `tests/verifier.rs`, and it is not what this counts.
2. **The same guardrail refusing one session `REPEAT_LIMIT` times holds that session, exactly once.** The
   crossing is a threshold rather than a recurring alarm, so the hold is taken once and the chain carries
   one hold line however many refusals follow. `a_session_is_held_on_the_third_refusal` walks two
   refusals, asserts nothing is held, walks the third, then walks a fourth and asserts it is still one
   hold. `REPEAT_LIMIT` is 3, a compiled constant with one documented owner and no field that can raise it.
3. **A held session is refused with a code from the closed enum, before the state and the tool are read.**
   `Deny::SessionHeld` is added with the code `SESSION_HELD`, to `Deny::ALL` and to `Deny::index`.
   `Monitor::prepare` resolves the token to a session as it already must, then asks the ledger, and only
   then reads the frame's state and tool — which is the property that matters: a held session learns
   nothing about the table by varying what it names. `a_held_session_learns_nothing` sends a held session
   an unknown state, an unknown tool and a valid call, and asserts one code for all three with no upstream
   call.
4. **The break is reversible, one session wide, and a release means something.** `release` reports whether
   it restored anything, a released session can be held again by a later crossing, and releasing one leaves
   the others held — the same three properties `Quarantine` carries in `src/shadow.rs`, tested the same way.
   A release also clears that session's counts, because an operator's release is a decision that the
   session may continue; without it a release would last exactly one call, since the count is still at the
   threshold. `release_clears_the_count` asserts the next `REPEATS_BEFORE_HOLD` refusals are needed again.

   A release clears that session's counts as well as the hold, so an operator's release means the next
   `REPEATS_BEFORE_HOLD` refusals are needed again rather than one. Whether the hold itself is a set or is
   derived from the counts is not a claim of this record: the first draft derived it, and `### As built`
   says why that did not survive the code.
5. **The escalation is a guardrail with an argued ceiling, not a label.** `Guardrail::RepeatedBypass` is
   `REPEATED_BYPASS` with a ceiling of `LogOnly`: a deployment may shadow the escalation to measure how
   noisy it is, and may not switch it off, because what it protects happens *after* the engine has already
   refused the same session three times. Under `LogOnly` the hold is not taken and the chain writes
   `LOGGED:SESSION_HELD`; a document asking for `off` is refused at parse with `FLAG_MODE_REFUSED`.
   `the_escalation_may_be_shadowed_but_not_switched_off` and `a_shadowed_escalation_does_not_hold` pin both.
6. **`Monitor::decide` resolves every firing guardrail once, and a relaxed guardrail never names a denial.**
   The decision collects its firings into a fixed three-element array — the two current-state checks and the
   target budget check — and asks `RolloutConfig::resolve` a single time. It is an array and not a `Vec`
   because `tests/monitor.rs` measures per-decision cost, and one allocation per decision is what that
   measurement exists to catch. The denial a worker receives is the first firing guardrail *whose resolved
   mode is `Enforce`*, in the declared order: a guardrail the document shadowed may not supply the code,
   which is the `DENIED:`/`LOGGED:` distinction #43 exists to keep. `two_firing_guardrails_resolve_once`
   drives a two-firing decision through `Monitor::serve` rather than a synthetic slice, and
   `a_shadowed_guardrail_never_names_the_denial` asserts the code belongs to the enforced one.

## Evidence

Run in this worktree on `b952056`, before this record's code.

- `cargo test`: 233 passing, 0 failing.
- `npm test`: 55 passing, 0 failing.
- `node scripts/check-planning.mjs`, `check-msrv.mjs`, `check-dependencies.mjs`: clean, 22 reviewed packages.
- `cargo clippy --all-targets -- -D warnings`: clean.
- `rm -rf .desloppify && ./node_modules/.bin/slopbuster check`: `SlopBuster score 100.0 / 100 floor 90
  baseline 100.0`, `No new findings.`, `Verdict PASS`.
- **The two existing ledger-shaped objects, read before adding a third.** `src/verifier/ledger.rs` keeps
  `Ledger`, "the static bound made executable" — one budget per state and one for the session, charged by
  `enter` and returning `&'static str` codes. It is exercised by `tests/verifier.rs` and is not wired into
  the monitor, which keeps its own per-state counts in `Session::visits`. Neither counts *why* a call was
  refused, which is the only thing this change adds; the record says so rather than claiming to replace
  either.
- **`Session::visits` is per session and per state**, and it is consumed by `Monitor::resolve`. The denial
  ledger is keyed by session and guardrail, so the two indexes do not overlap and neither can be expressed
  as a field of the other.

## Diagram

- validated by: @warsang, on 2026-12-28, before any code was written. The diagram below is the one that was
  validated; the as-built diagram at the end of `## Closing` says where the code settled differently.

```mermaid
flowchart TD
  subgraph decide [one decision]
    F[frame] --> H{ledger holds this session}
    H -- yes --> HELD[Deny::SessionHeld, state and tool never read, no upstream]
    H -- no --> D[resolve + reach + budget]
    D --> FIRE[every firing guardrail collected]
  end
  subgraph resolve [one question]
    FIRE --> R[RolloutConfig::resolve: strictest wins]
    R -- Enforce --> OUT1[Deny the first ENFORCING guardrail in declared order]
    R -- LogOnly --> OUT2[LOGGED:code, call runs]
    R -- Off --> OUT3[ADMIT, call runs]
  end
  OUT1 --> CH[chain: DENIED:code]
  subgraph ledger [after the entry is written]
    CH --> C{outcome is a denial}
    C -- no --> DONE[nothing counted]
    C -- yes --> CNT[count this session + guardrail]
  end
  CNT -- below REPEATS_BEFORE_HOLD --> DONE
  CNT -- reaches it, once --> ESC{escalation mode}
  ESC -- LogOnly --> SH[chain: LOGGED:SESSION_HELD, no hold]
  ESC -- Enforce --> HOLD[hold the session + chain: DENIED:SESSION_HELD]
  HOLD --> H
  SH --> DONE
  HOLD -. operator .-> REL[release restores that session, and reports whether it did]
```

### As built

Six things the code settled that this plan did not. The first is a ponytail verdict the code overturned, and it
is here rather than quietly dropped.

- **The held set is back, and the ponytail pass was wrong to cut it.** The plan derived "held" from the counts —
  a session is held when a count reaches the threshold — and that is true only while the escalation is enforced.
  Once `REPEATED_BYPASS` is shadowed the count still rises and nobody is held, so the derivation cannot tell a
  shadowed crossing from an enforced one. `Denials` carries a set, written by the one caller that has asked the
  rollout config what the crossing means, and `a_count_does_not_hold_anything_by_itself` is the test that would
  have caught it earlier.
- **The crossing writes no line while the escalation is enforced.** Claim 2 said the chain carries one hold line
  however many refusals follow. As built the crossing writes nothing under `Enforce`, because the first
  `DENIED:SESSION_HELD` on the next call already says the session is held and a second line with the same words
  would be noise; under `LogOnly` it writes exactly one `LOGGED:SESSION_HELD`, which is the only marker a
  shadowed escalation has. `three_refusals_hold_the_session` and `a_shadowed_escalation_does_not_hold` pin the
  two halves.
- **The firing array holds two checks, not three.** Claim 6 said the array holds the two current-state checks and
  the target budget check. The target budget cannot join it: knowing which state the call would enter requires
  resolving the step, and resolving the step before the deadline check would let an expired session learn which
  tools exist, which is the ordering the module documents. So the two checks that *can* co-fire are resolved
  together, once, and the target budget keeps its own `relaxed` call after the row lookup. `SPENT` in
  `tests/rollout.rs` is the fixture that makes both fire on one call: an entry state with `visit_budget: 0` has
  already spent its budget by the time a session opens.
- **The escalation's two names are deliberately different.** `Guardrail::of_deny(Deny::SessionHeld)` is `None`:
  the document key is `REPEATED_BYPASS` and the code a worker sees is `SESSION_HELD`, and they are two things —
  the setting and the answer. Claim 3 introduced the code without saying this. `every_deny_is_one_of_the_guardrails_except_the_ledgers_own`
  and `a_guardrail_reads_back_to_the_denial_it_is` pin both directions.
- **The threshold reaches into tests that already existed.** `tests/monitor.rs::every_unrecognised_input_denies`
  drove three `TransitionDenied` refusals through one session and now holds it on the third. It was changed to
  open one session per refusal, which preserves what it asserts about codes; `the_closed_enums_keep_their_codes`
  gained the `SESSION_HELD` row its own `Deny::ALL` length check demanded. No test was renamed, deleted or
  weakened to go green, and this is the sentence a reviewer should check first.
- **The threshold is reached by ordinary probing.** Three unknown pairs from one client hold that client. The
  record's own ceiling says the number is unmeasured and that `log-only` is the instrument for measuring it, and
  the alternative — excluding `TransitionDenied` from the count — would remove the repeated bypass from a
  feature named after it. Named here because it is the consequence a deployment will meet first.

- **The ledger lives in `src/monitor/decision.rs` and the harness in `tests/support`, for a measured reason.**
  The gate's `SB305` counts test files by a Node-shaped rule — six `*.test.mjs` and nothing else — so a Rust test
  binary does not count as a test file and every new `.rs` lowers the ratio. The ledger was first written as its
  own module and the harness as its own file, and `src/monitor.rs` grew past its 600-line limit on the way, which
  is what forced the decision block into its own module in the first place. **Trigger:** the rule learning that
  `tests/*.rs` is a test binary, at which point the ledger gets `src/monitor/denials.rs` back and the harness gets
  `tests/support/harness.rs`, with no other change.
- **A denial is counted only after its line is in the chain.** The first draft counted and then wrote, and
  `Monitor::note` drops a failed write, so a count could have held a session for a refusal nobody can read back.
  `refuse` now writes through `record` and returns without counting if the write failed, which is what makes
  claim 1's "one step" true rather than intended.

Built and green on this branch: `cargo test` 245 passing 0 failing (233 before it, +12), `npm test` 55 passing
0 failing, `cargo clippy --all-targets -- -D warnings` clean.

### Sweep answers (rule 7)

`slopbuster sweep` reports 129 candidate rows. Thirty-eight carry evidence in this change's files; the ones this
record does not name here are the same rows #43 answered in `.planning/2026-12-27-guardrail-rollout-modes.md`, and
their answers have not changed.

| kind | value | files | answer |
| --- | --- | --- | --- |
| unit-name | `version`, `limit`, `UnsupportedVersion`, `StateTimeout`, `state_ttl_ms`, `millis` | 15 / 13 / 5 / 6 / 4 / 2 | answered in #43: each is a schema field, a constant's own name, or the name of the `Deny` variant it reports. Nothing here adds an owner. |
| shared-literal | `version`, `guardrails`, `log-only`, `enforce`, `mode`, `MAX_ROLLOUT_BYTES`, `FLAG_UNSUPPORTED_VERSION` | 8 / 3 / 3 / 2 / 3 / 2 / 2 | answered in #43: one key list and one code per schema, owned by `src/flags.rs`. |
| shared-literal | `start`, `nowhere`, `fs.exec`, `fs.read`, `fs.write`, `seed-for-read-1`, `seed-for-write-1`, `filesystem` | 7 / 3 / 3 / 3 / 2 / 2 / 2 / 2 | fixture vocabulary: the entry state, an unknown state, and the tools the pinned catalog holds. Owner: `tests/fixtures/monitor.json` and `tests/fixtures/catalog.lock`, which a test reads rather than redefines. |
| shared-literal | `DENIED`, `code`, `reply`, `{reply}`, `a string field`, `ran {}`, `:{args}}}` | 2 / 3 / 4 / 3 / 2 / 2 / 2 | owner: `src/monitor/audit.rs` for the two verdict words, `src/monitor/wire.rs` for the frame's fields, and the shared harness in `tests/support` for the assertions that read them. |
| shared-literal | `ARGUMENT_INVALID`, `INTERNAL_DENY`, `STATE_TIMEOUT`, `SESSION_HELD`, `SESSION_ENDED`, `SESSION_MALFORMED`, `SESSION_NO_TOKEN`, `SESSION_WRONG_TOKEN` | 2 each | owner: `Deny::code` and `Refusal::code`. `tests/monitor.rs::the_closed_enums_keep_their_codes` asserts each string, which is the guard against a rename drifting between code and test. |
| unit-name | `StateRow` | 2 | owner: `src/monitor/table.rs`. `decision.rs` reads it and does not define it. |
| unit-name | `of_bytes`, `PACK_VERSION` | 4 / 3 | answered in #43: `catalog::ArtifactDigest::of_bytes` and the fixture constant in `tests/support`. |

Lane rows, unchanged from #43's answers unless noted: **mutation** (31 files) — the same absence of a Rust mutation
run, with the Rust suites asserting both directions of the new branches (a crossing holds, a shadowed crossing does
not, a release restores one session and reports it). **fuzz** (10 files) — `RolloutConfig::parse` gains no new
surface here. **model** (3 files) — the TLA+ model is untouched; a hold is not a state transition in that model,
and `npm run model:check` and `model:red` stay the gate. **dst** (none) — the manual clock is still the only
clock. **chaos** (4 files) — the escalation assumes only the audit sink, and a sink that refuses the write means
the denial is not counted and nothing is held, which is the handled case. **inventory** (20 files) — no dependency
added; `scripts/check-dependencies.mjs` reports the same 22 reviewed packages.

## Ceiling and trigger

- **Shortcut: there is no breaker type.** The hold lives on the ledger as a set of session ids, the way
  `Quarantine` holds sessions in `src/shadow.rs`, because the only thing that holds today is a repeated
  bypass. Ceiling: a second reason to hold a session would have to be pushed into the same set, and the set
  does not record why. **Trigger:** the first hold that is not an escalation — a per-tool breaker, or the
  agreeing-disagreement hold of the shadow pass — at which point the holds move out of the ledger and carry
  their reason.
- **Shortcut: `REPEATS_BEFORE_HOLD` is one number for every guardrail and it is not measured.** Ceiling: 3 is a
  policy number chosen to be one more than a retry and one fewer than a loop, and it was not derived from
  any deployment's traffic; a session that legitimately repeats one denial — a client retrying a call it
  cannot make — is held on the third attempt. **Trigger:** the first deployment whose traffic repeats one
  guardrail legitimately, at which point the threshold becomes per-guardrail in the document that already
  carries per-guardrail modes.
- **Shortcut: the ledger and its holds are in-process memory.** Ceiling: a restart forgets every count and
  every hold, and the release leaves no record of who released what, so reversibility is real within one
  process and silent across a restart. **Trigger:** the first deployment that runs the monitor as a
  restartable service, at which point counts move into durable state and both the hold and the release
  write to the hash-chained audit that #18 built.
- **Shortcut: only denials are counted.** Ceiling: a guardrail relaxed to `LogOnly` is never escalated, so a
  deployment measuring a guardrail cannot additionally find out that one session keeps hitting it.
  **Trigger:** the first deployment that wants to escalate on a shadowed guardrail, which needs the same
  count to be incremented on `LOGGED:` lines and a way to tell the two counts apart.
- **Shortcut: the decision collects at most three firings.** Ceiling: the array holds the two
  current-state checks and the target budget check, because they are the three that can be evaluated before
  the row lookup; a guard refusal is evaluated per step and a panic is not a guardrail firing.
  **Trigger:** the first check that can fire alongside a row-level decision, at which point the collection
  becomes a `Vec` and the order it is documented in has to be argued again.

## Walkthrough

This change renders nothing: one new module, the monitor's decision path, the closed denial enum, the class
table in `src/flags.rs`, `AGENTS.md` rule 9, and two test files. There is no interface, no route and no page.

driven: `cargo test` (including the doctests), `cargo clippy --all-targets -- -D warnings`,
`node scripts/check-planning.mjs`, `node scripts/check-msrv.mjs`, `node scripts/check-dependencies.mjs`,
`npm test`, `slopbuster check`, and `slopbuster sweep` over the rows this change touches. Every one is a
command; none is a browser flow.

recorded: nothing, because the change renders nothing. The artifact of this walk is the command output under
`## Evidence`, not a recording.

## Closing

- **The pre-code EGM pass ran before any code and is not independent.** Two blockers, three majors and two
  nits, all applied: `.egm-reports/pr5/consolidated_review_report.md`, with the four stage reports and the
  ponytail scope pass beside it. No EGM plugin and no subagent tool exist in this session, so it is a
  same-context pass and the report says so in its own words.
- **The pre-PR pass ran over what was built and is not independent either**, and it earned its keep: it found
  that `Monitor::release` is a public act that leaves no chain entry (a ceiling with a trigger), that a denial was
  counted before it was chained (fixed), and that this module's own documentation claimed a visibility its methods
  do not have (fixed). The first finding is the one a reader should weigh: everything else in this monitor is
  recorded before its effect, and the one call that changes what a session may do is not.

### As built

The validated diagram said the crossing writes a hold line and that the hold is checked before the frame is read.
Both are wrong in the small, and the picture below is what the code does: the token has to resolve before a
session is known, so the hold check lands after it and before the state and tool; and the crossing writes a line
only when the escalation is shadowed, because under `Enforce` the next call's `DENIED:SESSION_HELD` already says
it.

```mermaid
flowchart TD
  subgraph entry [one frame]
    F[frame] --> T{token resolves to a session}
    T -- no --> R[REFUSED, as before]
    T -- yes --> H{ledger holds this session}
    H -- yes --> HL[DENIED:SESSION_HELD, state and tool never read]
    H -- no --> C[cost_checks: deadline and visit budget collected]
  end
  subgraph resolve [one question, once]
    C --> RS[RolloutConfig::resolve over the firings]
    RS -- Enforce --> DN[deny the first ENFORCING guardrail in declared order]
    RS -- LogOnly or none --> ST[resolve_step: terminal, row, guards]
  end
  DN --> CH[record DENIED:code, then count it]
  CH --> X{count reaches REPEATS_BEFORE_HOLD}
  X -- no --> DONE[done]
  X -- yes, escalation shadowed --> LG[LOGGED:SESSION_HELD, no hold]
  X -- yes, escalation enforced --> HD[hold the session, no extra line]
  LG --> DONE
  HD --> DONE
  ST --> AD[admit: ADMIT written, then the effect]
  HL -. operator .-> REL[release: clears the hold and the counts, answers whether it restored anything]
  HD -. operator .-> REL
```
- **The diagram is unvalidated.** `validated by: not yet` stands.
- **M9's three questions, answered for what exists.** *Recipient:* the operator who reads the held set and the
  chain. There is no sink, no pager and no push here, which is the same answer `src/shadow.rs` gives for its
  alarms, and it is the ceiling of this slice rather than an oversight. *Reversibility:* `release` is the one
  reversal, it reports whether it restored anything, it clears the counts so the session is not held again on
  its next attempt, and it is memory-only — a restart reverses every hold without telling anyone. *Blast
  radius:* one session and its next call; no state is destroyed, no credential is revoked and no decision
  already written is changed.
- **What this change deliberately does not do:** a per-tool breaker, durable counts, per-guardrail
  thresholds, or escalation on shadowed guardrails. Each is named above with the event that ends its
  deferral.
