# Third-party notices

SpecFence vendors four files from outside projects and depends on two npm packages. Every vendored file
is a byte-identical copy of the upstream file at the commit named below, taken through the pins recorded
in `warsang/SlopBuster`'s `vendor/upstreams.json`. They are never edited in place: re-vendor and note the
new commit in the same change.

## Vendored files

| Upstream | Version | Commit | Licence | File in this repository |
| --- | --- | --- | --- | --- |
| [google/elephant-goldfish-model](https://github.com/google/elephant-goldfish-model) | 0.2.0 | `0ea9ff6db731676878ede3385cf99a2e4fdf0c16` | Apache-2.0 | `.agents/skills/egm-review/SKILL.md`, `.agents/agents/synthesizer.md` |
| [specular-org/Specular](https://github.com/specular-org/Specular) | 1.6.0 | `f50bdbb55de6347c697707d2710a2adb7f731d25` | Apache-2.0 | `.agents/skills/specular-findings/references/findings-json-format.md` |
| [warsang/SlopBuster](https://github.com/warsang/SlopBuster) | 0.2.0 | npm `slopbuster@0.2.0` | MIT | `.agents/skills/slopbuster/SKILL.md` |

Each vendored file is consumed as an agent skill or as an artifact format. None of them is executed as
code, and none of them is a dependency of the Rust crates.

The elephant-goldfish-model copy is the review protocol and its synthesizer, not the whole plugin. A review
run in the same context as the work is therefore not an independent review, and the record says so rather
than claiming one. The plugin for a separate reviewer is at https://egm.dev/install.

The Specular copy is its findings format, so the `specular-findings` adapter can read
`spec/findings.json`. It is not the upstream tool: Specular needs a repository checkout, Java, TLC and an
agent CLI, so the claim here is that a finding lands in the shape the adapter parses, not that the upstream
model checker ran.

## npm dependencies

| Package | Version | Licence | Why |
| --- | --- | --- | --- |
| `slopbuster` | 0.2.0 | MIT | the quality gate, its pipeline report and its rules |
| `everystate` | 0.4.13 | MIT | the TLA+ model checker behind `npm run model:check` |

Both are pinned to exact versions with no range, because a gate whose engine moves under it is a gate that
changes its mind between two runs. `everystate` ships a prebuilt binary and needs no JVM; it is checked at
`npm run model:check` and is never part of the runtime monitor.

## The ponytail convention

`ponytail` (MIT, `5cc61361772831d090f2f4c37129580d3be692ff`) contributes the
`shortcut: <ceiling>, <trigger>` marker convention that `## Ceiling and trigger` follows. No file from it is
vendored here.
