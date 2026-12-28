# Stage 7 — Critic Review (design, structural, style)

## egm-design (feature-spec-standard)

**D1 🔴 The Claim promises a combined verdict the engine cannot produce.** Claim 5 states that a call is
admitted "only when every guardrail that fired admits it", and cites `Monitor::decide` asking the question
once. Read against the code, `Monitor::resolve` (`src/monitor.rs:439-455`) and `Monitor::decide`
(`src/monitor.rs:418-421`) each `return Err(...)` on the first guardrail that fires, so a decision carries at
most one. The sentence describes a fold over a set the engine never builds, and the record's own ceiling
shortcut 3 admits it. A claim a test cannot exercise is the shape this project rejects elsewhere (`## Claim`
opens with "each falsifiable by a test that lands with this change"). *Citation:* record `## Claim` claim 5;
`src/monitor.rs:421`.

**D2 🔴 The layer does not answer the complaint that motivated it.** Claim 2 refuses a mode above a
guardrail's ceiling for eleven of thirteen guardrails. The complaint a deployment actually has — "we are
blocked too much" — is mostly about the structural verifier guardrails, which are exactly the locked ones.
The record's refusal is correct on the merits and is not argued where the reader meets it; the argument sits
in `## Ceiling and trigger` and the answer (approval node, catalog label, narrower plan) is not stated
anywhere. Left as written, the maintainer reads a headline they did not ask for. *Citation:* record front
matter (`subject`), `## Claim` claim 2, `## Ceiling and trigger` first shortcut.

**D3 🟡 `STATE_TIMEOUT` is filed as a cost dial without the argument.** It is a confinement-adjacent answer:
it stops a state standing forever. Admitting the call past the TTL means the table keeps authority over
*what* may happen and loses authority over *when*. The record asserts the class and does not argue it.
*Citation:* `## Claim` claim 1 class table, `src/monitor/deny.rs:22-26`.

## egm-structural (feature-spec-standard)

**S1 🟡 `Guardrail::code()` can drift from the constants it quotes.** Claim 1 says the vocabulary is "quoted
rather than respelled", but the strings live in `src/verifier.rs:74-83` and `src/monitor/deny.rs:55-63` and are
imported nowhere by the new type. Nothing in the acceptance list compares them. *Citation:* `## Claim` claim 1.

**S2 🟡 No artifact is named.** Claim 4 speaks of "the whole document" and never says whether the crate opens
a file, what the file is called, or who writes it. `src/shadow.rs` sets the precedent that the crate holds no
path and no field a reader can set, and this record does not say whether it follows it. *Citation:* `##
Claim` claim 4; `## Walkthrough` ("three source files").

**S3 🟡 The `Off` mode's audit behaviour is unspecified.** Claim 6 covers `LogOnly`. The comprehension pass
found the same hole from the reader's side: if `Off` writes no entry, a deployment running with a dial off has
a decision in the chain that does not name what was skipped, and if it writes one, `Off` and `LogOnly` differ
only in a word. *Citation:* `## Claim` claim 6.

## egm-style

**Y1 🟢 The thirteen guardrails are never listed.** They appear as two citations. The record is otherwise
explicit, and a list is one table.

**Y2 🟢 `Mode::Off` may read as "the guardrail does not exist".** It means the session does not stop. One
sentence, or a rename to `Advisory`, would settle it.

## What the critic did not find

No false compromise, no unbounded scope, no claim that depends on a numbered issue which does not exist. The
ceiling entries each carry a trigger that names an event rather than a date, and each trigger is plausible
against the backlog order in `docs/backlog-order.md`.
