import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, mkdirSync, writeFileSync, rmSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { tmpdir } from 'node:os';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const CHECKER = join(dirname(fileURLToPath(import.meta.url)), 'check-shellcheck-waiver.mjs');

const WAIVED = JSON.stringify({ gates: { shellcheck: { enabled: false } } }, null, 2);

function fixture(config = WAIVED, files = {}) {
  const root = mkdtempSync(join(tmpdir(), 'specfence-waiver-'));
  if (config !== null) writeFileSync(join(root, 'slopbuster.config.json'), config);
  for (const [path, contents] of Object.entries(files)) {
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), contents);
  }
  return root;
}

function run(config, files) {
  const root = fixture(config, files);
  try {
    const result = spawnSync(process.execPath, [CHECKER, root], { encoding: 'utf8' });
    return { code: result.status, output: `${result.stdout}${result.stderr}` };
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

test('a tree with the waiver and no shell scripts passes', () => {
  const { code, output } = run(WAIVED, { 'README.md': '# specfence\n' });
  assert.equal(code, 0, output);
  assert.match(output, /no shell scripts/);
});

test('a removed waiver fails and names the key', () => {
  const { code, output } = run(JSON.stringify({ gates: {} }), {});
  assert.equal(code, 1, output);
  assert.match(output, /gates\.shellcheck\.enabled is not false/);
});

test('a waiver set to true fails', () => {
  const { code, output } = run(JSON.stringify({ gates: { shellcheck: { enabled: true } } }), {});
  assert.equal(code, 1, output);
  assert.match(output, /gates\.shellcheck\.enabled is not false/);
});

test('an unreadable config fails instead of passing silently', () => {
  const { code, output } = run(null, {});
  assert.equal(code, 1, output);
  assert.match(output, /slopbuster\.config\.json is unreadable/);
});

test('a .sh file fails and is named', () => {
  const { code, output } = run(WAIVED, { 'scripts/deploy.sh': 'echo deploy\n' });
  assert.equal(code, 1, output);
  assert.match(output, /scripts\/deploy\.sh is a shell script/);
});

test('an uppercase .SH file fails', () => {
  const { code, output } = run(WAIVED, { 'deploy.SH': 'echo deploy\n' });
  assert.equal(code, 1, output);
  assert.match(output, /deploy\.SH is a shell script/);
});

test('an extensionless script with a bash shebang fails', () => {
  const { code, output } = run(WAIVED, { 'scripts/gate': '#!/usr/bin/env bash\necho gate\n' });
  assert.equal(code, 1, output);
  assert.match(output, /scripts\/gate is a shell script/);
});

test('a .zsh file fails', () => {
  const { code, output } = run(WAIVED, { 'prompt.zsh': 'echo prompt\n' });
  assert.equal(code, 1, output);
  assert.match(output, /prompt\.zsh is a shell script/);
});

test('a shell script inside any node_modules is ignored', () => {
  const { code, output } = run(WAIVED, {
    'packages/x/node_modules/y/dep.sh': 'echo dep\n',
    'node_modules/z/install.sh': 'echo install\n',
  });
  assert.equal(code, 0, output);
});

test('a file whose shebang is not a shell passes', () => {
  const { code, output } = run(WAIVED, { 'scripts/report': '#!/usr/bin/env python3\nprint(1)\n', 'notes.md': '#! not a shebang line\n' });
  assert.equal(code, 0, output);
});

test('the failure tells the maintainer to fix the adapter args', () => {
  const { code, output } = run(WAIVED, { 'probe.sh': 'echo probe\n' });
  assert.equal(code, 1, output);
  assert.match(output, /fix the shellcheck adapter args/);
});
