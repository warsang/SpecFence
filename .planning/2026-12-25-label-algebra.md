# The label algebra: two vocabularies, one rule

- issue: #25, "Pin the label algebra: the join rule, and what a tool that is both source and sink means"
- branch: `vibe/label-algebra`, cut from `origin/main` at `7f9914d`
- opened: 2026-12-25
- subject: #25's three questions answered in code — the label set as a type, the combination rule as a
  function, and the deliberate verdict on a call that both reads untrusted bytes and carries them out
- not in scope: no change to the verifier's reachability rule, the monitor's closed enum or the catalog's two
  bits. This writes down what they already do, turns the combination rule into one function that the compiler
  calls, and adds the test that fails if the rule changes shape

## Claim

Six things. The first two are the vocabularies, the next three are the answers, the last is the check that
the answers are the same everywhere.

1. **A catalog label is a pair of independent capability bits, not a member of a lattice.**
   `catalog::ToolLabels { reads_untrusted, carries_data_out }` has four states and no order between them, and
   `ToolLabels::RESTRICTIVE` — both bits set — is the name tier 3 uses in code and in the architecture
   record's sentence "the strictest label for anything unrecognised". `ToolLabels::verdict` answers `Admit`
   or `Deny` and `is_dual` is the only question it asks.
2. **The table's vocabulary is a flat four, and `Approval` is a node kind.** `spec::Taint { Pure, Source,
   Sink, Approval }` has no ordering, and `Taint`'s own documentation says why `Approval` is a member here and
   not a capability in the catalog: a frozen table names nodes, and a node that gates what follows it on a
   person has to be one of them. `ToolLabels` has no approval bit, so a catalog label can never produce it.
3. **The combination rule is a function, and its only defined values are the diagonal.** `Taint::join`
   answers `Some` for the four pairs where both sides are the same and `None` for the other twelve.
   `compiler::table::derive` calls it, so the refusal `COMPILE_AMBIGUOUS_TAINT` is the function's answer
   rather than a second rule written next to it. `a_taint_joins_only_with_itself` walks all sixteen ordered
   pairs and both refusals per pair, and `two_labels_arriving_in_one_state_are_refused_rather_than_joined`
   keeps the compiler's side honest.
   It is deliberately **not** a join with `Pure` as a bottom: merging a pure call and a source call into one
   state would make the state's taint depend on which call the reader expects, and the point of freezing the
   table is that the answer does not depend on that.
4. **Taint survives a pure step.** The verifier's exfiltration check deletes approval nodes and
   literal-set-guarded edges and traverses every other state, `Pure` included, so a source that reaches a
   sink through a `pure` node is still a violation.
   `taint_survives_a_pure_step_and_the_witness_names_it` is that sentence as a test: a chart whose path is
   `read -> noop -> send` is rejected with `EXFILTRATION`, and the witness path names `passthrough`, which is
   the state a reader would have called harmless. This is #25's second question answered the only way that
   keeps the graph honest: a pure tool does not launder.
5. **A tool that both reads untrusted bytes and carries them out is denied, not mediated.**
   `ToolLabels::verdict` answers `Deny` for the dual pair because there is no point inside one call at which
   to place an approval node, `compile` answers `COMPILE_TOOL_DENIED` for the same reason, and the model has
   a `DualCall` action so the second opinion can see the shape.
   `a_dual_label_is_denied_before_any_node_can_mediate_it` pins the catalog side;
   `a_dual_call_is_denied_when_a_pack_labels_it` and `a_dual_call_is_denied_when_nothing_labels_it` pin that
   a curated label cannot clear it and that the tier-3 default is the same verdict;
   `a_dual_call_is_denied_where_the_catalog_denies_it` pins the compiler's agreement; and
   `every_bit_combination_maps_to_the_pins_own_verdict` pins that the two vocabularies cannot drift on any of
   the four combinations.
   The architecture record's claim that a heuristic mistake "costs an approval prompt" is therefore false for
   exactly this case, and this record says so rather than repeating the claim.
6. **The verifier and the monitor quote one rule.** The verifier refuses a reachable sink without a mediator
   with `EXFILTRATION`; the monitor refuses a pair the table does not hold with `TRANSITION_DENIED` and a
   table compiled against another pin with `CATALOG_MISMATCH`, and a dual call can reach neither because the
   compiler never emits one. Both read the same two bits: a state's taint is derived from them and from
   nothing else.

## Evidence

Measured in this worktree on the tree this record is committed with, 2026-12-25.

- **`cargo test --all-features`**: 2 unit + 22 `tests/catalog.rs` + 22 `tests/compiler.rs` + 6
  `tests/guard_test.rs` + 5 `tests/label_algebra_test.rs` + 25 `tests/lock.rs` + 23 `tests/monitor.rs` + 7
  `tests/relock.rs` + 16 `tests/render.rs` + 20 `tests/shadow.rs` + 27 `tests/spec.rs` + 20 `tests/verifier.rs`
  + 17 doctests — 212 passing, 0 failing.
- **`cargo clippy --all-targets --all-features -- -D warnings`**: exit 0, no warning.
- **The join's own test is on all sixteen pairs**, not on the two the doctest names: five tests in
  `tests/label_algebra_test.rs`, one of which walks every ordered pair and asserts `None` in both directions
  for each off-diagonal pair.
- **The two vocabularies agree on all four bit combinations**, which is what
  `every_bit_combination_maps_to_the_pins_own_verdict` compares rather than restating.
- **The gate and the scripts** are recorded under `## Closing`, with the verdict this run printed.

## Diagram

- validated by: not yet. The maintainer has not answered on this diagram; it records the two vocabularies and
  the one function this change wrote down, and nothing downstream may treat it as approved.

```mermaid
flowchart TD
  subgraph catalog [catalog: two bits, no order]
    BITS["ToolLabels { reads_untrusted, carries_data_out }"] --> Q1{is_dual}
    Q1 -- no --> ADMIT[Verdict::Admit: a node fits on one side of the call]
    Q1 -- yes --> DENY[Verdict::Deny: no point inside one call for a node]
  end
  BITS --> T{Pure, Source, Sink}
  T --> DERIVE[compile: derive one taint per state]
  DERIVE --> J{"Taint::join(known, arriving)"}
  J -- same on both sides --> KEEP[Some: the state keeps that taint]
  J -- anything else --> REF[None: COMPILE_AMBIGUOUS_TAINT, the plan is refused]
  KEEP --> TABLE[frozen table]
  TABLE --> VER{verifier reachability}
  VER -- source reaches sink, no approval on the path --> EXF[EXFILTRATION, with the witness]
  VER -- approval node on every path --> OK[accepted]
  APPROVAL["Taint::Approval: a node kind, never a catalog bit"] --> VER
  TABLE --> MON{monitor}
  MON -- pair not in the table --> TD[TRANSITION_DENIED]
  MON -- table compiled against another pin --> CM[CATALOG_MISMATCH]
```

## Ceiling and trigger

- **Shortcut: the join refuses rather than merges, so some safe plans are refused.** Ceiling: a plan whose
  state is reached by one pure call and one source call is refused with `COMPILE_AMBIGUOUS_TAINT`, although
  the source's taint would dominate if the algebra had a top. That is a refusal a planner can hit and cannot
  argue with. **Trigger:** the first planner transcript refused for `COMPILE_AMBIGUOUS_TAINT` where one of the
  two calls is pure, at which point `join` grows a `Pure` case, and the test that proves the surviving taint
  is the restrictive one lands in the same commit.
- **Shortcut: taint is per state, and the exfiltration channel is argument values.** Ceiling: the graph proves
  that a mediated node sits between a read and a write, not that the value written is the value read. A sink
  in a state with a literal-set guard that names only part of its argument set narrows the gap and does not
  close it, which the verifier's guard rule states and this record does not fix. **Trigger:** the first chart
  whose guard is a partial literal set over the same argument a source produced, at which point the guard rule
  grows a clause and `docs/` gains the provenance scheme it needs.
- **Shortcut: the algebra is written down once, so a later change can contradict it.** Ceiling: this record is
  prose next to the code, and nothing stops a future commit editing `Taint` or `ToolLabels` without touching
  it; the tests catch a change of shape, not a change of story. **Trigger:** the next change to either type,
  which must update this record in the same commit — and the review checklist in `AGENTS.md` is where that is
  enforced, not here.
- **Shortcut: the deliberate verdict is denial because approval binding came late.** Ceiling: a call that both
  reads and sends could in principle be admitted by a gate bound to its canonical arguments, and `#19` landed
  the binding but not a per-call gate for this shape. Denial is the conservative answer, not the final one.
  **Trigger:** the first deployment that needs a dual call to run, at which point the gate is a new node kind
  and this record's third answer changes rather than being quietly ignored.

## Walkthrough

This change renders nothing: one function and its documentation in `src/spec.rs`, one call site in
`src/compiler/table.rs`, one new test file `tests/label_algebra_test.rs` and five tests in `tests/spec.rs`.
There is no interface, no route and no page, so there is no flow to drive and nothing to look at.

driven: `cargo test --all-features` (212 passing), `cargo clippy --all-targets --all-features -- -D warnings`,
`node scripts/check-planning.mjs`, `node scripts/check-dependencies.mjs`, `node scripts/check-msrv.mjs`,
`npm test`, and the gate. Every one is a command; none is a browser flow.

recorded: nothing, because the change renders nothing. The artifact of this walk is the output under
`## Evidence`.

## Closing

- **The EGM pass is not run over this change.** It was written in the same context that wrote the code it
  describes, which is never independent, so there is no fresh-eyes review of it here. The protocol vendored at
  `.agents/skills/egm-review/SKILL.md` is protocol text rather than a runnable plugin. `not run` is the
  status, not "no findings".
- **The diagram is not validated.** `validated by: not yet` stands, and the pull request carries the same
  wording.
- **Gate:** recorded below from the run that finished on this tree.

### Sweep answers (rule 7)

`./node_modules/.bin/slopbuster sweep` on this tree answers the rows this change touches; the rows it does
not touch are answered in the records for the steps that introduced them.

| kind | row | answer |
| --- | --- | --- |
| literal | `visit_budget`, `taint`, `version` | owner: `src/keys.rs` for the table's key names, `spec::parse` for the schema. This change adds no new spelling of any of them: the test file parses fixtures through `spec::parse` and asserts on types rather than on key text. |
| name | `join` | owner: `spec::Taint::join`. It is the only function by that name in the crate, and the point of the change is that the compiler calls it instead of re-deriving the rule. |
| name | `Taint`, `Source`, `Sink` | owner: `spec`, with `catalog::ToolLabels` owning the two bits they are derived from. The test file imports both rather than re-declaring either. |
| lane | mutation | partly answered: `a_taint_joins_only_with_itself` fails if `join` starts answering `Some` off the diagonal, and the compiler's `two_labels_arriving_in_one_state_are_refused_rather_than_joined` fails if `derive` stops calling it. There is no mutation run over the crate, and no owner for one. |
| lane | fuzz | `spec::parse` bounds its input before parsing and `compiler::parse` bounds its own; this change adds no parser, so the lane's signal is unchanged and stays unanswered. |
| lane | model | the TLA+ model is checked in CI, and `spec/model/corpus/` renders eleven charts. This change adds no invariant to it: the label algebra is a rule about a document, and the model's `DualCall` action already covers the shape. |
| lane | dst | not a concept for this change: `join` is pure, total on the diagonal and has no clock, scheduler or socket to misbehave. |
| lane | chaos | the only input that can be absent is a pin, and an absent pin entry is `COMPILE_UNKNOWN_TOOL` rather than a default label — handled, and tested in `tests/compiler.rs`. |
| lane | inventory | `scripts/check-dependencies.mjs` is the crate inventory and no crate is added; every concept this record names has one file owner — `src/spec.rs` for the vocabulary and the rule, `src/compiler/table.rs` for its single caller, `tests/label_algebra_test.rs` for the proof. |
