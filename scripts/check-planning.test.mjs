import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, mkdirSync, writeFileSync, rmSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { tmpdir } from 'node:os';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const CHECKER = join(dirname(fileURLToPath(import.meta.url)), 'check-planning.mjs');

const PROTOCOLS = [
  '.agents/skills/egm-review/SKILL.md',
  '.agents/skills/slopbuster/SKILL.md',
  '.agents/skills/specular-findings/references/findings-json-format.md',
  '.agents/agents/synthesizer.md',
];

const CLOSED_RECORD = `# record

## Claim
Retrying a charge is idempotent.

## Evidence
- reproduce: charge twice with the same key

## Diagram
- validated by: @warsang, before any code was written

\`\`\`mermaid
flowchart LR
  A[charge] --> B[settle]
\`\`\`

## Ceiling and trigger
Shortcut: retry twice. Trigger: the provider ships native retry in 4.2.

## Walkthrough
- driven: the retry flow from the invoice page
- recorded: .planning/demo/retry.gif

## Closing
- EGM, second pass: no Blocker, run in an independent context.
- Diagram as built:

\`\`\`mermaid
flowchart LR
  A[charge] --> B[settle] --> C[receipt]
\`\`\`
`;

function fixture(record = CLOSED_RECORD, dropProtocol = null) {
  const root = mkdtempSync(join(tmpdir(), 'specfence-planning-'));
  for (const relative of PROTOCOLS) {
    if (relative === dropProtocol) continue;
    mkdirSync(dirname(join(root, relative)), { recursive: true });
    writeFileSync(join(root, relative), '# protocol\n');
  }
  mkdirSync(join(root, '.planning'), { recursive: true });
  writeFileSync(join(root, '.planning', '2026-03-billing-retry.md'), record);
  return root;
}

function run(record, dropProtocol = null) {
  const root = fixture(record, dropProtocol);
  try {
    const result = spawnSync(process.execPath, [CHECKER, root], { encoding: 'utf8' });
    return { code: result.status, output: `${result.stdout}${result.stderr}` };
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

test('a complete closed record passes', () => {
  const { code, output } = run();
  assert.equal(code, 0, output);
});

test('a missing section fails and names it', () => {
  const { code, output } = run(CLOSED_RECORD.replace('## Evidence', '## Notes'));
  assert.equal(code, 1, output);
  assert.match(output, /missing section "## Evidence"/);
});

test('a missing protocol fails', () => {
  const { code, output } = run(CLOSED_RECORD, '.agents/skills/egm-review/SKILL.md');
  assert.equal(code, 1, output);
  assert.match(output, /protocol missing: \.agents\/skills\/egm-review\/SKILL\.md/);
});

test('a trigger of "later" fails', () => {
  const { code, output } = run(
    CLOSED_RECORD.replace('Trigger: the provider ships native retry in 4.2.', 'Trigger: later.'),
  );
  assert.equal(code, 1, output);
  assert.match(output, /"later" is not a trigger/);
});

test('a closed record with one diagram fails', () => {
  const { code, output } = run(
    CLOSED_RECORD.replace(/```mermaid\nflowchart LR\n  A\[charge\] --> B\[settle\] --> C\[receipt\]\n```\n/, ''),
  );
  assert.equal(code, 1, output);
  assert.match(output, /needs the plan and the built diagram/);
});

test('a closed record that never names its validator fails', () => {
  const { code, output } = run(
    CLOSED_RECORD.replace('- validated by: @warsang, before any code was written', '- nobody'),
  );
  assert.equal(code, 1, output);
  assert.match(output, /must name who validated the diagram/);
});

test('a closed record that leaves reviewer independence unsaid fails', () => {
  const { code, output } = run(
    CLOSED_RECORD.replace('no Blocker, run in an independent context.', 'no Blocker.'),
  );
  assert.equal(code, 1, output);
  assert.match(output, /does not say whether the EGM pass was independent/);
});

test('an open record needs no built diagram and no validator', () => {
  const open = CLOSED_RECORD
    .replace(/```mermaid\nflowchart LR\n  A\[charge\] --> B\[settle\] --> C\[receipt\]\n```\n/, '')
    .replace('- validated by: @warsang, before any code was written', '- validated by: not yet')
    .replace('## Closing\n- EGM, second pass: no Blocker, run in an independent context.\n- Diagram as built:', '## Closing\nNot yet run. No code exists.');
  const { code, output } = run(open);
  assert.equal(code, 0, output);
});
