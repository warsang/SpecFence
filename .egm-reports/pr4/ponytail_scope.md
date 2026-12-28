# Ponytail scope pass — guardrail rollout modes

Run on the same record after the EGM pass, per `AGENTS.md` step 2 of the pre-code loop. Its verdict is binding
on scope.

## Verdict

Ship one module, two call sites, two test files, one `AGENTS.md` sentence. The plan is already at that size and
nothing in it needs splitting.

## Cut

- **No `Site` enum.** Whether a guardrail is checked at session start or per call is documentation. The
  `ceiling` already carries the behavioural difference, and a second accessor that no branch reads is a field
  nobody asked for.
- **No `Governed<T>` wrapper or verdict type.** `resolve` returns a `Mode` and `decide` branches on it. A
  wrapper around the existing `Prepared` would be a conversion layer between two types that already agree.
- **No reload, no per-session override, no percentage rollout.** Already cut in the record; the pass confirms
  the cut and that no scaffolding for them is worth writing.
- **No per-guardrail note or reason field in the config.** An operator's reason belongs in the pull request and
  in the record, not in a file the crate parses: a free-text field in a trust-boundary document is a field
  somebody puts untrusted text in.
- **No new dependency.** `serde_json` is already a runtime dependency and the codes are `&'static str`.

## Keep, against the lazy default

- **The fold in claim 5.** Five lines and one test. Deleting it means the rule is re-derived at two sites
  later, which is how the two sites disagree.
- **The bounded parser with four refusal codes.** Refusing the whole document is the only behaviour that makes
  "absence is Enforce" safe; a lenient parse would load half a config and leave an operator believing the
  other half applied.
- **`Off` as a third mode.** The user asked for relax *and* enforce, and `Off` is the mode that says "we do
  not want this check"; collapsing it into `LogOnly` would make a decision to stop measuring invisible.

## Ceiling the record must keep

Two dials is thin. The pass accepts it because the schema is complete and the class table is the part that
will not change; a third site changes a ceiling, not the document format.

## Standing constraints this pass checked

- Nothing in the config may be reachable from a plan, table or catalog document: `RolloutConfig` gets no
  `Deserialize` and no public field, a `compile_fail` doctest pins it, and the table parser already refuses an
  unknown `rollout` key.
- No suppression, no baseline edit, no renamed or deleted test to make the gate green.
- Every new non-trivial branch gets a test that fails when the branch is removed.
