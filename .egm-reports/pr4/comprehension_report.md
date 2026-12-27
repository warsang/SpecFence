# Stage 6 — Comprehension Test

No document standard applied; this stage tests self-containment.

## Paraphrase 1 (Claim)

The change adds a deployment-owned configuration that says, for each guardrail the engine can fire, whether
a firing guardrail stops the session (Enforce), lets the session continue while recording that it would have
stopped it (LogOnly), or lets it continue without recording the guardrail at all (Off). Each guardrail is
assigned to a class, and the class caps the most relaxed mode it may ever be given: eleven of the thirteen
guardrails are capped at Enforce and may not be named in a relaxation request at all, and two — the state
time limit and the visit budget — may be set to any of the three modes. A configuration document that names a
guardrail the code does not know, a mode word it does not know, a field it does not know, or the same
guardrail twice is refused whole, with one code per reason, before any mode is read. A guardrail the document
does not mention is Enforce, so adding a guardrail later enforces it against an old file rather than leaving
it unset. When several guardrails fire on one decision the strictest mode wins, ordered Enforce above
LogOnly above Off, and the monitor asks that question once per decision. A call admitted because a guardrail
was relaxed produces an audit entry that reads `LOGGED:<code>` instead of `DENIED:<code>`, written before the
effect like every other decision, and the chain check still passes over it.

## Paraphrase 2 (Ceiling and trigger)

Four things are deliberately not built and each carries the event that ends the deferral: the verifier's
guardrails have no dial and their cap is a permanent design position because the only way to honour a relaxed
mode there is to run a table the verifier refused; two dials is a thin layer that will grow a third when the
denials ledger lands; the strictest-wins rule is exercised on a two-element list because the engine returns
the first firing guardrail, so a real decision usually feeds it one; and the document is parsed at process
start with no reload, no per-session override and no percentage rollout.

## Findings

- The paraphrase of the Claim needs the record to retrieve one thing the paraphrase could not supply: which
  thirteen guardrails, by code. The record names them in prose across two citations and never lists them.
- "The strictest mode wins" cannot be observed in the engine as described, only in a unit test, and the
  record says so in the ceiling but not in the claim that asserts it.
- A reader cannot tell where the document lives, who writes it, or whether the crate opens a file, because
  the record mentions parsing and never names an artifact.
- `Off` is described as "continues without recording the guardrail", but the record elsewhere says every
  decision is chained. Whether an `Off` decision still writes an entry is not stated, and the two readings
  give different audit guarantees.
