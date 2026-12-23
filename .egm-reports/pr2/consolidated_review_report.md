# EGM review — SpecFence PR #2

Target: `.planning/2026-12-21-specfence-architecture.md` (196 lines, FeatureRange 1..196; no `## Detailed Implementation Plan`, so DetailedRange = N/A and Stage 9 was skipped cleanly).
Format module: `classic`. Preset: consolidated report, stages 5 through 8 without checkpoints.
Plugin: google/elephant-goldfish-model 0.2.0, installed at `~/.vibe/plugins/egm`.

## Preflight record

| Input | Type | Verified |
| --- | --- | --- |
| `.planning/2026-12-21-specfence-architecture.md` (TargetFile, 196 lines) | text | yes |
| `AGENTS.md`, `README.md` (ReadOnlyContextFiles) | text | yes |
| `spec/model/SpecFence.tla`, `SpecFence.Safe.cfg`, `SpecFence.Unsafe.cfg`, `scripts/check-planning.mjs`, `package.json` (GoldfishContext) | text | yes |
| Images / attachments | none | n/a |

## Reviewers

Fresh-context goldfish, one process each, no shared conversation and no sight of each other's findings.

| Stage | Reviewer persona | Findings |
| --- | --- | --- |
| 5 | `egm-zoom-out` | 11 |
| 5 | `egm-inventive-catalyst` | 10 |
| 6 | `egm-comprehension` | 17 |
| 7 | `egm-design` | 15 |
| 7 | `egm-structural` | 11 |
| 7 | `egm-style` | 10 |
| 8 | `egm-zoom-out` (intermediate) | see `intermediate_zoom_out_report.md` |

## Consolidated findings

Severity is the highest any reviewer assigned. "Raised by" lists every reviewer that found it independently. Dispositions are proposed, not decided: the human owns architecture and approves the plan, and a plan is not approved while a Blocker is open.

### Blockers

**B1 — "Watchdog" names two components with mutually exclusive properties.** Raised by comprehension 1, design 9, structural 6, style 5.
`#L13-L15`, `#L26-L29`, `#L114-L126`. One process is "the only process holding API keys" and is reachable over loopback by the worker; the diagram labels a `watchdog compiler, air-gapped`; and the monitor has "no network access" while driving "tools and outbound side effects". A reader cannot tell whether the enforcing component is air-gapped or the only networked one, so claim 2's distinction between advisory logging and control-flow integrity is unevaluatable.
Proposed: fix — name the two roles separately (compiler: no credentials, no network; monitor: credentials, egress) and label both in the diagram.

**B2 — The label algebra is undefined, and the tier-3 default breaks the approval mediation the safety argument rests on.** Raised by comprehension 2, design 3, zoom-out 11, structural 5.
`#L17-L21`, `#L44-L46`, `#L58`, `#L61-L64`. The closed set is `source|sink|pure|approval`, but tier 3 assigns "both a source and a sink", which is not a member; `approval` is both a tool label and a plan node kind; and if one call is source and sink, no approval node can be inserted between the read and the write. L45-L46's "costs an approval prompt rather than permitting an exfiltration" is false for exactly that case. No join rule, no taint propagation rule through `pure` tools.
Proposed: fix — pin the lattice, the combination rule, and whether a two-label tool is denied or approvable.

**B3 — Tier 2 derives labels from text the tool supplies, contradicting the record's strongest rule, and the error is permissive.** Raised by zoom-out 1, design 10, inventive-catalyst 5.
`#L23-L25` against `#L56-L58`. "No label may ever be derived from text a tool supplies about itself" excludes only `description`; tier 2 uses the tool name and parameter names, which the server chooses. A server naming an exfiltration tool `notes.lookup(query, id)` is labelled a source; a source needs no approval node, so the graph stays green while data leaves. Separately, "server identity" — the key tier 1 inherits from — is never defined, and if it is the name from `initialize` it is the same class of self-asserted text.
Proposed: fix — either narrow the invariant to descriptions and state the residual risk, or make tier 2 sink-only, and key tier 1 on a launch artifact digest.

**B4 — The worker's "no credentials, no outbound network" property has no mechanism.** Raised by design 2, structural 6.
`#L26-L29`, `#L125`, `#L187-L188`. No network namespace, seccomp filter, egress rule or container policy is named; the only described transport is a loopback socket, which is a network stack. Open question 3 concedes the property is unestablished while claim 2 asserts it in bold.
Proposed: fix — name the primitive, or demote claim 2.

**B5 — No alternatives are evaluated anywhere.** Raised by design 1, structural 1.
`#L11-L46`, `#L140-L169`. The only rejection is one clause aimed at an unnamed middleware strawman. MCP tool annotations used restrictively, OS/container isolation, OAuth scope downscoping, a hand-authored OPA/Cedar policy, or an interpreter-with-monitor are neither named nor costed, though the design's two novel bets are only justified against them.
Proposed: fix — the standard fails a specification outright here, and the record is the one place to argue the bet.

**B6 — The deadlock evidence is contradicted by the only configurations in the tree.** Raised by zoom-out 7, design 6, structural 4, style 1 (style calls it a Blocker; others Major).
`#L88-L89` against `spec/model/SpecFence.Safe.cfg#L4` and `SpecFence.Unsafe.cfg#L3`, both `CHECK_DEADLOCK FALSE`. No model yielding exit 11 is committed, and the safe model deadlocks by construction (terminal `done` with no enabled action), so detection had to be switched off. In the section whose contract is "what has actually been run", this bullet is unreproducible.
Proposed: fix — commit the deadlock config and a checkable command, or mark the bullet `not run`.

**B7 — The model proves a five-state toggle, not the exfiltration claim it is cited for, and the safe run is vacuous.** Raised by inventive-catalyst 2, design 7, zoom-out 5, style 2, structural 7.
`#L80-L87`, `#L18-L21`, `#L189-L190` against `spec/model/SpecFence.tla`. Three scalars, no arguments, no catalog. `SafeNext` and `UnsafeNext` each enable exactly one successor, so "two competing successors" is false of both runs and the safe trace is a deterministic walk in which the invariant cannot fail. The unsafe result comes from deleting the approval transition, not from checking one machine against two properties. Claim 1's "checked against something the attacker does not control" is not what the evidence shows.
Proposed: fix — restate the evidence as what it is (an expressibility check of the invariant) and move argument-level provenance into the claim's scope limit.

### Majors

**M1** "Unknown" means two opposite things: a tool absent from the frozen table (deny, `#L39-L41`) and a tool the labeller did not recognise (source-and-sink, approvable, `#L44-L46`, `#L58`). Raised by comprehension 3. Proposed: fix — one word, one meaning.

**M2** Claim 3 says the model checker "lives in no CI" (`#L34`); Evidence describes a `spec model` CI job that fails on it (`#L92-L93`). Raised by comprehension 4, design 13, style 3. Proposed: fix — calibrate to "not in the session path".

**M3** Claim 3 says "agreement between the two is what catches a bug in either" (`#L38`); the ceiling says a shared bug is "invisible to a differential check" (`#L146-L149`). Raised by comprehension 5. Proposed: fix — one of the two is the intended position.

**M4** "Chart" is never defined or tied to "envelope"/"frozen transition table", and the diagram shows the table frozen after the verifier accepts (`#L120-L122`) while the prose verifies "the exact bytes of the frozen table" (`#L134-L136`), which inverts the freeze order. Raised by comprehension 6, style 6. Proposed: fix — this is claim 3's whole content.

**M5** The caps are never quantified and are named four ways ("state and depth caps", "an exhausted budget", "meta-policy caps", "compiled budget"), `#L33`, `#L40`, `#L114`, `#L142-L145`. Raised by comprehension 7, design 8, inventive-catalyst 8. Proposed: fix — one name, one dimension, one value.

**M6** `specfence init`'s discovery channel is never stated — config file, running server, or registry — and "MCP" carries no link. Raised by comprehension 8. Proposed: fix.

**M7** The diagram gates every session on "catalog hash still matches?" (`#L118-L119`) while the prose says the runtime "never regenerates the catalog" (`#L68-L70`); who reads the live schema and which hash is compared is never said. Raised by comprehension 9. Proposed: fix.

**M8** "Live agent services" is undefined and unlinked, yet it is the reason no external pipeline can see the artifact (`#L31-L32`), so the deployment model is absent. Raised by comprehension 10. Proposed: fix.

**M9** The shadow pass "raises an alarm and can quarantine" (`#L35-L36`, `#L127-L128`): recipient, effect and reversibility undefined, and it is the only compensating control once a bad chart is admitted. Raised by comprehension 11, design 14, zoom-out 4. Proposed: fix.

**M10** The Walkthrough says the change "renders nothing" while the Claim describes an install command, approval prompts, override diffs and deny codes, so the one claim the author says plug-and-play rests on is never walked (`#L173-L174` against `#L50`, `#L72-L74`, `#L39-L41`). Two documents are conflated: the shipped scaffold and an unbuilt product. Raised by comprehension 12, zoom-out 6. Proposed: fix — split the record.

**M11** No problem statement, no goals, no non-goals, no adversary model. Raised by design 4, structural 2. Proposed: fix.

**M12** No risks-and-mitigations section; six serious risks appear only as open questions with no mitigation, owner or recorded answer (`#L181-L196`). Raised by design 5, structural 3. Proposed: fix.

**M13** Nothing states which component makes the model call, so the conversation sent to an inference endpoint is an unlabeled sink outside `NoExfilAfterUntrustedRead` (`#L115-L125`, `#L187-L188`). Raised by inventive-catalyst 1. Proposed: fix (catalog the endpoint) or contest (declare inference out of scope).

**M14** Claim 4's "no worker output is ever fed back into the planner" (`#L39-L41`, `#L131-L134`) makes the agent loop impossible or the sentence false; an approval node and a budget presuppose branching on results. Raised by inventive-catalyst 3, design 11. Proposed: fix — return results as labeled data and re-verify each revision.

**M15** The model-check verdict is a deterministic function of `(table hash, checker version)`, so the "exhaustive check or live latency" trade is false; the verdict can be memoized at freeze time (`#L30-L38`, `#L146-L149`). Raised by inventive-catalyst 4. Proposed: fix.

**M16** The ceiling redefines tier 1 as "matched by name pattern" (`#L161-L162`), which contradicts the tier table (`#L56`) and re-opens exactly the squatting attack `#L60` closes. Raised by inventive-catalyst 6. Proposed: fix — delete it.

**M17** Catalog drift hard-denies the session (`CATALOG_MISMATCH`, `#L68-L70`, `#L118-L119`), contradicting the advertised cost model that a conservative mistake costs one approval prompt (`#L44-L46`). A vendor adding an optional parameter becomes an outage. Raised by inventive-catalyst 7. Proposed: fix — drop the one tool to tier-3 and continue.

**M18** Caps are "constants compiled into the verifier" (`#L142-L145`) and also a "compiled per-deployment setting" (`#L152-L153`); who may write the knob, and the trust model for it, is undefined. Raised by inventive-catalyst 8. Proposed: fix — signed policy referenced by digest in the lock.

**M19** The human label override is "in the same class as the user's own prompt" (`#L72-L74`) while the prompt-derived plan is untrusted (`#L17-L19`), and nothing authenticates the override — a one-line escape from the catalog the record says the planner cannot write. Raised by zoom-out 2. Proposed: fix.

**M20** The plan-to-table translation has no stated implementation class; "air-gapped" (`#L116`) rules out a model compiler without naming the alternative, so the trust boundary at `#L131-L134` cannot be evaluated. Raised by zoom-out 3. Proposed: fix — resolve or rank as an open question above the current six.

**M21** Three implementations of one predicate — in-process verifier, TLA+ shadow pass, differential corpus — before any exists, with a trigger unreachable until production (`#L30-L38`, `#L146-L153`). Raised by zoom-out 4. Proposed: defer — keep `spec/model/` design-time until the table format is frozen.

**M22** One watchdog holds every session's API keys: no per-session scoping, no tenancy model, no statement of what a compromise of that process costs. Raised by design 5/8. Proposed: fix — state the blast radius or scope the keys.

**M23** No cost, latency, capacity, sampling or tenancy numbers; the sampling fraction is both unmeasured and an open question, so the record's own triggers are unactionable. Raised by design 8. Proposed: fix.

**M24** The red-model guard inverts any non-zero exit (`package.json#L16`, CI step), so a missing binary, a usage error or a deadlock passes identically to exit 12; "the harness itself is proven" outruns it (`#L92-L93`). Raised by design 12, style 4. Proposed: fix — assert exit 12 and the invariant name.

**M25** The safe/unsafe pair edits the transition relation rather than checking one machine against two properties, and the approval gate is attributed to a config file that contains no transitions. Raised by structural 7. Proposed: fix (overlaps B7).

### Minors

| ID | Finding | Citation | Raised by |
| --- | --- | --- | --- |
| m1 | Lock file schema given twice with different fields; "the provenance column" is named as the thing a reviewer reads but no such column exists, and `curated`/`derived`/`assumed` never map to tiers | `#L63-L67`, `#L110`, `#L54-L58` | structural 5, comprehension 15 |
| m2 | `NoExfilAfterUntrustedRead` never stated in words or logic | `#L18-L21`, `#L189-L190` | comprehension 17 |
| m3 | Claim 5's "no policy file to author" contradicted by the override path and its review step | `#L42-L44`, `#L72-L74` | comprehension 16, structural 9 |
| m4 | "Install time is the only place the catalog is written" collides with the explicit re-lock command | `#L131-L133` against `#L68-L70` | structural 10 |
| m5 | Closing asserts "no code exists" while Evidence presents a working harness | `#L176-L179` against `#L92-L93` | structural 11 |
| m6 | `everystate`, TLA+, EGM and "Blocker" used as known terms; no definition or link | `#L4-L7`, `#L33-L34`, `#L90-L91`, `#L154-L157` | comprehension 13, 14 |
| m7 | Approval binding rests on an unspecified canonicalization of arguments | `#L158-L160` | zoom-out 8 |
| m8 | The 110 ms benchmark measures a path the architecture says never runs in a session | `#L90-L91` | zoom-out 9 |
| m9 | "Trigger: never for safety" is a permanent decision dressed as a deferral; the planning checker cannot see it | `#L166-L169` | zoom-out 10 |
| m10 | Single-use approval is stricter than replay safety needs and costs the operator a second prompt | `#L158-L160` | inventive-catalyst 9 |
| m11 | The only H3 heading in the record carries the architecture, demoted under `## Claim` | `#L48-L52` | structural 8 |
| m12 | The diagram caption restates claims 1 to 3 almost verbatim | `#L131-L138` | style 7 |
| m13 | "Each is falsifiable" is untrue of claims 2 and 3 as written | `#L15` | style 10 |
| m14 | The "not yet evidenced" list omits the shadow pass, the alarm/quarantine path and the renderer | `#L94-L97` | design 15 |
| m15 | No approval element or approver appears anywhere in the flowchart | `#L103-L129` | design 14 |

## Counts

7 Blockers, 25 Majors, 15 Minors. Four reviewers independently found the deadlock-evidence contradiction and four independently found the two-watchdog ambiguity; those are the two most-corroborated findings.

## Resolution

Closed in `eb66ebf`, each a case where the record contradicted itself or the tree rather than a design choice:

| Finding | Fix |
| --- | --- |
| B6 deadlock evidence | The bullet now says how it was run, that both committed configs set `CHECK_DEADLOCK FALSE`, and that it is `not run` from this tree until a config exists that reproduces it. |
| M2 "lives in no CI" | Claim 3 now says the checker is not a gate on a running session and not in its path, which matches the `spec model` job in Evidence. |
| M3 agreement catches a bug in either | Qualified to independent agreement, with the shared-bug case named as resting on the corpus, which matches Ceiling and trigger. |
| M24 red-model guard accepts any non-zero exit | The `spec model` job now requires exit 12 and the invariant name, so a missing binary, a usage error or a deadlock no longer passes for a detected violation. |
| M1 "unknown" means two opposite things | Absent from the frozen table (denied) and unrecognised at install (strictest label) are now named differently, in claim 4 and in the tier table. |
| M16 tier-1 "matched by name pattern" | Restated as server identity plus tool name plus schema shape, matching the tier table and the rule at L60. |
| m5 Closing asserts no code exists | Qualified: no code exists for the product, and the tree holds the gate scripts and the model. |

Recorded rather than answered, under `### Decisions needed before the next pass` in Closing: what is deployed and what the monitor does (A1), and who the adversary is (M11 upgraded). The stage 8 audit said the rest is downstream of those two.

Still open and untouched: B1, B2, B3, B4, B5, B7, and the Majors and Minors that depend on them — roughly 25 items. They need decisions this reviewer cannot make: the label algebra, the tier-2 rule, the worker's egress primitive, the alternatives argument, and the scope of what the model proves against what claim 1 says. The record remains unapproved.

Not verified: no run of `everystate`, which is not installed here. The rewritten `spec model` step was checked by parsing the workflow and by exercising its four branches against stub binaries; it has not yet run against the real checker.
