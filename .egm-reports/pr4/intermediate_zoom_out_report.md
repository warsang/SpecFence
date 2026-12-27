# Stage 8 — Intermediate Zoom Out Review

Audits the additions in `zoom_out_report.md` and `critic_report.md` against the full record.

## Audited additions

| Addition | Standing |
| --- | --- |
| Stage 5: the framing/surface mismatch is the first thing a reader meets | upheld, and it is the same finding as critic D2. One finding, two lenses, both verified against `## Claim` claim 2. |
| Stage 5: the paper allows `OFF` per cell and this design refuses it | kept as a documentation gap, folded into D2's action rather than a separate finding. A reader who knows the paper needs the divergence named. |
| Stage 6: the record never lists the thirteen codes | kept, downgraded to style Y1. It is a table, not a design fault. |
| Stage 6: `Off`'s audit guarantee is unstated | kept, and promoted to structural S3. Two independent stages reached it, which is evidence it is real rather than a reading artefact. |
| Stage 6: no artifact named | kept as S2. |
| Stage 7 D1: claim 5 describes a fold the engine never builds | kept as a Blocker. Verified in `src/monitor.rs:421` and `:441`. |
| Stage 7 D3: `STATE_TIMEOUT`'s class is asserted, not argued | kept as Major. |

## Reconciliation

Two blockers, four majors, two nits. No finding in this pass contradicts another, and no finding was dropped
between stages. The blockers are both about what the Claim promises rather than about the mechanism, which is
the outcome a design review should have on a slice this small: the module is right and its description is
ahead of it.

## Cross-cutting read

The record's strongest property is that its refusals are structural rather than advisory: absence of a
guardrail is Enforce, a bad document loads nothing, and a locked guardrail cannot be named at all. Its weakest
property is the same one the EGM pass on the architecture record found in claim 1 there — a sentence that
reads stronger than what the code under it does. Both fixes are edits to the Claim, not to the plan.
