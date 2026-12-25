import test from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, writeFileSync, rmSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { tmpdir } from 'node:os';
import { fileURLToPath } from 'node:url';
import { runScript, scriptPath } from './checks-support.mjs';

const CHECKER = scriptPath('check-dependencies.mjs');
const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..');

let captured = null;

function metadata() {
  if (captured !== null) return captured;
  const result = spawnSync('cargo', ['metadata', '--format-version', '1', '--locked'], {
    cwd: ROOT,
    encoding: 'utf8',
    maxBuffer: 64 * 1024 * 1024,
  });
  assert.equal(result.status, 0, `cargo metadata failed: ${result.stderr}`);
  captured = JSON.parse(result.stdout);
  return captured;
}

function check(document) {
  const root = mkdtempSync(join(tmpdir(), 'specfence-deps-'));
  try {
    const path = join(root, 'metadata.json');
    writeFileSync(path, typeof document === 'string' ? document : JSON.stringify(document));
    return runScript(CHECKER, ['--metadata', path]);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

function withPackages(document, packages) {
  return { ...document, packages };
}

test('this repository resolves a tree where every crate is on the allowlist', () => {
  const { code, output } = runScript(CHECKER, [ROOT]);
  assert.equal(code, 0, output);
  assert.match(output, /dependencies: \d+ resolved packages, every one on the reviewed allowlist/);
});

test('an unreviewed crate fails and is named with what to do about it', () => {
  const document = metadata();
  const { code, output } = check(withPackages(document, [...document.packages, { name: 'rustls' }]));
  assert.equal(code, 1, output);
  assert.match(output, /carries rustls, which no one reviewed/);
  assert.match(output, /scripts\/check-dependencies\.mjs/);
});

test('a denylist would have passed this one, so it is named too', () => {
  const document = metadata();
  const { code, output } = check(withPackages(document, [...document.packages, { name: 'minreq' }]));
  assert.equal(code, 1, output);
  assert.match(output, /carries minreq/);
});

test('an allowlist entry that no longer describes the tree fails', () => {
  const document = metadata();
  const withoutSha2 = document.packages.filter((entry) => entry.name !== 'sha2');
  const { code, output } = check(withPackages(document, withoutSha2));
  assert.equal(code, 1, output);
  assert.match(output, /sha2 is on the allowlist but no longer in the tree/);
});

test('a tree without this workspace fails', () => {
  const document = metadata();
  const foreign = document.packages.filter((entry) => entry.name !== 'specfence');
  const { code, output } = check(withPackages(document, foreign));
  assert.equal(code, 1, output);
  assert.match(output, /does not contain specfence/);
});

test('an empty resolved tree fails instead of passing', () => {
  const { code, output } = check({ packages: [] });
  assert.equal(code, 1, output);
  assert.match(output, /resolved tree is empty, so this check cannot report a pass/);
});

test('a document with no packages array fails instead of passing', () => {
  const { code, output } = check({});
  assert.equal(code, 1, output);
  assert.match(output, /resolved tree is empty/);
});

test('a captured tree that is not JSON fails instead of passing', () => {
  const { code, output } = check('not json at all');
  assert.equal(code, 1, output);
  assert.match(output, /is not readable JSON/);
});

test('--metadata without a path fails instead of passing', () => {
  const { code, output } = runScript(CHECKER, ['--metadata']);
  assert.equal(code, 1, output);
  assert.match(output, /--metadata was given no path/);
});

test('an uncapturable tree fails instead of passing', () => {
  const root = mkdtempSync(join(tmpdir(), 'specfence-deps-'));
  try {
    writeFileSync(join(root, 'Cargo.toml'), '[package]\nname = "not-a-cargo-project"\n');
    const { code, output } = runScript(CHECKER, [root]);
    assert.equal(code, 1, output);
    assert.match(output, /cargo metadata exited|so this check cannot report a pass/);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
