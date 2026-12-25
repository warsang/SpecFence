# The order this backlog is built in

Read this before you pick an issue. It is the answer to #24: the order the fourteen issues behind #8 were
built in, what each step retired, and what is still deferred with the ceiling it accepted and the event that
ends it. It does not replace the issues; it says which one is next and why.

The order comes from the scope pass in `.egm-reports/pr3/ponytail_scope.md`, run after the third EGM pass on
the architecture record. That pass found the plan had no order, so every issue looked equally ready and none
of them was.

## The slice: one mediated call, verified, then refused and executed

The record's five claims cannot be retired together, so the first slice was the smallest set that retires
four of them and needs no catalog bootstrap, no compiler, no shadow pass, no transport:

```
hand-written fixture catalog (a source, a sink, an approval tool)
        |
        v
frozen transition table, parsed strictly, canonical hash            #8, #7
        |
        v
graph verifier, in process                                          #11, #12, #13, #14, #15
        |
        v
monitor: one hash lookup, closed error enum, deny by default         #17
        |
        v
audit entry written before the call, chain verified                 #18
```

That is one crate with three modules at the time — `spec`, `verifier`, `monitor` — a fixture catalog in a
test directory, and no `compiler` or `catalog` module yet. It retired claim 1 (a plan cannot relabel
`read_email`), claim 3 (the verified bytes are the executed bytes), claim 4 (every failure denies with a
static code) and the in-process half of claim 2. Claim 5 — one command, no hand-written labels — is the only
claim it does not touch, and it is also the one that needs a real MCP server, which is why the catalog went
second rather than first.

## The order, and where each step landed

| Step | Issues | What the step retired | Where it landed |
| --- | --- | --- | --- |
| 1 | #7, #8 | The table schema and its canonical hash: everything after this is written against these bytes | `src/spec.rs`, `src/canonical.rs`, `src/lock.rs` |
| 2 | #11 | Liveness: every non-terminal state reaches a terminal one | `src/verifier.rs` |
| 3 | #12 | Exfiltration: no path from a read of untrusted bytes to a sink without approval | `src/verifier.rs` |
| 4 | #13 | The meta-policy caps, compiled in rather than read from the document | `src/verifier.rs` |
| 5 | #14 | One successor per state and tool pair | `src/verifier.rs` |
| 6 | #15 | Linear-time argument guards as the sanitiser that stands in for an approval | `src/verifier/pattern.rs` |
| 7 | #17 | The monitor's one hash lookup and its closed, fail-closed error enum | `src/monitor.rs`, `src/monitor/table.rs` |
| 8 | #18 | The audit entry written before the call, and the chain that makes it inspectable | `src/monitor/audit.rs` |
| 9 | #9 | The catalog: two capability bits per tool, resolved from curated packs | `src/catalog.rs` |
| 10 | #10 | The pin: what a table was compiled against, and the re-lock command that shows drift | `src/lock.rs`, `src/relock.rs` |
| 11 | #22, #23 | The compiler: an untrusted plan bounded, then joined to the pin | `src/compiler.rs`, `src/compiler/scan.rs`, `src/compiler/table.rs` |
| 12 | #16 | The second opinion: the frozen table rendered to TLA+ and checked against a corpus | `src/render.rs`, `spec/model/corpus/` |
| 13 | #21 | The shadow pass: sampled re-verification, where a disagreement is an alarm and not a latency | `src/shadow.rs` |
| 14 | #20 | The worker deprived: loopback transport, per-session tokens, the monitor holding the keys | `src/monitor/wire.rs`, `src/monitor/session.rs` |
| 15 | #19 | Approval bound to the exact call, single use, with a TTL | `src/monitor/approval.rs` |
| 16 | #25 | The label algebra written down as a type and a function, so the verifier and the monitor quote one rule | `.planning/2026-12-25-label-algebra.md`, `src/spec.rs`, `src/catalog.rs` |

Two steps moved ahead of the order above, and the reason is recorded rather than hidden: #21 landed before
#16, because the half of a shadow pass that decides what a disagreement does is independent of the renderer
that produces one, and the renderer's absence is named as its ceiling; and #25 landed last among the code
steps, because its answer only had to be true once both the verifier and the monitor existed to quote it.

Nothing in the order above is a schedule. Each step is a pure function over the bytes the previous step froze,
which is why they could be built and reviewed one at a time.

## Deferrals, each with its ceiling and the event that ends it

The scope pass cut these from the first slice. Every one of them has since landed, and the ceiling it accepted
is recorded so that the first deployment knows what the old code could not see.

| Cut from the first slice | Ceiling the slice accepted | Trigger that ended the deferral |
| --- | --- | --- |
| Catalog bootstrap and the three tiers (#9) | The slice proves the verifier on labels a human chose, not on labels SpecFence derived; a wrong tier is invisible | The first real MCP server a user points at `init`, which is also claim 5's first test |
| Lock file, provenance, schema hashes, re-lock diff (#10) | Nothing is pinned; fixtures are the only catalogs | The first table that outlives its author's session, which is when drift becomes possible |
| Compiler parse and candidate table (#22, #23) | The tables are fixtures; nothing untrusted crosses the boundary | The first plan produced by a planner rather than by a fixture |
| TLA+ rendering, differential corpus, shadow pass (#16, #21) | One implementation of the predicate: a bug the verifier has, the slice has | The table format frozen by #8 plus one real chart, which is when a second opinion can disagree meaningfully |
| Worker transport, per-session tokens, credential custody (#20) | The monitor is called in-process; capability deprivation is asserted, not enforced | The first out-of-process worker, the only case where a loopback socket exists to defend |
| Approval TTL, single use, atomic consumption (#19) | Approval is a graph node the verifier sees; binding it to a call hash comes with the table's canonicalisation | The first real approval prompt, where reuse is possible |
| Quarantine, alarm recipients, sampling rate (#21) | Nothing to alarm about without a shadow pass | The first shadow disagreement |

Two things were never cut, because they are the security core everything else assumes: the closed error enum
with a deny for every unknown (#17), and the audit entry written before the call (#18).

## The crate layout agrees with the order

`src/lib.rs` declares the modules in the order they were built, and each one is still here:

```
spec        step 1    the frozen table, its schema and its hash
catalog     step 9    the two capability bits, and the packs that claim them
lock        steps 1, 10   what a table was compiled against
relock      step 10   the command that shows drift
verifier    steps 2-6    the five properties, and the guard matcher
monitor     steps 7-8, 14-15   lookup, audit chain, approval binding, transport
compiler    step 11   the plan bounded, then joined to the pin
render      step 12   the table as TLA+, and the corpus that checks it
shadow      step 13   sampled re-verification
```

`src/catalog.rs` and `src/compiler.rs` did not exist when the slice was built, which is the acceptance #24
asked for: the layout and this order agree, because the layout is the order.

## Nothing here waits on the architecture record's two open decisions

The record's `## Closing` lists two questions it cannot answer itself — what is deployed and what the monitor
does, and who the adversary is. The order above was written so that no step needs either answer:

- Every step is a pure function over a document: the table, the pin, the plan, the corpus. None of them reads a
  policy, a deployment shape or a threat model; the caps, the tiers and the sample rate are compiled in, which
  is the property that makes the deployment question a later one.
- The adversary question decides whether the catalog is the trust root or decoration, and every step takes the
  restrictive answer — a tool the pin does not name is refused, a call that both reads and sends is denied, an
  unrecognised tool gets both bits set. If the adversary turns out to be weaker, those refusals cost an approval
  prompt; if stronger, they already hold.
- The one thing that cannot be settled without the decisions is a *default*: which packs to install, what an
  operator is shown when a session is held. That is `init`, which no issue in this order is.
