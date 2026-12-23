# EGM-Lite diff review — SpecFence PR #1

Target: warsang/SpecFence #1, "Waive the shellcheck adapter on a tree with no shell scripts". Branch `vibe/fix-shellcheck-gate-6152ad`, base `main`.
Scope: the supplied diff, both changed files read at post-change content in `.worktrees/pr1`, plus `slopbuster.baseline.json`, `package.json` and the vendored SlopBuster skill.
Protocol: `egm-lite` Section 4, standalone diff review. One fresh-context Goldfish reviewer; no checklist existed because no task was in progress.

Status: all six findings were addressed in `565f261`. The resolutions and their evidence are at the end of this report.

## Orchestrator corrections and measurements

This machine differs from the author's sandbox, which made both the reviewer's Blocker and the PR's own evidence testable. ShellCheck 0.11.0 **is** installed here (`/c/Users/Someone/scoop/apps/python/current/Scripts/shellcheck`), so the environment where the reported failure occurs could be reproduced.

The reviewer's finding 1 was a Blocker on the ground that `gates.shellcheck.enabled` may not be a real key, the only in-repo precedent for `gates.*` being `weight`/`blocking`. The shipped package refutes this:

- `schema/slopbuster.config.schema.json#L83-L100`: `gates` is "Per-gate overrides, keyed by gate id", with `additionalProperties: false` and permitted keys `enabled` (enum `true`, `false`, `"auto"`), `weight`, `blocking`, `command`, `args`, `timeoutMs`, `root`, `note`.
- `dist/src/core/config.js#L230` validates that key list; `#L233` rejects any other `enabled` value.
- `dist/src/core/engine.js#L149` passes `options.config.gates[adapter.id]` into the gate; `#L154` filters `gates.filter((gate) => gate.enabled)`.

Measured A/B, `slopbuster@0.2.0`, this machine, unfiltered `slopbuster check` (`--gates shellcheck` forces the gate and is not the waiver path):

| Config | shellcheck row | Score | Verdict |
| --- | --- | --- | --- |
| `main` (no override) | `shellcheck FAIL 0.000 1.0 703ms` | 86.1 / 100, floor 90 | FAIL |
| PR #1 (`gates.shellcheck.enabled: false`) | absent from the gate list | — | gate not run |

So the waiver works, and the reported failure is real and reproduced: a failing adapter with `"blocking": false` still counts in the denominator and drags the score to 86.1, which confirms the PR's claim (b) as well. The reviewer's finding 1 is withdrawn in that form. What survives is narrower and is finding 1 below.

The new guard step was also run against the exact line from the diff:

| Tree | Guard result |
| --- | --- |
| empty | pass, prints nothing |
| `probe.sh` | fail, `./probe.sh` |
| `scripts/gate` with `#!/usr/bin/env bash` | **pass** (missed) |
| `x.zsh` | **pass** (missed) |
| `deploy.SH` | **pass** (missed) |
| `packages/x/node_modules/y/dep.sh` | **fail** (false positive) |

ShellCheck with the preset's argv and a real `a.sh` present: `shellcheck --format=gcc --severity=warning '**/*.sh'` exits 2 with `openBinaryFile: invalid argument`. No shell expands the glob, so the argument never resolves.

## Findings

### Major — the PR's recorded evidence still cannot show the fix, because the author's run skipped the gate
`slopbuster.config.json#L17-L20`. The PR states `npx slopbuster check` returns 100.0 locally and reasons the adapter must be skipping because the binary is absent. That run is uninformative in either direction: with `detect: ["bin:shellcheck"]` (`#L183-L185`) and no binary, the adapter skips and the score is 100.0 whether the override is present or not. The mechanism is now verified from a machine that has ShellCheck, but the PR does not carry that evidence and the author could not produce it.
Proposed disposition: accept — the orchestrator measurement above closes the gap; record it in the PR body so the evidence exists in the repository history.

### Major — the guard cannot detect the regression it is named for
`.github/workflows/slopbuster.yml#L32-L38`. "The shellcheck waiver still holds" asserts a property of the file tree; its name asserts a property of the config. Delete the `gates.shellcheck` block, lose support for the key in a SlopBuster bump, or set the adapter's own `enabled` back to `true`, and the step stays green while `npx slopbuster check` (`#L40-L41`) fails again. The one failure mode the change exists to prevent is the one it cannot see.
Proposed disposition: fix — assert the effective gate state (for example `slopbuster` reporting the gate disabled), not the absence of scripts.

### Major — the prescribed undo cannot work, and following it guarantees a red gate
`slopbuster.config.json#L19` tells the next maintainer to re-enable the adapter "in the same change that adds the first .sh or .bash file". Measured: ShellCheck 0.11.0 receives the literal `**/*.sh`, never a path, and exits 2 even when `a.sh` exists in the working directory. So re-enabling the adapter cannot make it pass; the preset's argv has to change as well, which no message says. In that same commit the new guard also fails, because it detects the added script.
Proposed disposition: fix — the note must say what actually restores the adapter (fix the argv or the preset), or the guard and the note should be replaced by a check that the adapter is disabled.

### Major — an unverified mechanism is recorded in the repository as measured fact
`slopbuster.config.json#L19` states "errors in about 19ms, and scores 0.0", while the PR body says shellcheck was not installed and the mechanism was read from a CI log. `#L194` (`blocking: false`) is the alternative the PR rejects, and that rejection rested on the same inference. The repository's rules (`AGENTS.md#L19`; vendored SlopBuster skill `#L163`, "`not run` is an acceptable answer. 'Should work' is not.") forbid presenting an inference as a measurement, and this lands in the file the gate parses. The measurements above show both inferences were correct; the finding is about what the file claims to have observed, and it still claims a millisecond figure nobody measured before this review.
Proposed disposition: fix — attribute the timing and the score to observation, or drop them from the note.

### Minor — the guard misses the class it claims to cover
`.github/workflows/slopbuster.yml#L34`. Measured: an extensionless executable with a shebang, `*.zsh` and `*.SH` all pass the guard. `scripts/gate` with a bash shebang is a common form in this repository, so the waiver's condition can stop holding while the guard reports it holds. No test exists for the guard, against the repo's own pattern of a `scripts/*.mjs` check with a `*.test.mjs` beside it.
Proposed disposition: fix — match a shebang and the other suffixes, and land a test beside it.

### Minor — the guard false-fails on a dependency's shell script
`.github/workflows/slopbuster.yml#L29-L34`. The step runs after `npm ci` and prunes only `./node_modules`. Measured: `packages/x/node_modules/y/dep.sh` fails the gate with a message no maintainer can act on. Latent today because the lock resolves flat.
Proposed disposition: fix — prune `-name node_modules` at any depth, or move the step above `npm ci`.

## Rubric items that do not apply

Thread and state safety: two static files, no shared mutable state, no async boundary. Quoting and exit-code behaviour are otherwise correct: `"$found"` is quoted, `-print -quit` yields the first match, and an unreadable path aborts under the runner's shell rather than passing silently. No `UNVERIFIED` or `ACK` tags in the diff; the contract failure is the unmarked assertion in finding 4.

## Resolution in `565f261`

| Finding | Fix |
| --- | --- |
| The recorded run cannot show the fix | The note attributes its numbers to a ShellCheck 0.11.0 run, and the A/B measurement above is in the PR body. The PR no longer rests an inference on an uninformative run. |
| The guard cannot detect the regression it is named for | `scripts/check-shellcheck-waiver.mjs` asserts `gates.shellcheck.enabled` is still false, so removing or losing the key fails the step. |
| The prescribed undo cannot work | The note and the guard's failure message both say the adapter's `args` must be fixed in the same change, because ShellCheck exits 2 on the literal glob even with a script present. |
| An unverified mechanism recorded as measured fact | The note now says what was measured, with the version and the score, instead of a 19 ms observed-in-CI figure stated as the cause. |
| The guard misses the class it covers | The scan matches `.sh`, `.bash`, `.zsh`, `.ksh` in any case and any file whose first line is a shell shebang. |
| The guard false-fails on a dependency's script | `node_modules` is pruned at any depth, not only at the repository root. |

Evidence: `node --test` reports 19 pass, 0 fail, including 11 cases for the new scan; `node scripts/check-shellcheck-waiver.mjs` passes on this tree and fails on a probe script; `node scripts/check-planning.mjs` exits 0; `slopbuster check --no-adapters` reports 100.0 with 0 findings; and the `slop gate`, `planning record` and `spec model` jobs all pass on this branch.

Follow-up: the first CI run after the fix failed on SB401, which counted the new test's import block and temp-tree fixture as six lines duplicated from `check-planning.test.mjs`, scoring 99.1 against a recorded 100.0. Fixed in `e050bc0` by extracting `scripts/checks-support.mjs` and calling it from the new test, leaving the existing test untouched.
