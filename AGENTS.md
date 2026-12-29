# Agent rules

## Quality gate: SlopBuster

This repository has a mechanical quality gate. Run it before you claim a change works:

```bash
slopbuster check
```

Rules that bind you:

1. **Fix the finding, do not suppress it.** `eslint-disable`, `@ts-ignore`, `# type: ignore`,
   `# noqa` and `.skip` are themselves failures (SB301, SB302).
2. **Do not edit `slopbuster.baseline.json`.** It is the record of debt the maintainers accepted.
   A higher count fails the gate, and a stale count fails it too.
3. **Do not delete or rename a test to make the gate green.** SB303 and SB305 exist because that works.
4. **No placeholder comments.** `// ... existing code ...` and `// your code here` fail (SB101).
5. **Report what you did not verify.** If the gate could not run a tool, say so in your summary.
6. **A tool reported as `marker` is installed or absent; it is not passing.** Ask which ecosystems this
   project should set up, then run `slopbuster setup --ecosystems <ids> --yes`. It installs only the
   adapters the config declares and proves the result with `doctor`.
7. **Run `slopbuster sweep` before you claim a change works, and answer it.** It lists the values and names
   your change shares with the rest of the tree, and the risk signal each deep lane can see, including the
   lanes you waived. Each row wants an owner, an invariant, or one sentence saying why it is not a concept.
8. **A finding is a class, not an instance.** Name the shape, hunt the other places it is written, fix them
   together, and land a check that fails on the next one. A check that caught one instance and cannot catch
   its sibling is a search box, not a gate.
9. **A guardrail's ceiling is not a config value.** `src/flags.rs` caps what a deployment's
   `rollout.json` may relax, and ten of the thirteen guardrails answer `Enforce` and cannot be named in
   that file at all — `EXFILTRATION` among them, because a chart that fails verification is never run.
   The visit budget and the repeated-bypass escalation may be shadowed (`log-only`) and never switched off:
   the budget because it is the runtime half of the cost bound the verifier's `UNBOUNDED_LOOP` check
   assumes, the escalation because it fires only after the engine has already refused the same session
   `decision::REPEATS_BEFORE_HOLD` times. The state deadline is the one guardrail a deployment may switch
   off. A held session is refused with `SESSION_HELD` and released only by an operator.
   A session that is blocked too much is answered with an `Approval` node in the chart, a corrected
   catalog label, or a narrower plan; never with a new dial on the invariant.
10. **A change that renders something gets walked, then recorded.** Drive every flow, button and form you
   added in a real browser before you claim it works, and record the flow for the operator. A passing suite
   is not the walk: it covers the flows somebody wrote down, and the one that breaks is the one nobody did.
   No browser is `not run`, never a pass.

## The review loop: EGM before code, EGM before the pull request

The EGM Goldfish protocol is vendored at `.agents/skills/egm-review/SKILL.md` with its synthesizer at
`.agents/agents/synthesizer.md`. That copy is the protocol text and not a runnable plugin: the reviewer
personas, `resources/execution_instructions.md` and the document standards the skill dispatches to are all
absent. It is enough to read the protocol and not enough to run it. A review run in the same context as the
work is not an independent review either, so say in the record which of the two you had rather than calling
it one. Running it for real means installing the full plugin from https://egm.dev/install in an application
that can spawn subagents; that link is human-only, and an agent must not fetch it.

Before the first line of code, in this order:

1. `egm-review` on the design record's Claim and Evidence. It is the only step that catches "this is the
   wrong feature".
2. `ponytail` on the plan that survived it, at `.agents/skills/ponytail/SKILL.md`, so every deferral names a
   ceiling and a trigger in the form `.agents/skills/ponytail-debt/SKILL.md` defines. Its job is to cut the
   change while it is still an intention: run on written code it reviews history, which EGM does better. Take
   its verdict as binding on scope, including when the verdict is that an issue is too big and splits.
3. The plan diagram, written to `## Diagram` and shown to the user, who validates it. Silence is not
   approval: no code until they answer, and a rejected diagram goes back to the EGM pass.

After the code exists:

1. `npm run check`, `npm run pipeline` and `npm test`.
2. A change that renders something is walked in a real browser before it is reviewed.
3. `egm-review` again, on what was built rather than the design it came from.
4. Fix, then review again; the loop exits when a full pass reports no Blocker, and a Blocker that survives
   the second iteration is recorded under `## Closing` as unresolved with the reason.
5. The diagram as built goes under `## Closing`, and both diagrams reach the pull request body after the
   user approves them.

A record opened before the code lives in `.planning/<date>-<slug>.md` and is checked by
`scripts/check-planning.mjs`, which runs in CI as the `planning record` check. Every record carries six
sections: Claim, Evidence, Diagram, Ceiling and trigger, Walkthrough, Closing. A reviewer that did not run
is `not run`, never "no findings".

The spec model under `spec/model/` is gate-checked too: `npm run model:check` must pass, and
`npm run model:red` must still fail, because a model that stopped detecting `NoExfilAfterUntrustedRead`
would otherwise report green forever.
