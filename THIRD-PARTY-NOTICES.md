# Third-party notices

SpecFence vendors four files from outside projects, depends on two npm packages, and compiles twenty-one
Rust crates. Every vendored file is a byte-identical copy of the upstream file at the commit named below,
taken through the pins recorded in `warsang/SlopBuster`'s `vendor/upstreams.json`. They are never edited in
place: re-vendor and note the new commit in the same change.

## Vendored files

| Upstream | Version | Commit | Licence | File in this repository |
| --- | --- | --- | --- | --- |
| [google/elephant-goldfish-model](https://github.com/google/elephant-goldfish-model) | 0.2.0 | `0ea9ff6db731676878ede3385cf99a2e4fdf0c16` | Apache-2.0 | `.agents/skills/egm-review/SKILL.md`, `.agents/agents/synthesizer.md` |
| [specular-org/Specular](https://github.com/specular-org/Specular) | 1.6.0 | `f50bdbb55de6347c697707d2710a2adb7f731d25` | Apache-2.0 | `.agents/skills/specular-findings/references/findings-json-format.md` |
| [warsang/SlopBuster](https://github.com/warsang/SlopBuster) | 0.2.0 | npm `slopbuster@0.2.0` | MIT | `.agents/skills/slopbuster/SKILL.md` |
| [dietrichgebert/ponytail](https://github.com/dietrichgebert/ponytail) | 5.4.0 | `5cc61361772831d090f2f4c37129580d3be692ff` | MIT | `.agents/skills/ponytail/SKILL.md`, `.agents/skills/ponytail-debt/SKILL.md` |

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

## Rust dependencies

The crate depends on three direct crates and resolves twenty-one. Every one is named with its reason in
`scripts/check-dependencies.mjs`, which fails CI when the resolved tree carries a crate nobody read, so
this table and that allowlist describe the same set. Licences below are read from each crate's own
manifest at the version `Cargo.lock` pins.

| Crate | Version | Licence | Why |
| --- | --- | --- | --- |
| `serde` | 1.0.230 | MIT OR Apache-2.0 | table schema derives |
| `serde_json` | 1.0.157 | MIT OR Apache-2.0 | the table schema is JSON |
| `sha2` | 0.10.9 | MIT OR Apache-2.0 | the table hash |

The other eighteen arrive with those three: `serde_core`, `serde_derive`, `itoa`, `memchr` (Unlicense OR
MIT), `zmij` (MIT), `proc-macro2`, `quote`, `syn`, `unicode-ident` ((MIT OR Apache-2.0) AND Unicode-3.0),
`digest`, `block-buffer`, `crypto-common`, `generic-array` (MIT), `typenum`, `cfg-if`, `cpufeatures`,
`libc` and `version_check`. None of them opens a socket, and the allowlist is what keeps that true: a
denylist of forbidden crate names would pass anything nobody thought to write down.

## The ponytail convention

`ponytail` is vendored as two skills, because the review loop needs both halves: the smallest-change rule
that runs on a plan before any code exists, and the debt convention that keeps a deliberate shortcut from
becoming a silent one.

`ponytail-debt` ships with sha256 `b5ec2762f6ba8c4af9ea7173aa6c9f91b88655a25e43f9de0264f6ce8722b25f`,
the same hash SlopBuster records for that file at the same commit, so the two vendors agree byte for byte.

The `shortcut: <ceiling>, <trigger>` marker that `## Ceiling and trigger` follows comes from this upstream.
Its own `no-trigger` rule applies here too: a marker naming no trigger, or naming the word "later", is the
debt that rots, and `scripts/check-planning.mjs` rejects it for that reason.
