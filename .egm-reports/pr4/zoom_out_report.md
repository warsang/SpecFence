# Stage 5 — Initial Zoom Out Review

Target: `.planning/2026-12-27-guardrail-rollout-modes.md`. FeatureRange 1..End; there is no
`## Implementation Plan`, `## Work Breakdown` or `## Implementation Steps` heading, so DetailedRange is N/A and
stage 9 was not entered: the record is a design document, not an implementation plan.

## Problem framing

The problem is stated as "a deployment should be able to relax or enforce a guardrail without editing code",
and the motivation given is a deployment that blocks too much. The record's own answer then locks eleven of
thirteen guardrails and hands the reader two dials, which are state TTL and visit budget. Set against the
stated problem that is a partial answer, and the mismatch is the first thing a reader meets: claim 2 opens by
saying the dial relaxes two guardrails, after front matter promising relief from over-blocking.

The strongest part of the framing is the argument that some guardrails are not tunable at all, and that a
chart which fails verification has no meaningful `log-only` mode because honouring it means running an
unverified table. That argument is sound and it is the reason the layer is worth having; it belongs in the
Claim rather than in the second paragraph of the ceiling.

## Where the design could be stronger

- **No false compromise detected.** The class table is monotone and the default is strict, so the usual
  flag-system failure (a permissive default nobody notices) is structurally excluded.
- The paper this came from allows `OFF` per threat cell, including for exfiltration. This design refuses that
  and says why. That is a deliberate divergence and it should be named as one in the record, because a reader
  who knows the paper will look for it.
- Nothing answers the actual over-blocking complaint. The honest answers exist in this codebase — the
  `Approval` node, a corrected catalog label, a narrower plan — but the record leaves them to the ceiling.
  A deployment that is blocked too much by `EXFILTRATION` reads claim 2, finds a refusal, and stops reading.

## Scope

One module, two call sites, two test files, one sentence in `AGENTS.md`. The scope is smaller than the
front matter implies and that is correct for a first slice; the mismatch is in the promise, not the plan.
