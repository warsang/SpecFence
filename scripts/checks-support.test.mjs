import test from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { removeTree, runScript, scriptPath, tempTree } from './checks-support.mjs';

// The four check-script suites are built on these four helpers. A helper that quietly stops creating a
// nested file, or stops reporting a non-zero exit, makes those suites pass without checking anything, so
// each one is asserted here rather than trusted by the files that use it.

test('tempTree writes every file it is given, nested or not, and removeTree takes the tree away', () => {
  const root = tempTree({ 'a/b/c.json': '{"deep":true}', 'a/top.json': '{"top":true}' }, 'specfence-support-');
  try {
    assert.equal(readFileSync(join(root, 'a/b/c.json'), 'utf8'), '{"deep":true}');
    assert.equal(readFileSync(join(root, 'a/top.json'), 'utf8'), '{"top":true}');
  } finally {
    removeTree(root);
  }
  assert.equal(existsSync(root), false, 'the tree is gone after removeTree');
});

test('removeTree leaves a tree that never existed alone', () => {
  const missing = join(tempTree({}, 'specfence-support-'), 'never-created');
  assert.doesNotThrow(() => removeTree(missing), 'forcing a missing directory is not an error');
  removeTree(dirname(missing));
});

test('runScript reports the exit status and keeps both streams', () => {
  const root = tempTree({}, 'specfence-support-');
  try {
    const script = join(root, 'noisy.mjs');
    writeFileSync(script, 'process.stdout.write("to-stdout"); process.stderr.write("to-stderr"); process.exit(3);');
    const result = runScript(script, []);
    assert.equal(result.code, 3, "the child's status is the status");
    assert.match(result.output, /to-stdout/);
    assert.match(result.output, /to-stderr/);
  } finally {
    removeTree(root);
  }
});

test('runScript passes its arguments through', () => {
  const root = tempTree({}, 'specfence-support-');
  try {
    const script = join(root, 'echo.mjs');
    writeFileSync(script, 'process.stdout.write(process.argv.slice(2).join("|"));');
    assert.equal(runScript(script, ['one', 'two']).output, 'one|two');
  } finally {
    removeTree(root);
  }
});

test('scriptPath names a script beside this module, not beside the caller', () => {
  const here = dirname(fileURLToPath(import.meta.url));
  assert.equal(dirname(scriptPath('checks-support.mjs')), here);
  assert.equal(scriptPath('checks-support.mjs'), join(here, 'checks-support.mjs'));
});
