#!/usr/bin/env node
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

// Every crate the resolved dependency tree is allowed to contain, with the reason it is there.
//
// This is an allowlist rather than a list of forbidden crate names. A denylist only fails on the names
// somebody thought of, so a crate that reaches the network under a name nobody wrote down passes: rustls,
// native-tls, openssl, tonic, tungstenite and minreq are all absent from any short list of "networking
// crates" and present here as a failure. The claim this check supports is "no unreviewed crate", not "no
// reachable socket": a new dependency has to be read and named here before it ships.
const ALLOWED = new Map([
  ['specfence', 'this crate'],
  ['serde', 'table schema derives'],
  ['serde_core', 'serde internals'],
  ['serde_derive', 'the derive macros serde compiles'],
  ['serde_json', 'the table schema is JSON'],
  ['itoa', 'integer formatting inside serde_json'],
  ['memchr', 'byte search inside serde_json'],
  ['zmij', 'float formatting inside serde_json'],
  ['proc-macro2', 'a dependency of every derive macro'],
  ['quote', 'a dependency of every derive macro'],
  ['syn', 'a dependency of every derive macro'],
  ['unicode-ident', 'identifier validation inside syn'],
  ['sha2', 'the table hash'],
  ['digest', 'the hash API sha2 implements'],
  ['block-buffer', 'block sizes inside digest'],
  ['crypto-common', 'shared types inside digest'],
  ['generic-array', 'fixed-size arrays inside digest'],
  ['typenum', 'length types inside generic-array'],
  ['cfg-if', 'conditional compilation inside sha2'],
  ['cpufeatures', 'CPU feature detection inside sha2'],
  ['libc', 'cpufeatures on unix targets'],
  ['version_check', 'rustc version detection inside generic-array'],
]);

const WORKSPACE = 'specfence';

function fail(problems) {
  for (const problem of problems) console.error(`dependencies: ${problem}`);
  console.error(`dependencies: ${problems.length} problem(s)`);
  return 1;
}

function readMetadata(root, captured) {
  if (captured) {
    try {
      return { metadata: JSON.parse(readFileSync(captured, 'utf8')) };
    } catch (error) {
      return { error: `${captured} is not readable JSON: ${error.message}` };
    }
  }
  const result = spawnSync('cargo', ['metadata', '--format-version', '1', '--locked'], {
    cwd: root,
    encoding: 'utf8',
    maxBuffer: 64 * 1024 * 1024,
  });
  if (result.error) {
    return { error: `cargo metadata could not run: ${result.error.message}` };
  }
  if (result.status !== 0) {
    const tail = (result.stderr ?? '').trim().split(/\r?\n/).slice(-3).join(' ');
    return { error: `cargo metadata exited ${result.status}: ${tail}` };
  }
  try {
    return { metadata: JSON.parse(result.stdout) };
  } catch (error) {
    return { error: `cargo metadata did not print JSON: ${error.message}` };
  }
}

// The resolved set, not the declared one: each package also carries the dependencies it declares, so
// reading anything but `packages` matches a crate that is never built, such as syn's optional reqwest.
function resolvedNames(metadata) {
  const packages = metadata && Array.isArray(metadata.packages) ? metadata.packages : [];
  const names = packages.map((entry) => (entry && typeof entry.name === 'string' ? entry.name : null));
  return [...new Set(names.filter((name) => name !== null))].sort();
}

function review(names) {
  const problems = [];
  for (const name of names) {
    if (!ALLOWED.has(name)) {
      problems.push(
        `the resolved tree carries ${name}, which no one reviewed: read it, then name it and its reason in scripts/check-dependencies.mjs, or remove it`,
      );
    }
  }
  for (const name of ALLOWED.keys()) {
    if (!names.includes(name)) {
      problems.push(`${name} is on the allowlist but no longer in the tree, so the list no longer describes it`);
    }
  }
  if (!names.includes(WORKSPACE)) {
    problems.push(`the resolved tree does not contain ${WORKSPACE}, so this is not this workspace's tree`);
  }
  return problems;
}

function parseArguments(argv) {
  let root = '.';
  let captured = null;
  let missingPath = false;
  for (let index = 0; index < argv.length; index += 1) {
    const argument = argv[index];
    if (argument === '--metadata') {
      captured = argv[index + 1] ?? null;
      missingPath = captured === null;
      index += 1;
    } else if (!argument.startsWith('--')) {
      root = argument;
    }
  }
  return { root, captured, missingPath };
}

function main(argv) {
  const { root, captured, missingPath } = parseArguments(argv);
  if (missingPath) {
    return fail(['--metadata was given no path, so there is no captured tree to read']);
  }
  const { metadata, error } = readMetadata(resolve(root), captured);
  if (error) {
    return fail([`${error}, so this check cannot report a pass`]);
  }
  const names = resolvedNames(metadata);
  if (names.length === 0) {
    return fail(['the resolved tree is empty, so this check cannot report a pass']);
  }
  const problems = review(names);
  if (problems.length > 0) {
    return fail(problems);
  }
  console.log(`dependencies: ${names.length} resolved packages, every one on the reviewed allowlist`);
  return 0;
}

process.exitCode = main(process.argv.slice(2));
