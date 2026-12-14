/**
 * @file Checks the view's package boundaries that a lint rule cannot express: a
 * package imports only what its own `package.json` declares, since npm hoists
 * every package's dependencies where any other can reach them, and only
 * `@dageist/host` names Tauri's injected global. Which feature may import which
 * package, and Tauri's modules, are the rules in `.oxlintrc.json`.
 */

import { readdirSync, readFileSync } from 'node:fs';
import { join, relative, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

const SOURCE = /\.(?:[cm]?[jt]sx?)$/;
const SKIPPED = new Set(['node_modules', 'dist', 'fixtures']);
// A static import or re-export starts a line; a dynamic one is a call. Text in a string that
// merely contains "from" is neither.
const SPECIFIER =
  /^[ \t]*import[ \t]*(['"])([^'"\n]+)\1|^[ \t]*(?:import|export)\b[^'";=()]*?\bfrom[ \t]*(['"])([^'"\n]+)\3|\bimport\(\s*(['"])([^'"\n]+)\5\)/gm;
const TAURI_GLOBAL = /\b__TAURI(?:_INTERNALS)?__/g;

/**
 * Returns every module a source text imports, with the line it does so on.
 *
 * @param {string} text
 * @returns {{ specifier: string, line: number }[]}
 */
export function importsOf(text) {
  /** @type {{ specifier: string, line: number }[]} */
  const found = [];
  for (const match of text.matchAll(SPECIFIER)) {
    found.push({
      specifier: match[2] ?? match[4] ?? match[6] ?? '',
      line: text.slice(0, match.index).split('\n').length,
    });
  }
  return found;
}

/**
 * Returns the package a bare specifier names, or `null` for a relative path; a `node:` module is
 * returned whole.
 *
 * @param {string} specifier
 * @returns {string | null}
 */
export function packageOf(specifier) {
  if (specifier.startsWith('.') || specifier.startsWith('/')) return null;
  if (specifier.startsWith('node:')) return specifier;
  const parts = specifier.split('/');
  return specifier.startsWith('@') ? parts.slice(0, 2).join('/') : (parts[0] ?? specifier);
}

/**
 * Whether a file is a test or build configuration, which may use the toolchain the root declares.
 *
 * @param {string} path
 * @returns {boolean}
 */
export function isToolingFile(path) {
  return /\.test\.[cm]?tsx?$|(?:^|\/)test-support\/|(?:^|\/)(?:vite|vitest)\.config\.ts$/.test(
    path,
  );
}

/**
 * Returns what is wrong with one file of `owner`, the package that holds it.
 *
 * @param {string} file The file's path relative to `ui/`, with `/` separators.
 * @param {string} text The file's text.
 * @param {Set<string>} declared The names `owner`'s `package.json` declares.
 * @param {Set<string>} toolchain The names the root `package.json` declares.
 * @returns {string[]}
 */
export function problemsIn(file, text, declared, toolchain) {
  const problems = [];
  const tooling = isToolingFile(file);
  for (const { specifier, line } of importsOf(text)) {
    const name = packageOf(specifier);
    if (name === null) continue;
    const allowed =
      declared.has(name) || (tooling && (toolchain.has(name) || name.startsWith('node:')));
    if (!allowed) {
      problems.push(`${file}:${line}: imports "${name}", which its package.json does not declare`);
    }
  }
  if (!file.startsWith('packages/host/')) {
    for (const match of text.matchAll(TAURI_GLOBAL)) {
      const line = text.slice(0, match.index).split('\n').length;
      problems.push(`${file}:${line}: names ${match[0]}; only @dageist/host knows Tauri`);
    }
  }
  return problems;
}

/**
 * Returns the names the `package.json` at `path` declares.
 *
 * @param {string} path
 * @returns {Set<string>}
 */
function declaredIn(path) {
  /** @type {unknown} */
  const manifest = JSON.parse(readFileSync(path, 'utf8'));
  /** @type {Set<string>} */
  const names = new Set();
  if (typeof manifest !== 'object' || manifest === null) return names;
  for (const table of ['dependencies', 'devDependencies', 'peerDependencies']) {
    /** @type {unknown} */
    const declared = Reflect.get(manifest, table);
    if (typeof declared === 'object' && declared !== null) {
      for (const name of Object.keys(declared)) names.add(name);
    }
  }
  return names;
}

/**
 * @param {string} directory
 * @returns {string[]}
 */
function sourcesUnder(directory) {
  /** @type {string[]} */
  const files = [];
  for (const entry of readdirSync(directory, { withFileTypes: true })) {
    if (SKIPPED.has(entry.name)) continue;
    const path = join(directory, entry.name);
    if (entry.isDirectory()) files.push(...sourcesUnder(path));
    else if (SOURCE.test(entry.name)) files.push(path);
  }
  return files;
}

/**
 * Returns what is wrong in every package under `root`, the `ui/` directory.
 *
 * @param {string} root
 * @returns {string[]}
 */
export function checkBoundaries(root) {
  const toolchain = declaredIn(join(root, 'package.json'));
  /** @type {string[]} */
  const problems = [];
  for (const group of ['apps', 'packages']) {
    for (const entry of readdirSync(join(root, group), { withFileTypes: true })) {
      if (!entry.isDirectory()) continue;
      const directory = join(root, group, entry.name);
      const declared = declaredIn(join(directory, 'package.json'));
      for (const path of sourcesUnder(directory)) {
        const file = relative(root, path).split(sep).join('/');
        problems.push(...problemsIn(file, readFileSync(path, 'utf8'), declared, toolchain));
      }
    }
  }
  return problems;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const problems = checkBoundaries(fileURLToPath(new URL('..', import.meta.url)));
  for (const problem of problems) console.error(problem);
  if (problems.length > 0) process.exit(1);
}
