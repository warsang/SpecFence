# Stage 8 — Intermediate Zoom Out Review

## Audited additions

| Addition | Standing |
| --- | --- |
| Stage 5: no recipient is named for an escalation | upheld, promoted to Major D3. The repo asks this question of every new capability and answers it in a Closing bullet. |
| Stage 5: `Ledger`'s fate is left to the Evidence section | kept, and folded into D2's disposition: claim 1 now says the verifier's `Ledger` stays where it is and why, rather than leaving a reader to assemble it. |
| Stage 5: claim 5 and the threshold ceiling are one argument made twice | kept, folded into the ceiling entry rather than raised as a separate finding. |
| Stage 6: the worker can be handed a shadowed guardrail's code | upheld, and rated a Blocker. Two stages reached it independently. |
| Stage 6: release leaves the count at the threshold | upheld as S2. |
| Stage 6: the hold line may count itself | upheld, and it is the same finding as D2 from the other direction. |
| Stage 6: "before anything else" is not implementable | upheld as S1. |
| Stage 7 D2: `poisoned()` would count a monitor fault | kept inside D2; the two exclusions are one rule, not two. |

## Reconciliation

Two blockers, three majors, two nits. No finding contradicts another, and none was dropped between stages. Both
blockers are about *what the code would have to say*, not about whether the idea is right, which is the shape a
review of a small slice should have: the mechanism survives and the sentences around it do not.

## Cross-cutting read

This is the second record in this project whose Claim ran ahead of its mechanism. #43 had the same failure in the
other direction — claiming a fold over a list the engine could not build. The pattern is worth naming: a claim
written from the design's intent rather than from an executed test reads stronger than the code under it. Both
times the fix was to move a sentence into the shape the code actually has, and both times the review found it
before the code existed, which is the only reason it is cheap.
