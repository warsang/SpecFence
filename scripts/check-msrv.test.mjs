import test from 'node:test';
import assert from 'node:assert/strict';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { readFileSync } from 'node:fs';
import { tempTree, removeTree, runScript, scriptPath } from './checks-support.mjs';

const CHECKER = scriptPath('check-msrv.mjs');
const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..');

const cargo = (version) => `[package]\nname = "specfence"\nversion = "0.1.0"\nrust-version = "${version}"\n`;

const workflow = ({ toolchain = '1.88.0', install = true, defaults = true, drift = '' } = {}) => {
  const pin = toolchain === null ? '' : `      RUST_TOOLCHAIN: '${toolchain}'\n`;
  const lines = ['jobs:', '  rust:', '    runs-on: ubuntu-latest'];
  if (pin) {
    lines.push('    env:', pin.trimEnd());
  }
  lines.push('    steps:', '      - run: |');
  lines.push('          set -euo pipefail');
  if (install) lines.push('          rustup toolchain install "$RUST_TOOLCHAIN" --profile minimal');
  if (defaults) lines.push('          rustup default "$RUST_TOOLCHAIN"');
  if (drift) lines.push(`          ${drift}`);
  return `${lines.join('\n')}\n`;
};

function run(files) {
  const root = tempTree(files, 'specfence-msrv-');
  try {
    return runScript(CHECKER, [root]);
  } finally {
    removeTree(root);
  }
}

test('the crate and CI agreeing on one toolchain passes', () => {
  const { code, output } = run({
    'Cargo.toml': cargo('1.88.0'),
    '.github/workflows/slopbuster.yml': workflow(),
  });
  assert.equal(code, 0, output);
  assert.match(output, /declares 1\.88\.0 and CI installs that same toolchain/);
});

test('a different toolchain in CI fails and names both versions', () => {
  const { code, output } = run({
    'Cargo.toml': cargo('1.88.0'),
    '.github/workflows/slopbuster.yml': workflow({ toolchain: '1.96.0' }),
  });
  assert.equal(code, 1, output);
  assert.match(output, /declares rust-version "1\.88\.0" and CI installs "1\.96\.0"/);
});

test('a version that is not a full release fails', () => {
  const { code, output } = run({
    'Cargo.toml': cargo('1.100'),
    '.github/workflows/slopbuster.yml': workflow({ toolchain: '1.100' }),
  });
  assert.equal(code, 1, output);
  assert.match(output, /rust-version "1\.100" is not a full major\.minor\.patch version/);
});

test('a missing rust-version fails instead of passing silently', () => {
  const { code, output } = run({
    'Cargo.toml': '[package]\nname = "specfence"\n',
    '.github/workflows/slopbuster.yml': workflow(),
  });
  assert.equal(code, 1, output);
  assert.match(output, /declares no rust-version/);
});

test('a workflow with no toolchain pin fails', () => {
  const { code, output } = run({
    'Cargo.toml': cargo('1.88.0'),
    '.github/workflows/slopbuster.yml': workflow({ toolchain: null }),
  });
  assert.equal(code, 1, output);
  assert.match(output, /pins no RUST_TOOLCHAIN/);
});

test('a pin that is never installed fails', () => {
  const { code, output } = run({
    'Cargo.toml': cargo('1.88.0'),
    '.github/workflows/slopbuster.yml': workflow({ install: false }),
  });
  assert.equal(code, 1, output);
  assert.match(output, /never runs rustup toolchain install/);
});

test('a pin that is never defaulted to fails', () => {
  const { code, output } = run({
    'Cargo.toml': cargo('1.88.0'),
    '.github/workflows/slopbuster.yml': workflow({ defaults: false }),
  });
  assert.equal(code, 1, output);
  assert.match(output, /never runs rustup default/);
});

test('a moving toolchain fails even when the pin matches', () => {
  const { code, output } = run({
    'Cargo.toml': cargo('1.88.0'),
    '.github/workflows/slopbuster.yml': workflow({ drift: 'toolchain: stable' }),
  });
  assert.equal(code, 1, output);
  assert.match(output, /names "toolchain: stable"/);
});

test('an unreadable Cargo.toml fails instead of passing silently', () => {
  const { code, output } = run({ '.github/workflows/slopbuster.yml': workflow() });
  assert.equal(code, 1, output);
  assert.match(output, /Cargo\.toml is unreadable/);
});

test('an unreadable workflow fails instead of passing silently', () => {
  const { code, output } = run({ 'Cargo.toml': cargo('1.88.0') });
  assert.equal(code, 1, output);
  assert.match(output, /slopbuster\.yml is unreadable/);
});

test('this repository declares an MSRV and installs exactly that toolchain', () => {
  const { code, output } = runScript(CHECKER, [ROOT]);
  assert.equal(code, 0, output);
  assert.match(output, /msrv: Cargo\.toml declares \d+\.\d+\.\d+ and CI installs that same toolchain/);
});

test('the rust job runs this checker, so removing the step cannot go unnoticed', () => {
  const text = readFileSync(join(ROOT, '.github/workflows/slopbuster.yml'), 'utf8');
  assert.match(text, /node scripts\/check-msrv\.mjs/);
});
