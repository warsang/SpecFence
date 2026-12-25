import test from 'node:test';
import assert from 'node:assert/strict';
import { existsSync } from 'node:fs';
import { join } from 'node:path';
import { spawnSync } from 'node:child_process';
import { tempTree, removeTree, scriptPath } from './checks-support.mjs';

const CLEANER = scriptPath('clean-tool-state.mjs');

// The whole of what this script owns. A second copy of this name would be a second thing to keep in step,
// so it is written once and composed everywhere else.
const SCRATCH = '.desloppify';

// A neighbouring tool's state directory, which the script has no business touching.
const NEIGHBOUR = '.other-tool';

function clean(root, args = [root]) {
  const result = spawnSync(process.execPath, [CLEANER, ...args], { cwd: root, encoding: 'utf8' });
  return { code: result.status, output: `${result.stdout}${result.stderr}` };
}

function tree(files) {
  return tempTree(files, 'specfence-tool-state-');
}

test('the scratch directory goes with every file and directory inside it', () => {
  const root = tree({
    'keep.txt': 'a file the cleaner never owned',
    [`${SCRATCH}/state-javascript.json`]: '{"score":1}',
    [`${SCRATCH}/state-javascript.json.bak`]: '{"score":2}',
    [`${SCRATCH}/nested/deeper/notes.json`]: '{}',
  });
  try {
    const { code, output } = clean(root);
    assert.equal(code, 0, output);
    assert.equal(existsSync(join(root, SCRATCH)), false, 'the scratch directory is still there');
    assert.equal(existsSync(join(root, 'keep.txt')), true, 'the cleaner took a file it does not own');
  } finally {
    removeTree(root);
  }
});

test('a directory it does not own survives, at the top of the tree and deeper down', () => {
  const root = tree({
    'keep.txt': 'left alone',
    [`${SCRATCH}/state.json`]: '{}',
    [`${NEIGHBOUR}/state.json`]: '{"other":true}',
    [`packages/something/${SCRATCH}/state.json`]: '{"nested":true}',
    [`${SCRATCH}-backup/state.json`]: '{"suffix":true}',
  });
  try {
    const { code, output } = clean(root);
    assert.equal(code, 0, output);
    assert.equal(existsSync(join(root, SCRATCH)), false);
    assert.equal(existsSync(join(root, NEIGHBOUR)), true, 'a neighbouring tool state directory was removed');
    assert.equal(
      existsSync(join(root, 'packages/something', SCRATCH)),
      true,
      'a nested directory with the same name was removed',
    );
    assert.equal(
      existsSync(join(root, `${SCRATCH}-backup`)),
      true,
      'a directory whose name starts the same way was removed',
    );
  } finally {
    removeTree(root);
  }
});

test('a tree with no scratch directory is a pass, not a failure', () => {
  const root = tree({ 'keep.txt': 'nothing to clean' });
  try {
    const { code, output } = clean(root);
    assert.equal(code, 0, output);
    assert.equal(output, '', 'a clean tree should say nothing');
    assert.equal(existsSync(join(root, 'keep.txt')), true);
  } finally {
    removeTree(root);
  }
});

test('no argument cleans the working directory, which is how the gate calls it', () => {
  const root = tree({ 'keep.txt': 'left alone', [`${SCRATCH}/state.json`]: '{}' });
  try {
    const { code, output } = clean(root, []);
    assert.equal(code, 0, output);
    assert.equal(existsSync(join(root, SCRATCH)), false);
    assert.equal(existsSync(join(root, 'keep.txt')), true);
  } finally {
    removeTree(root);
  }
});
