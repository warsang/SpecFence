#!/usr/bin/env node
import { readFileSync, readdirSync, openSync, readSync, closeSync } from 'node:fs';
import { join, resolve, relative, sep } from 'node:path';

const SKIP_DIRS = new Set(['.git', 'node_modules']);
const SHELL_SUFFIXES = ['.sh', '.bash', '.zsh', '.ksh'];
const SHELL_SHEBANG = /^#!.*\b(?:ba|da|z|k)?sh\b/;

function readConfig(root) {
  return JSON.parse(readFileSync(join(root, 'slopbuster.config.json'), 'utf8'));
}

function waiverInEffect(config) {
  return config?.gates?.shellcheck?.enabled === false;
}

function firstLine(path) {
  const handle = openSync(path, 'r');
  try {
    const buffer = Buffer.alloc(256);
    const read = readSync(handle, buffer, 0, buffer.length, 0);
    return buffer.subarray(0, read).toString('utf8').split('\n', 1)[0];
  } finally {
    closeSync(handle);
  }
}

function shellScripts(root) {
  const found = [];
  const walk = (dir) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      if (entry.isDirectory()) {
        if (!SKIP_DIRS.has(entry.name)) walk(join(dir, entry.name));
        continue;
      }
      if (!entry.isFile()) continue;
      const path = join(dir, entry.name);
      const name = entry.name.toLowerCase();
      if (SHELL_SUFFIXES.some((suffix) => name.endsWith(suffix)) || SHELL_SHEBANG.test(firstLine(path))) {
        found.push(path);
      }
    }
  };
  walk(root);
  return found.sort();
}

const root = resolve(process.argv[2] ?? '.');
const problems = [];

let config;
try {
  config = readConfig(root);
} catch (error) {
  problems.push(`slopbuster.config.json is unreadable, so the waiver cannot be checked: ${error.message}`);
}

if (config && !waiverInEffect(config)) {
  problems.push('gates.shellcheck.enabled is not false, so the waiver this tree relies on is gone');
}

let scripts = [];
if (config) {
  try {
    scripts = shellScripts(root);
  } catch (error) {
    problems.push(`the tree could not be walked, so the waiver's precondition is unchecked: ${error.message}`);
  }
}

for (const path of scripts) {
  const shown = relative(root, path).split(sep).join('/');
  problems.push(`${shown} is a shell script, and the waiver only holds while this tree has none`);
}

if (problems.length > 0) {
  for (const problem of problems) console.error(`waiver: ${problem}`);
  if (scripts.length > 0) {
    console.error(
      'waiver: in the same change, fix the shellcheck adapter args in slopbuster.config.json (shellcheck gets the literal **/*.sh and exits 2 even when a script exists), remove gates.shellcheck.enabled, and delete this check',
    );
  }
  process.exit(1);
}

console.log('waiver: shellcheck is disabled in slopbuster.config.json and the tree holds no shell scripts');
