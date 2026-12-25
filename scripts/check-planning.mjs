#!/usr/bin/env node
import { readFileSync, readdirSync, existsSync, statSync } from 'node:fs';
import { join, resolve } from 'node:path';

const SECTIONS = ['Claim', 'Evidence', 'Diagram', 'Ceiling and trigger', 'Walkthrough', 'Closing'];

const PROTOCOLS = [
  '.agents/skills/egm-review/SKILL.md',
  '.agents/skills/slopbuster/SKILL.md',
  '.agents/skills/specular-findings/references/findings-json-format.md',
  '.agents/agents/synthesizer.md',
];

const OPEN_MARKERS = [/not yet run/i, /not run\b/i, /still open/i, /pending/i];

const NO_CODE_MARKERS = [/no code exists/i, /no code written/i, /crates are not written/i];

function splitSections(markdown) {
  const sections = new Map();
  let current = null;
  for (const line of markdown.split(/\r?\n/)) {
    const heading = /^##\s+(.+?)\s*$/.exec(line);
    if (heading && !line.startsWith('###')) {
      current = heading[1].trim();
      sections.set(current, []);
      continue;
    }
    if (current) sections.get(current).push(line);
  }
  const text = new Map();
  for (const [name, lines] of sections) text.set(name, lines.join('\n').trim());
  return text;
}

function fenceCount(text) {
  return (text.match(/```mermaid\b/g) ?? []).length;
}

function rustSources(root) {
  const source = join(root, 'src');
  if (!existsSync(source) || !statSync(source).isDirectory()) return [];
  return readdirSync(source)
    .filter((entry) => entry.endsWith('.rs'))
    .sort();
}

function assertedText(markdown) {
  // A record has to be able to name the claim it is about. Text inside an inline code span is a mention,
  // not an assertion, so it never trips the guard that catches a record denying the code that exists.
  return markdown.replace(/`[^`\n]*`/g, ' ');
}

function declaredState(markdown) {
  // A record declares the state of the tree in its front matter and in `## Closing`. Prose elsewhere is
  // allowed to name the phrases this guard looks for, because a record describing the rule is not a record
  // denying the code.
  const lines = [];
  let closing = false;
  for (const line of markdown.split(/\r?\n/)) {
    const heading = /^##\s+(.+?)\s*$/.exec(line);
    if (heading) {
      closing = heading[1].trim().toLowerCase() === 'closing';
      continue;
    }
    if (closing || /^\s*[-*]\s*(status|scope)\s*:/i.test(line)) lines.push(line);
  }
  return lines.join('\n');
}

function checkRecord(name, markdown, sources) {
  const problems = [];
  const sections = splitSections(markdown);
  const byLower = new Map([...sections.keys()].map((key) => [key.toLowerCase(), key]));

  for (const required of SECTIONS) {
    if (!byLower.has(required.toLowerCase())) {
      problems.push(`${name}: missing section "## ${required}"`);
    }
  }
  if (problems.length > 0) return problems;

  const get = (title) => sections.get(byLower.get(title.toLowerCase())) ?? '';
  const closing = get('Closing');
  const diagram = get('Diagram');
  const walkthrough = get('Walkthrough');
  const scale = get('Ceiling and trigger');
  if (sources.length > 0) {
    const declared = assertedText(declaredState(markdown));
    const claims = NO_CODE_MARKERS.filter((marker) => marker.test(declared));
    if (claims.length > 0) {
      problems.push(
        `${name}: says ${claims.map((marker) => `"${marker.source}"`).join(', ')} while src/ holds ${sources.length} Rust source file(s) (${sources.join(', ')}); a record must describe the code that exists`,
      );
    }
  }
  const closingAsserted = assertedText(closing);
  const isClosed =
    !NO_CODE_MARKERS.some((marker) => marker.test(closingAsserted)) &&
    !OPEN_MARKERS.some((marker) => marker.test(closingAsserted));

  if (fenceCount(diagram) < 1) {
    problems.push(`${name}: "## Diagram" has no fenced mermaid block`);
  }
  if (isClosed && fenceCount(markdown) < 2) {
    problems.push(`${name}: "## Closing" reports the loop finished but the record carries ${fenceCount(markdown)} mermaid block(s), and a closed record needs the plan and the built diagram`);
  }
  if (!/(ceiling|shortcut)/i.test(scale)) {
    problems.push(`${name}: "## Ceiling and trigger" names no ceiling or shortcut`);
  }
  const trigger = /trigger\s*[:=]\s*([^\n]+)/i.exec(scale);
  if (!trigger) {
    problems.push(`${name}: "## Ceiling and trigger" names no trigger`);
  } else {
    const value = trigger[1].replace(/[`*_.,;]+$/g, '').replace(/^[`*_]+/g, '').trim();
    if (value.length === 0 || /^later$/i.test(value)) {
      problems.push(`${name}: the trigger reads "${value}", and "later" is not a trigger`);
    }
  }
  if (isClosed && !/independent|same context|not independent/i.test(closing)) {
    problems.push(`${name}: "## Closing" does not say whether the EGM pass was independent`);
  }
  if (isClosed && !/validated by\s*[:=]\s*\S+/i.test(diagram)) {
    problems.push(`${name}: a closed record must name who validated the diagram, as "validated by: @someone"`);
  }
  const rendersNothing = /renders nothing|no rendering|nothing renders/i.test(walkthrough);
  if (!rendersNothing) {
    if (!/driven\s*:/i.test(walkthrough)) {
      problems.push(`${name}: "## Walkthrough" names no flows "driven:" and does not say the change renders nothing`);
    }
    if (!/recorded\s*:/i.test(walkthrough)) {
      problems.push(`${name}: "## Walkthrough" names no "recorded:" artifact and does not say the change renders nothing`);
    }
  }
  return problems;
}

function main(root) {
  const problems = [];
  for (const relative of PROTOCOLS) {
    const absolute = join(root, relative);
    if (!existsSync(absolute) || !statSync(absolute).isFile()) {
      problems.push(`protocol missing: ${relative}`);
    }
  }

  const planning = join(root, '.planning');
  const sources = rustSources(root);
  if (!existsSync(planning) || !statSync(planning).isDirectory()) {
    problems.push('no .planning directory');
  } else {
    const records = readdirSync(planning)
      .filter((entry) => entry.endsWith('.md'))
      .sort();
    if (records.length === 0) {
      problems.push('no planning record in .planning');
    }
    for (const record of records) {
      problems.push(...checkRecord(record, readFileSync(join(planning, record), 'utf8'), sources));
    }
  }

  if (problems.length > 0) {
    for (const problem of problems) console.error(`planning: ${problem}`);
    console.error(`planning: ${problems.length} problem(s)`);
    return 1;
  }
  console.log('planning: protocols present, every record has its six sections');
  return 0;
}

process.exitCode = main(resolve(process.argv[2] ?? process.cwd()));
