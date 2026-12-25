#!/usr/bin/env node
import { rmSync } from 'node:fs';
import { join, resolve } from 'node:path';

// desloppify keeps its scratch state, including .bak copies of its own files, in
// .desloppify/. SlopBuster's SB601 rule scans the tree without consulting .gitignore,
// so a second `slopbuster check` in one working copy reports that scratch as stray
// artifacts and the ratchet fails. Clearing it first makes the gate idempotent.
rmSync(join(resolve(process.argv[2] ?? process.cwd()), '.desloppify'), { recursive: true, force: true });
