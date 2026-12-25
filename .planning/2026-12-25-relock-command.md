# The re-lock command: move the pin, and print what moved

## Claim

`specfence re-lock --packs <file> --lock <file>` prints every tool the pack set adds, removes or relabels
since the committed pin, naming the tier that assigned each label, and writes the new pin only when given
`--write`. Without `--write` it exits non-zero when the pin is stale, so a job that runs it fails rather than
silently letting a stale pin ship.

This is the last acceptance criterion of issue #10 that was not met.

## Evidence

Run by hand against a staged pack set, capturing the exit code each time:

```
$ specfence re-lock --packs packs.json                       # no pin yet
+ fs.read_text 8aa70079… [tier 1 curated] reads=true out=false from curated@1.0.0
+ gmail.send   8aa70079… [tier 1 curated] reads=false out=true from curated@1.0.0
exit=1
$ specfence re-lock --packs packs.json --lock lock.json --write
… wrote lock.json
exit=0
$ specfence re-lock --packs packs.json --lock lock.json
no changes
exit=0
$ specfence re-lock --packs packs.json --lock lock.json      # after clearing one label
~ fs.read_text 8aa70079… [tier 1 curated] reads=true out=false -> reads=true out=true; curated@1.0.0 -> curated@1.0.0
exit=1
```

Seven tests in `tests/relock.rs` pin the behaviour: the first pin lists every tool as added with its tier,
an unchanged pack set produces no rows, a moved label reports both sides, a pack version bump is a change
even when the bits are identical, a departing tool reads as a removal, rows are sorted so two runs print the
same order, and labelling is identical however the packs are ordered.

The pin can only be built one of two ways. `Lock::load` reads a document; `Lock::from_labelled` derives one
from already-labelled tools, so the re-lock path pins what the trusted packs say and a hand-written document
cannot become the pin the runtime trusts. `from_entries` stays crate-private.

## Diagram

validated by: not yet

```mermaid
flowchart LR
  P[packs.json] --> V{try_from_packs}
  V -- duplicate or conflicting key --> X[refuse, exit 2]
  V -- ok --> L[label every descriptor]
  L --> N[Lock::from_labelled]
  O[committed pin] --> D{diff}
  N --> D
  D -- no rows --> Z[print "no changes", exit 0]
  D -- rows --> R[print rows]
  R -- --write --> W[write pin, exit 0]
  R -- no --write --> S[exit 1: the pin is stale]
```

## Ceiling and trigger

The ceiling is that the diff says what moved, not whether it should have. A relabel from one pack version to
another is reported and accepted; nothing here argues that the new label is correct, so the human reading
the diff is still the control.

Trigger: the first re-lock a reviewer approves without reading the tier column, at which point the command
grows a `--explain` that quotes the pack entry behind each row.

A second ceiling: the command reads one pack file. A deployment with several packs merges them itself.

Trigger: the first user who has to concatenate two pack files by hand, at which point `--packs` takes a
directory and the merge is refused when two packs claim one key.

## Walkthrough

The change renders nothing: it is a library module, a binary and a test file. There is no interface to drive
and no flow to record.

## Closing

Not yet run. No independent EGM pass has reviewed this change, and the review available was same-context, so
it is `not run` rather than "no findings".

### Sweep answers (rule 7)

- `reads=` / `out=` — the two label bits as the diff prints them. Owner: `relock::bits`; a test asserts the
  exact substring in the changed row, so renaming one side fails a test rather than silently changing the
  operator-facing format.
- `[tier 1 curated]` / `[tier 3 unrecognised]` — owner: `relock::tier_name`, asserted by the added-tool test
  for both tiers.
- `curated@` — the provenance spelling, owned by `relock::provenance_name` and asserted in the version-bump
  test.
- `+`, `-`, `~` — the three change marks, owned by `relock::Change::render` and asserted for additions and
  removals.
- `specfence` as a binary name — not a concept, it is the crate's own name.
- mutation, fuzz, chaos, dst, model, inventory lanes — the signal is the pack parser and the diff. The pack
  parser is already covered by `catalog`'s tests; the diff is a pure function over two locks with no clock,
  no network and no external dependency, so dst and chaos are not concepts here.
