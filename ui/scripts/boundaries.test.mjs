import { describe, expect, it } from 'vitest';

import { climbTarget, importsOf, isToolingFile, packageOf, problemsIn } from './boundaries.mjs';

const declared = new Set(['react', '@dageist/host']);
const toolchain = new Set(['vitest', 'vite']);

describe('the imports a source file names', () => {
  it('reads static, side-effect, re-export and dynamic imports with their lines', () => {
    const source = [
      "import { a } from 'one';",
      "import type { B } from 'two/sub';",
      "import 'three.css';",
      "export * from '@scope/four';",
      "const x = await import('five');",
    ].join('\n');

    expect(importsOf(source)).toEqual([
      { specifier: 'one', line: 1 },
      { specifier: 'two/sub', line: 2 },
      { specifier: 'three.css', line: 3 },
      { specifier: '@scope/four', line: 4 },
      { specifier: 'five', line: 5 },
    ]);
  });
});

describe('the package a specifier names', () => {
  it('drops a subpath, keeps a scope and passes relative paths over', () => {
    expect(packageOf('react-dom/client')).toBe('react-dom');
    expect(packageOf('@dnd-kit/react/sortable')).toBe('@dnd-kit/react');
    expect(packageOf('./local')).toBeNull();
    expect(packageOf('../up/there')).toBeNull();
    expect(packageOf('node:path')).toBe('node:path');
  });
});

describe('a file of a package', () => {
  it('may import what its package.json declares', () => {
    const source = "import { useState } from 'react';\nimport { x } from '@dageist/host';";
    expect(problemsIn('packages/table/src/a.ts', source, declared, toolchain)).toEqual([]);
  });

  it('may not import what is only hoisted from another package', () => {
    const source = "import x from 'lucide-react';";
    expect(problemsIn('packages/table/src/a.ts', source, declared, toolchain)).toEqual([
      'packages/table/src/a.ts:1: imports "lucide-react", which its package.json does not declare',
    ]);
  });

  it('may use the root toolchain only in a test or a build configuration', () => {
    const source = "import { it } from 'vitest';\nimport { readFileSync } from 'node:fs';";
    expect(problemsIn('packages/table/src/a.test.ts', source, declared, toolchain)).toEqual([]);
    expect(problemsIn('packages/table/src/a.ts', source, declared, toolchain)).toHaveLength(2);
  });

  it('knows which files are tooling', () => {
    expect(isToolingFile('packages/host/src/a.test.ts')).toBe(true);
    expect(isToolingFile('packages/steps/test-support/b.ts')).toBe(true);
    expect(isToolingFile('apps/desktop/vite.config.ts')).toBe(true);
    expect(isToolingFile('packages/host/src/a.ts')).toBe(false);
  });

  it('may name the Tauri global only inside the host package', () => {
    const source = 'const found = window.__TAURI__;\nwindow.__TAURI_INTERNALS__;';
    expect(problemsIn('packages/host/src/tauri.ts', source, declared, toolchain)).toEqual([]);
    expect(problemsIn('packages/canvas/src/a.ts', source, declared, toolchain)).toEqual([
      'packages/canvas/src/a.ts:1: names __TAURI__; only @dageist/host knows Tauri',
      'packages/canvas/src/a.ts:2: names __TAURI_INTERNALS__; only @dageist/host knows Tauri',
    ]);
  });

  it('may hold a placeholder that only starts like the global', () => {
    const source = "const NONCE = '__TAURI_STYLE_NONCE__';";
    expect(problemsIn('apps/desktop/src/App.tsx', source, declared, toolchain)).toEqual([]);
  });

  it('may not climb into another package by a relative path', () => {
    const source = "import { y } from '../../steps/src/y';";
    expect(problemsIn('packages/canvas/src/x.ts', source, declared, toolchain)).toEqual([
      'packages/canvas/src/x.ts:1: imports "../../steps/src/y" from inside packages/steps; reach another package by its name',
    ]);
    const host = "import { z } from '../../host/src/z';";
    expect(problemsIn('packages/canvas/src/x.ts', host, declared, toolchain)).toHaveLength(1);
  });

  it('may climb within its own package', () => {
    const source = "import { a } from '../../test-support/a';\nimport { b } from './b';";
    expect(problemsIn('packages/steps/src/model/x.ts', source, declared, toolchain)).toEqual([]);
  });

  it('may read the host snapshots and test helpers from a test, and nothing else of it', () => {
    const shared =
      "import f from '../../host/fixtures/graph.json';\nimport { c } from '../../host/test-support/census';";
    expect(problemsIn('packages/canvas/src/x.test.ts', shared, declared, toolchain)).toEqual([]);
    expect(problemsIn('packages/canvas/src/x.ts', shared, declared, toolchain)).toHaveLength(2);
    expect(
      problemsIn(
        'apps/desktop/vite.config.ts',
        shared.replaceAll('../../host/', '../../packages/host/'),
        declared,
        toolchain,
      ),
    ).toHaveLength(2);
    const source = "import { z } from '../../host/src/z';";
    expect(problemsIn('packages/canvas/src/x.test.ts', source, declared, toolchain)).toHaveLength(
      1,
    );
  });

  it('may point outside every package, as a build configuration does', () => {
    expect(climbTarget('apps/desktop/vite.config.ts', '../../dist')).toBeNull();
  });
});
