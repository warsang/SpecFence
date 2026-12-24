# EGM stage 8 — Intermediate Zoom Out (PR #2)

Persona: `egm-zoom-out`, standard `zoom-out-standard`. Fresh context; reads the target and the consolidated stage 5-7 findings (`.egm-reports/pr2/consolidated_review_report.md`), auditing rather than repeating them.

## A. What the record still gets wrong at altitude

**A1 — Blocker.** The record never says whether SpecFence is a runtime the agent runs inside or a component an existing framework calls, and the one component that enforces anything — the monitor — has no interface, no decision rule and no evidence.
`#L26-L41`. Claims 2 and 4 describe a process topology with no owner and an enforcement core with no design. B1 is a symptom (the reader cannot tell who the watchdog is because the topology is unowned); B4, M8 and M13 are symptoms. The monitor appears in three diagram nodes and two claims, is absent from Evidence and from Ceiling and trigger, and `#L13-L15` says the whole product is that it enforces the envelope. The record specifies three catalog tiers in a table and the enforcement engine in one sentence.

**A2 — Major.** No concrete first case and no build order. `#L42-L46`. The claims are one all-or-nothing bet with no smallest end-to-end instance that could falsify any of them first; a walking skeleton (one workflow, one server, a hand-written catalog, a monitor with no compiler) would retire claims 1 and 5 cheaply.

**A3 — Major.** The catalog distribution layer — curated packs, lock with provenance and debt, re-lock diff, contributed packs — is a package ecosystem for maintainers and workflows that do not exist, and none of it is required by "a working envelope from one command". `#L54-L70`. It produces no capability and hosts most of the record's self-contradictions (B2, m1, M16, M17).

**A4 — Major.** The component called the trust root has no validation strategy — no fixtures, no adversarial cases, no acceptance criterion — while the checker the runtime never waits on gets three implementations and a differential corpus. `#L17-L25`. Effort is inverted against risk: the labeler that "must never be permissive" needs a hostile-names corpus the way the verifier needs charts.

**A5 — Major.** Four of five claims are restated as the record's own open questions — claim 1 as Q1/Q2, claim 2 as Q3, claim 3 as Q6, claim 5 as Q5, one nearly verbatim. `#L17-L46` against `#L181-L196`. There is no settled position to approve, only a thesis with reservations; a reader who stops after Claim takes as established what the same document disputes thirty lines later. B2 and B3 are Q1/Q2, B4 is Q3, M2/M3/M20 are Q6.

**A6 — Minor.** Five components to build, and no statement of where their code lives, what layout they form, or which job gates them; the only concrete product decision — a Rust verifier at `#L32` — arrives in a repository whose gate and CI are Node plus `npm ci`. `#L30-L38`. The first product code lands outside the quality gate this same PR ships.

**A7 — Minor.** The status fields are already false: the header says the record has had no independent review and Closing says no EGM pass has run, which this pass contradicts. `#L3-L9`.

## B. Audit of the earlier findings

47 items for a 196-line record with 22 assertions; severities aggregated by maximum are not comparable to each other. After disposition: roughly 33 open items, six Blockers plus A1, one clear headline.

**Already answered or self-disclosed:** M3 (limit stated at `#L146-L149`; close as wording), M7 (no contradiction: `#L68-L70` says a changed schema is a mismatch to deny; missing read path is M6 — merge, keep Major), B3's server-identity half (= Q2 at `#L185-L186`, double counts a disclosure), B4 (claim 2 and Q3 are the same proposition; the finding is A5; demote), M19 (the reviewed diff is a control; real gap is who may approve it), m2 (invariant is stated in logic at `SpecFence.tla#L38-L40`; re-scope to "no plain-English restatement"), m4 (reject), m8 (premise wrong: the shadow pass does run a checker over sampled sessions), m9 (reject), m10 (already in the required ceiling-plus-trigger form), m13 (fold).

**Mis-severitied up:** M11 → Blocker (context sufficiency is the standard's prerequisite check; the adversary is undefined, and that answer decides whether the catalog is the trust root or decoration). M20 → Blocker (the component that turns an untrusted plan into the verified artifact is named only as "watchdog compiler, air-gapped"; if deterministic the plan must be a DSL, if a model then injection reaches the table and claim 1 collapses — this outranks B1). m15 → Major (the diagram is the artifact the user is asked to validate and it omits approval). M10 → the headline it should have been.

**Mis-severitied down:** B1 → Major (the remedy buys a rename; after renaming `#L14` still contradicts `#L126`). B4 → Major (its remedy lists implementation primitives, the wrong altitude; ask for the enforcement primitive class and its owner). B6 → Major (one false bullet, repairable with one config file; style's Blocker is the outlier — four reviewers finding it measures how obvious it is, not how costly). M24 is the more consequential of that pair and sits a severity below. M2 → Minor. M23 → Minor, scoped to the sampling fraction and cap values. M22 → Major for the blast-radius half only.

**Duplicates:** B7 = M25 (retire M25). B2 ⊇ M1, m1, m2 (one vocabulary repair). M5 = M18 = M23 (one caps finding; keep the `#L142` versus `#L152-L153` contradiction, drop M18's signed-policy proposal, which is a design idea and not a defect). M6 ⊇ M7. M11 ⊇ M12. M19 ⊇ m3. M8, M13 and B4's mechanism ⊂ A1.

**Not a defect:** M15 (argues for memoization of an unbuilt system with no measured cost — the premature optimisation the standard forbids; the in-process verifier already avoids per-session checking).

**Correctly graded and unchanged:** B2, B3 (first half), B5, B7, M4, M6, M9, M10, M13, M14, M16, M17, M21, M24, M22 (blast radius), m1 (absorbed), m5, m6, m7, m11, m12, m14.

## C. What the review became distracted by

**C1 — Major.** Aggregating by maximum severity promoted a rename, a missing alternatives section and a missing config file to Blockers while placing the one finding that describes a gate going green on the wrong failure below them.
**C2 — Major.** Of 47 findings, one (B5) asks whether the mechanism should exist; the other 46 improve a mechanism the author invented. In-tree reuse search returns nothing usable, so the reuse question is entirely ecosystem-level and was asked once, against an unnamed strawman: container egress policy, credential brokering, MCP tool annotations used restrictively, OPA/Cedar and framework-level approval gates all exist.
**C3 — Major.** At least six findings restate questions the record already asks; the honest disposition for that group is "already conceded — decide it", which is a question for the author, not more review.
**C4 — Minor.** The review never reconciled itself with the document: the report records fresh-context reviewers and an installed plugin while the record says no independent review has run, and no finding flags the stale status.

**Altitude verdict.** Not at the altitude the standard asks for. Nearly every finding cites one to three adjacent lines; not one cites the record as a whole. Mapped onto the standard's four headings: about 40 "underspecified", 5 "self-contradictory", 2 "alternatives or reuse", 0 "this component should not be built". That is an implementation-readiness review wearing an architecture label. The thickness — three tiers, a lock schema, four names for the caps, a sampled shadow pass, quarantine, seven shortcut registers — has become the subject, while the questions the standard asks (what is this for, what is the simplest thing that delivers it, what already exists, what should we not build) were rated below a naming collision.

**Cost.** 33 open items with "fix" as the disposition on almost all is a rewrite, not a revision, and no plan can be approved or rejected from a list that size. Act first on A1 (what is deployed, and what does the monitor do) and M11 upgraded (who is the adversary). Everything in the catalog and shadow-pass material is downstream of those two answers and should be deferred until they exist.
