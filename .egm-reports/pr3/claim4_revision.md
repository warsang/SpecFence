# EGM pass over the claim 4 revision

Target: the `### Revision under way: claim 4's no-return rule was rejected` subsection of
`.planning/2026-12-21-specfence-architecture.md`, plus claims 1, 2 and 5 that it leans on.

Trigger: the user answered the four diagram decisions on 2026-12-24 and rejected decision 4 — "nothing flows back"
— sending it to a design revision rather than to a redraw, because an agent loop has to branch on what a tool
returned.

Reviewer: one, this session's context, no reviewer personas, no plugin, no subagent. Not a Goldfish review; the
record says so in the same words. What follows is checkable against the record, which is the point of writing it
down even when the reviewer is not independent.

## What the revision claims, restated

`R1` a tool's declared result type is the only thing that crosses back; `R2` the planner is already untrusted, so a
returned result grants nothing and every plan is compiled and verified from scratch; `R3` a result that reaches a
sink's arguments is a tainted **argument**, and its provenance must reach the approval's call hash and the prompt;
`R4` results are size- and depth-capped, never templated, and an out-of-shape result is `RESULT_INVALID`.

## Findings

**V1 — Blocker, and it is the reason the old sentence existed. `R3` moves the project's central risk from the graph
to the arguments, and nothing in the revision bounds the argument channel.** The verifier's property is
`NoExfilAfterUntrustedRead` over states. With results returning, a legal `read_web -> approval -> send` chart can
carry the injected instruction inside `send.body`. The revision names this correctly and then hands it to issue #19
— but #19 binds approval to a *hash* of the arguments, and a human who cannot read what they are approving approves
the injection. The revision needs one more line than it has: the approval prompt renders the argument values that
came from a result, in the tool's own declared shape, and an argument that derives from a result cannot be approved
without being displayed unelided. Without that, "approval" degrades into a click that authorises whatever arrived.

**V2 — Major, unresolved by the revision. `R1` says the declared result type crosses back, but the catalog is the
thing that declares types, and the catalog's label algebra is still open (issue #25).** A result type is a
declaration by the same server that declares its parameters, so a poisoned server can call its exfiltration payload
a `note` and the planner will treat it as a note. This is not fatal — `R2` means a compromised planner still
produces a verified chart — but it means result types inherit tier-2's permissiveness exactly as labels do, and the
same fix (sink-only tier 2, digest-keyed tier 1) has to apply to them. The revision should say so rather than
leaving types looking more trustworthy than labels.

**V3 — Major, cheap to fix. `R2` says the next plan is verified from scratch, which is true and insufficient.** A
loop of N verified envelopes is N approvals, and the approval count is the friction the record itself names as the
failure mode that gets a gate switched off (claim 5). The revision needs the ceiling registered the way every other
shortcut is: a loop of K turns costs K verifications and up to K approvals, the ceiling is the operator's
tolerance, the trigger is the first workflow that abandons a loop because of it, and the remedy is a bounded batch
approval over a declared turn budget — not a weaker per-call check.

**V4 — Minor, fixed by stating it. `R4` names `RESULT_INVALID`, which is a seventh member of an enum that issue #17
closes at six.** Either the enum grows deliberately, in one place, or the result channel reuses `ARGUMENT_INVALID`.
An enum that grows by sentence is not closed.

**V5 — Minor, accepted. `R4`'s bounds are unquantified.** Same class as the caps (`M23` in the previous pass): the
record says size-capped and depth-capped and names no number. Acceptable here because the numbers belong to the
first implementation and the ceiling is already registered as debt; recorded so it is not mistaken for a decision.

## Verdict

The revision is the right shape and is one paragraph short. `V1` is a Blocker on the revision itself: approve
`R1`, `R2` and `R4` with `V4` fixed, and make `R3` require the approval prompt to display the derived argument
values before an approval is spendable. `V2` is a dependency on #25 rather than a defect in the revision. `V3` is a
ceiling that should be written down before the loop is built, not after the first operator abandons it.

Not verified: nothing was built, so nothing was exercised. No browser walk applies. The revision is a design
paragraph in a record whose only executable artifact is the TLA+ model, and that model does not express arguments,
which is the point of `V1`.
