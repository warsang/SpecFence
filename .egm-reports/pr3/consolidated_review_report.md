# EGM review — SpecFence, third pass

Target: `.planning/2026-12-21-specfence-architecture.md`, 221 lines after #2 merged. FeatureRange 1..221. There
is no `## Implementation Plan`, `## Work Breakdown` or `## Implementation Steps` heading, so DetailedRange is N/A
and stage 9 was not entered: the record is a design document, not an implementation plan.

Preset: consolidated report, stages 5 to 8 without checkpoints.

## What this pass is and is not

**Not a Goldfish review.** One reviewer, in this session's context, applying the four stage lenses in sequence.
It is not an independent review, and the record must not call it one:

- The vendored copy at `.agents/skills/egm-review/SKILL.md` is the protocol and one synthesizer. Every reviewer
  persona it dispatches to (`agents/design_critic.md`, `structural.md`, `style.md`, `implementation_readiness.md`,
  `codebase_details.md`), `resources/execution_instructions.md`, the document standards and
  `skills/egm-review-loop/` are absent.
- `~/.vibe/plugins/egm` does not exist in this environment, so the plugin the previous pass used is not
  installed here.
- No subagent tool is available to this reviewer, so the protocol's own rule applies: a review in the same
  context as the work is not a Goldfish review, and the remedy is the human-installed plugin at
  https://egm.dev/install, which an agent must not fetch.
- This reviewer did not write the record and has no drafting history of it, which is the one property it holds
  in common with a goldfish. That is recorded as a fact about provenance, not as a claim of independence.

#4 stays open on that basis. Everything below is a single reviewer's reading with citations, and a citation is
checkable even when the reviewer is not independent.

## Inputs read

| Input | Verified |
| --- | --- |
| `.planning/2026-12-21-specfence-architecture.md` (TargetFile) | yes |
| `AGENTS.md`, `README.md` | yes |
| `spec/model/SpecFence.tla`, `SpecFence.Safe.cfg`, `SpecFence.Unsafe.cfg` | yes |
| `.github/workflows/slopbuster.yml`, `package.json`, `scripts/check-planning.mjs` | yes |
| `.egm-reports/pr2/consolidated_review_report.md`, `.egm-reports/pr2/intermediate_zoom_out_report.md` | yes |
| Images, attachments, URLs outside the tree | none |

Commands run for this pass, all on the merged `main` (06032d2): `npm ci`, `npm test` (19 pass, 0 fail),
`node scripts/check-planning.mjs` (exit 0), `npx slopbuster check` (100.0, PASS), `npm run model:check` (exit 0),
`npm run model:red` (exit 12). `everystate` 0.4.13 runs from `node_modules` here, so the model claims were
re-run rather than read.

## Stage 5 — Initial zoom out

**Z1 — Blocker — there is no build order, and the backlog cannot be ordered from the record.** `#L11-L50`,
`#L80-L106`. Fourteen of the twenty-one open issues sit behind #8's table schema, and the record never says which
of the five claims a first slice retires, or which claim dies first if the table is the wrong artifact. The stage
8 audit of the previous pass raised exactly this as A2; it was never filed as an issue, so the tracker still
cannot express it. Without a first slice, "the diagram is validated" approves fourteen issues at once.

**Z2 — Blocker — both questions that gate everything are still unanswered, and they are not a reviewer's to
answer.** `#L199-L207`. What is deployed, what the monitor's inputs and rule for arguments are, and who the
adversary is. Every catalog, caps and shadow-pass item is downstream: the catalog is only a trust root if the
adversary cannot write it, and that is a property of the deployment, not of the design. A review that keeps
finding downstream defects while these two are open is generating work, not reducing risk.

**Z3 — Major — the catalog distribution layer is scheduled before any tool call is mediated.** `#L54-L78`,
`#L161-L169`. Curated packs, a lock with provenance and debt, a re-lock command that prints a diff, contributed
packs, an override review path: that is a package ecosystem for workflows that do not exist, and the record's own
ceiling registers it as a shortcut with a trigger. The issue order (#9 then #10) ships it before the verifier,
the monitor or a single mediated call exists. The first slice needs a hand-written fixture catalog and nothing
more.

## Stage 6 — Comprehension test

Paraphrase, written from the document alone:

> **FeatureRange (1..221).** SpecFence compiles a plan into a frozen transition table, verifies that table
> in-process before an agent session starts, and then lets a deterministic monitor execute only the transitions
> in it. Nothing untrusted reaches the table: the plan is treated as attacker-controlled, and the trust root is a
> tool catalog that is built on install and pinned. The worker has no credentials and no network; the component
> that enforces has the keys. A model checker is a second opinion applied after the decision, never a gate, and
> disagreement with the verifier is an alarm. Every failure resolves to a deny with one static code, and nothing
> from the worker flows back to the planner or the compiler.

**C1 — Blocker — the paraphrase cannot name the enforcing component, because the document names it three ways
with incompatible properties.** `#L28-L29` gives "the watchdog" the API keys and the loopback listener;
`#L125` draws a "watchdog compiler, air-gapped"; `#L15-L16` says the enforcing monitor "contains no model and no
network access"; and `#L134-L135` has that monitor hold the keys and reach "tools and outbound side effects". A
component with no network access cannot be the only egress. This is the previous pass's B1, and the edits that
pass landed did not touch it: the sentence at `#L15-L16` and the two diagram nodes still contradict each other.

**C2 — Major — "chart" is still undefined, and the diagram still freezes the table after the verifier accepts
it while the prose verifies "the exact bytes of the frozen transition table".** `#L13-L14`, `#L23`, `#L131`. The
freeze order is inverted between `#L131` ("accept" then the table) and `#L23-L24` (verify the frozen bytes). It
is a one-word fix, and it is claim 3's entire content. Unchanged from the previous pass's M4.

**C3 — Major — the evidence bullet describes a model that is not in the tree.** `#L84-L85` says the model
"models `start -> read_untrusted` setting `tainted`, with two competing successors out of the tainted state".
Checked against `spec/model/SpecFence.tla`: `SafeNext` offers `RequestApproval` only and `UnsafeNext` offers
`SendFromTainted` only. Neither run ever has two enabled successors, so the sentence is false of both committed
specifications. In the section whose contract is "what has actually been run", this is the same class of defect
as the deadlock bullet the previous pass fixed.

## Stage 7 — Critiques (design, structural, style)

Only what is new or newly verifiable; the previous pass's open items are audited below rather than repeated.

**D1 — Blocker — an evidence obligation with no owner.** `#L92-L96` ends "this bullet is `not run` from this tree
until a third config lands with the check on". No issue tracks that config. A record that states an obligation
nobody owns will keep stating it. The remedy is small and was measured while writing this review: the second half
needs no new model, since a specification whose only successor leads to a state with no enabled action reports
`Error: Deadlock reached.` with exit 11 from this tree.

**D2 — Major — the model's temporal property is not the verifier's liveness property.** `#L90-L91` cites
`TerminalReachable == <>[](node = "done")`, which names one state. Issue #11 rejects a chart in which a
non-terminal state cannot reach *any* terminal, and a chart may have several terminal states. A renderer that
emits `<>[](node = "done")` per chart will disagree with the verifier on every chart with two terminals, and the
differential corpus (#16) will report a false disagreement as its first result. The record must say whether the
rendered property is a disjunction over the terminal set.

**D3 — Major — `## Evidence` claims the harness is proven, and the proof covers three of its four branches.**
`#L99-L101`, `.github/workflows/slopbuster.yml` `spec model` job. The job asserts exit 12 and the invariant name
for the red model. It does not assert that the safe model's exit 0 came from a completed exploration rather than
from a checker that stopped early, and it cannot: exit 0 is exit 0. Cheap remedy: require the "no error has been
found" line as well as the exit status, the way the red half requires its own line.

**D4 — Minor — the README's count is stale.** `README.md#L8-L10` points at "the four open questions that matter
most"; the record lists six, `#L209-L221`. Nothing recomputes that number, so it drifts on every edit.

**D5 — Minor — the header's EGM line no longer describes the record's reviews.** `#L4-L8` names one pass from
2026-12-23. This pass is a second one, differently run, and a reader who trusts the header would not know that
the current file has been read by anyone else.

## Stage 8 — Intermediate zoom out, auditing this review

**A1 — the list is dominated by downstream items, and Z2 is why.** Thirty-odd items now, most of them about the
catalog's tier rules and the shadow pass. Both are unbuildable until Z2 is answered, and continuing to review
them produces text, not decisions. The honest disposition for that group is "waiting on Z2", not "fix now".

**A2 — my severities were too generous in one place.** D3 as a Major is wrong: a checker that silently stops
early is a hypothetical, and the exit-0 branch is already covered by the safe model's `TerminalReachable`
property, which fails if exploration is incomplete. D3 is a Minor.

**A3 — Z1 is the finding that matters, and it is not a criticism of the record's design, it is a criticism of
its sequencing.** The previous pass concluded the same and filed nothing. This pass files it, and the ponytail
scope pass beside this report proposes the slice.

**A4 — the four decisions in #3 survive this review**, with one repair attached: decision 2 says the monitor holds
the credentials and the worker has no network, which C1 shows the document currently states in a way that
contradicts itself. Validate the decisions, not the prose. The prose needs the role split first.

**A5 — what this pass did not do.** No stage 9, because the record has no implementation plan. No browser walk,
because nothing here renders. No independent context, as recorded above. No run of `everystate` on the trap
specification beyond the exit-status experiment described in D1.

## Verdict

Unchanged in kind from the previous pass: **not approved**, one Blocking finding on the document itself (C1),
one Blocking finding on ownership (D1), and two Blocking questions that belong to the human (Z2). The diagram's
four load-bearing decisions are intact. The sequence that unblocks the tracker is: repair C1, land D1's config,
answer the two Closing questions, then build the slice in `.egm-reports/pr3/ponytail_scope.md`.
