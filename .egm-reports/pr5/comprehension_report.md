# Stage 6 — Comprehension Test

## Paraphrase 1 (Claim)

The monitor starts counting refusals, per session and per reason. A refusal is counted in the same step that writes
`DENIED:` into the audit chain, so the count and the chain cannot drift. When one session is refused for the same
reason three times, the monitor holds that session, and says it held it, once — further refusals do not produce
further holds. A held session's next call is refused with a new code, `SESSION_HELD`, before the monitor reads
which state or tool the call named, so a held session learns nothing about the table by trying different calls.
The hold can be lifted, and lifting it reports whether it lifted anything; releasing one session leaves the others
held. Because the escalation is itself a guardrail in the rollout document, a deployment may set it to `log-only`,
in which case the crossing is written to the chain as `LOGGED:SESSION_HELD` and nobody is held, and a deployment
may not switch it off. Finally the decision path stops returning the first check that fails and instead collects
its firings, asks the rollout document once, and denies with the stricter answer.

## Paraphrase 2 (Ceiling and trigger)

Five things are deliberately not built. There is no separate breaker object: the hold is a set on the ledger, so a
second reason to hold anything would have no place to record why. The threshold is one unmeasured number with no
per-guardrail setting. The counts and the holds are in memory, so a restart silently forgets them. Only enforced
denials are counted, so a deployment measuring a shadowed guardrail cannot escalate on it. And the decision
collects at most three firings, because only three checks can be evaluated before the row lookup.

## Findings

- The paraphrase cannot say which code a worker receives when two guardrails fire and they disagree about the
  mode. The record says "the first one in the declared order", which is a statement about order and not about
  whether the guardrail that supplies the code was enforced or merely shadowed.
- The paraphrase cannot say what a release does to the count. After a release the count is still at the
  threshold, so the next refusal holds the session again immediately; whether that is intended is not stated.
- A reader cannot tell whether the hold line itself is counted as a refusal, and the text invites the reading
  that it is, since the hold line is written with a `DENIED:` code.
- "Refused before anything else" is stated as a property of the monitor, and it cannot be true in that form: the
  monitor cannot know which session is held until it has read the token. What the claim wants is "before the
  state and the tool are read", which is a weaker and true statement.
