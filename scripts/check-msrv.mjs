#!/usr/bin/env node
import { readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

const CARGO = 'Cargo.toml';
const WORKFLOW = '.github/workflows/slopbuster.yml';
const FULL_VERSION = /^\d+\.\d+\.\d+$/;

function readCargoMsrv(root) {
  let text;
  try {
    text = readFileSync(join(root, CARGO), 'utf8');
  } catch {
    return { error: `${CARGO} is unreadable, so the declared MSRV cannot be checked` };
  }
  const match = /^\s*rust-version\s*=\s*"([^"]*)"\s*$/m.exec(text);
  if (!match) {
    return { error: `${CARGO} declares no rust-version, so nothing pins the toolchain the crate needs` };
  }
  return { value: match[1] };
}

function readCiToolchain(root) {
  let text;
  try {
    text = readFileSync(join(root, WORKFLOW), 'utf8');
  } catch {
    return { error: `${WORKFLOW} is unreadable, so the toolchain CI installs cannot be checked` };
  }
  const pinned = /^\s*RUST_TOOLCHAIN:\s*['"]?([^'"\s]+)['"]?\s*$/m.exec(text);
  const defaults = /rustup\s+default\s+"?\$\{?RUST_TOOLCHAIN\}?"?/.test(text);
  const installs = /rustup\s+toolchain\s+install\s+"?\$\{?RUST_TOOLCHAIN\}?"?/.test(text);
  const drifts = /\btoolchain:\s*(stable|beta|nightly)\b/.exec(text);
  return {
    value: pinned ? pinned[1] : null,
    defaults,
    installs,
    drift: drifts ? drifts[0] : null,
  };
}

function compare(msrv, ci) {
  const problems = [];
  if (msrv.error) problems.push(msrv.error);
  if (ci.error) problems.push(ci.error);
  if (problems.length > 0) return problems;

  if (!FULL_VERSION.test(msrv.value)) {
    problems.push(
      `Cargo.toml rust-version "${msrv.value}" is not a full major.minor.patch version, and only a full version names a toolchain rustup can install`,
    );
  }
  if (ci.value === null) {
    problems.push(
      `${WORKFLOW} pins no RUST_TOOLCHAIN, so the job follows whatever toolchain the runner image happens to have`,
    );
  } else if (ci.value !== msrv.value) {
    problems.push(
      `Cargo.toml declares rust-version "${msrv.value}" and CI installs "${ci.value}", so the MSRV is tested by neither`,
    );
  }
  if (ci.drift) {
    problems.push(`${WORKFLOW} names "${ci.drift}", which is a moving toolchain rather than the declared MSRV`);
  }
  if (ci.value !== null && !ci.installs) {
    problems.push(`${WORKFLOW} never runs rustup toolchain install "$RUST_TOOLCHAIN", so the pin installs nothing`);
  }
  if (ci.value !== null && !ci.defaults) {
    problems.push(
      `${WORKFLOW} never runs rustup default "$RUST_TOOLCHAIN", so cargo would use the runner's toolchain anyway`,
    );
  }
  return problems;
}

function main(root) {
  const msrv = readCargoMsrv(root);
  const ci = readCiToolchain(root);
  const problems = compare(msrv, ci);
  if (problems.length > 0) {
    for (const problem of problems) console.error(`msrv: ${problem}`);
    console.error(`msrv: ${problems.length} problem(s)`);
    return 1;
  }
  console.log(`msrv: Cargo.toml declares ${msrv.value} and CI installs that same toolchain`);
  return 0;
}

process.exitCode = main(resolve(process.argv[2] ?? process.cwd()));
