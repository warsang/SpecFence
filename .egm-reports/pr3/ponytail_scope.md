# Ponytail scope pass — what the first slice is, and what waits

Run after `.egm-reports/pr3/consolidated_review_report.md`, over the same record, before any product code.

**Not the `ponytail` skill.** No ponytail skill, plugin or binary exists in this environment
(`~/.vibe/plugins` is empty, `which ponytail` finds nothing), and the full plugin is a human install. This is the
same pass applied by hand: for every piece of the plan, does it earn its place now, and if not, what ceiling does
the deferral accept and what event ends it. The previous two passes wrote their cuts into issue bodies under
`## Scope, after ponytail`; this one is the whole plan at once, because the EGM pass found the plan has no order.

## The slice: one mediated call, verified, then refused and executed

The record's five claims cannot be retired together. One instance retires four of them and needs no catalog
bootstrap, no compiler model, no shadow pass, no lock ecosystem and no transport:

```
hand-written fixture catalog (a source, a sink, an approval tool)
        |
        v
frozen transition table, parsed strictly, canonical hash          <- #8
        |
        v
graph verifier, in process:                                      <- #11, #12, #13, #14, #15
  every non-terminal reaches a terminal
  no exfil after untrusted read without approval
  caps compiled in, reject on exceed
  one successor per (state, tool)
  linear-time argument guards
        |
        v
monitor: one hash lookup, closed error enum, deny by default     <- #17, #18
        |
        v
audit entry written before the call, chain verified
```

That is #7's single crate with three modules (`spec`, `verifier`, `monitor`), the fixture catalog in a test
directory, and no `compiler` or `catalog` module yet. It retires claim 1 (a plan cannot relabel `read_email`), claim
3 (the verified bytes are the executed bytes), claim 4 (every failure denies with a static code) and the in-process
half of claim 2. Claim 5 — one command, no hand-written labels — is the only claim it does not touch, and it is
also the claim that needs a real MCP server, which is the reason it goes second rather than first.

## Cuts, each with its ceiling and its trigger

| Cut from the first slice | Ceiling accepted | Trigger that ends it |
| --- | --- | --- |
| Catalog bootstrap and the three tiers (#9) — fixture catalog is written by hand | The slice proves the verifier on labels a human chose, not on labels SpecFence derived. A wrong tier is invisible here. | The first real MCP server a user points at `init`, which is also claim 5's first test. |
| Lock file, provenance, schema hashes, re-lock diff (#10) | Nothing is pinned; fixtures are the only catalogs. | The first table that outlives its author's session, which is the moment drift becomes possible. |
| Compiler parse and candidate table (#22, #23) | The slice's tables are test fixtures; nothing untrusted crosses the boundary yet. | The first plan produced by a planner rather than by a fixture. |
| TLA+ rendering, differential corpus, shadow pass (#16, #21) | One implementation of the predicate. A bug the verifier has, the slice has. | The table format frozen by #8 plus one real chart, which is when a second opinion can disagree meaningfully. |
| Worker transport, per-session tokens, credential custody (#20) | The monitor is called in-process by the test harness. Capability deprivation is asserted, not enforced. | The first out-of-process worker, which is the only case where a loopback socket exists to defend. |
| Approval TTL, single use, atomic consumption (#19) | Approval is a graph node the verifier sees; binding it to a call hash comes with the table's canonicalisation, not before it. | The first real approval prompt, where reuse is possible. |
| Quarantine, alarm recipients, sampling rate (#21) | Nothing to alarm about without the shadow pass. | The first shadow disagreement. |

Two things are explicitly **not** cut, because they are the security core and everything else assumes them: the
closed error enum with a deny for every unknown (#17), and the audit entry written before the call (#18).

## Order

1. #8 — the table schema and its canonical hash. Everything else is written against these bytes.
2. #11, #12, #13, #14, #15 — the verifier's five properties, in that order: liveness, exfiltration, caps,
   determinism, guards. Each is a pure function over the table and needs nothing built before it but #8.
3. #17 — the monitor's lookup and error enum.
4. #18 — the audit chain, which is what makes the slice's behaviour inspectable.
5. #9, then #10 — the catalog, once the fixture catalog has shown what a label must be able to say.
6. #22, #23 — the compiler, once the table and verifier have stopped changing shape under it.
7. #16, #21 — the second opinion, once the table is frozen.
8. #20, #19 — the transport and approval binding, once there is an out-of-process worker to defend.

Steps 1 to 4 are the slice. They are also five of the six issues labeled `rust` that are not already claimed,
which is the point: the order and the tracker do not currently agree, and after this pass they do.

## What travels with every step

- `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings` join the gate job in step 1, or the
  Rust tree is the first product code this repository has that its own gate cannot see.
- `rust-version` pinned and asserted equal to CI's toolchain — #7's own acceptance, restated because it is the one
  item in that issue that a later crate layout change silently breaks.
- No `cargo` dependency may reach the network: asserted from `cargo metadata`, not from a grep over `Cargo.toml`.

## What this pass files

Three pieces of work the tracker does not have:

- the slice itself, as an ordering issue that the fourteen blocked issues can point at (Z1);
- the label algebra — the lattice, the join rule for a tool that is both source and sink, and the approval
  mediation the tier-3 default breaks (EGM B2). The catalog issues assume an answer; none states one;
- the deadlock config that makes the record's own evidence bullet reproducible (D1).

## What this pass declines to cut

The record's two Closing questions (Z2) are not scope, they are facts about the deployment. Ponytail cannot
defer them into a ceiling, because every ceiling above is written on top of their answers: "the fixture catalog is
enough" is only true if the adversary cannot write a catalog, and "in-process is enough" is only true if the
worker shares a process with the monitor. They stay on the human, and the slice is buildable without them.
