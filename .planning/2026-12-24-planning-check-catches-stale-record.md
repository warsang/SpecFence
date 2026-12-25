# The planning check must fail a record that denies code which exists

## Claim

`scripts/check-planning.mjs` fails any planning record that says no code exists while `src/` holds Rust
sources. A record can therefore no longer keep the `planning record` check green by describing a tree that
is not the tree the check is running in.

## Evidence

- On `origin/main` (06032d2) there is no `src/`, so the record's claims are true today and the checker
  exits 0. That is correct behaviour, not the bug.
- The bug is what happens next: `no code exists` was one of the `OPEN_MARKERS`, so the record marked
  itself permanently open and the closed-record rules never applied to it. Four independent reviews of
  PRs #27, #28 and #30 found the same vacuous green.
- Measured after the change, with `src/lib.rs` present: a record claiming `No code exists.` exits 1 with
  `while src/ holds 1 Rust source file(s) (lib.rs)`. Same for `The Rust crates are not written.`
- Measured without `src/`: an open record that makes no such claim still exits 0, so the guard does not
  punish honest work in progress.
- Gate idempotence, measured: before, a second `slopbuster check` in one working copy scored 98.6 and
  failed SB601 on `.desloppify/state-javascript.json.bak`. After clearing that scratch before the scan,
  three consecutive `npm run check` runs each report 100.0 / PASS.
- `.gitignore` does not fix the SB601 row. Measured with a file and a directory both confirmed ignored by
  `git check-ignore`: SB601 reported both. Only the state reset closes it.

## Diagram

validated by: not yet

```mermaid
flowchart LR
  A[record text] --> C{claims no code?}
  B[src/**/*.rs] --> D{code exists?}
  C -- yes --> E{both true?}
  D -- yes --> E
  E -- yes --> F[fail: record denies code]
  E -- no --> G[no finding]
  C -- no --> G
```

## Ceiling and trigger

The ceiling is a fixed phrase list: `no code exists`, `no code written`, `crates are not written`. A record
that denies the code in different words still passes, because the check matches text rather than meaning.

Trigger: the first record found denying code in vocabulary this list does not carry, at which point that
phrase joins `NO_CODE_MARKERS` with a test in `scripts/check-planning.test.mjs`.

A second ceiling: clearing `.desloppify` before the scan treats the symptom, not the cause. SB601 should
consult `.gitignore`, and its own `explain SB601` text tells maintainers to use `.gitignore`, which it then
ignores. Trigger: a SlopBuster release whose SB601 honours `.gitignore` lets `clean-tool-state.mjs` be
deleted.

## Walkthrough

The change renders nothing: it edits two checkers, one test file, `package.json` scripts and `.gitignore`.
There is no interface to drive, so no browser walk applies. Driven: not applicable. Recorded: not applicable.

## Closing

Not yet run. The EGM pass over this record is pending, and no independent review has been commissioned, so
neither the review loop nor the independence question has an answer yet.

Sweep answers (rule 7), lanes in this tree:

- mutation — owner: the checker tests. Both new guards are asserted by exit code, so a wrong branch fails a
  test rather than passing quietly.
- fuzz — not a concept here. The checkers parse repository-controlled markdown, not untrusted input.
  Trigger to revisit: any checker that parses input from outside the repository.
- model — not a concept here. No durable lifecycle; the unit is a pure function over a document.
- dst — not a concept here. No clock, scheduler or network is consulted.
- chaos — not a concept here. No external dependency is assumed present.
- inventory — owner: the checker tests. The closed sets (`SECTIONS`, `PROTOCOLS`, `NO_CODE_MARKERS`) each
  have a test that fails when a member is removed.
