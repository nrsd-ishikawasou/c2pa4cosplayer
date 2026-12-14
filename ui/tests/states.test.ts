// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// T-L3-08（選んだ状態の見え方）。

// 第10章 2.7 の「色だけに頼らない」（1.4.1）と「OS の支援」（強制の色）。ui の段1設計 決め180。
// 押せる要素の選んだ状態は ARIA の状態の属性でも持ち（支援技術と強制の色の規則がそれを当てる）、強制の色では地と影が
// 消えるので（CSS Color Adjust 1 の 3.1）、系の強調の色の枠で示す。
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { join, relative } from 'node:path';
import { describe, expect, it } from 'vitest';

const SRC = join(__dirname, '..', 'src');
const read = (p: string) => readFileSync(p, 'utf8');

/** .svelte の開きの印（`<名 … >`）を、波括弧と引用符の外の `>` まで読んで集める。 */
function openTags(src: string): string[] {
  const out: string[] = [];
  const body = src.replace(/<script[\s\S]*?<\/script>/g, '').replace(/<style[\s\S]*?<\/style>/g, '');
  for (let i = body.indexOf('<'); i >= 0; i = body.indexOf('<', i + 1)) {
    if (!/[a-zA-Z]/.test(body[i + 1] ?? '')) continue;
    let depth = 0;
    let quote = '';
    let j = i + 1;
    for (; j < body.length; j++) {
      const c = body[j]!;
      if (quote) {
        if (c === quote) quote = '';
      } else if (c === '"' || c === "'" || c === '`') {
        if (depth > 0 || c !== '`') quote = c;
      } else if (c === '{') depth++;
      else if (c === '}') depth--;
      else if (c === '>' && depth === 0) break;
    }
    out.push(body.slice(i, j + 1));
  }
  return out;
}

function svelteFiles(dir: string): string[] {
  const out: string[] = [];
  for (const n of readdirSync(dir)) {
    const p = join(dir, n);
    if (statSync(p).isDirectory()) out.push(...svelteFiles(p));
    else if (p.endsWith('.svelte')) out.push(p);
  }
  return out;
}

const INTERACTIVE =
  /^<(button|a|input|select|textarea)\b|role="(button|tab|option|menuitem|checkbox|radio|switch)"/;
const STATE_CLASS = /\bclass:(active|selected|on|sel|current)\b/;
const ARIA_STATE = /\baria-(pressed|current|selected|checked)=/;

/** theme.css の `@media (forced-colors: active)` の区画の中身。 */
function forcedColorsBlock(): string {
  const css = read(join(SRC, 'lib', 'theme.css'));
  const i = css.indexOf('@media (forced-colors: active)');
  if (i < 0) return '';
  let depth = 0;
  for (let j = css.indexOf('{', i); j < css.length; j++) {
    if (css[j] === '{') depth++;
    else if (css[j] === '}' && --depth === 0) return css.slice(i, j + 1);
  }
  return '';
}

describe('selected states (第10章 2.7。ui の段1設計 決め180)', () => {
  it('operable elements that switch a state class also carry an ARIA state', () => {
    const bad: string[] = [];
    for (const f of svelteFiles(SRC))
      for (const tag of openTags(read(f)))
        if (INTERACTIVE.test(tag) && STATE_CLASS.test(tag) && !ARIA_STATE.test(tag))
          bad.push(`${relative(SRC, f)}: ${tag.replace(/\s+/g, ' ').slice(0, 120)}`);
    expect(bad).toEqual([]);
  });
  it('forced colors show the ARIA states with a Highlight outline, and focus wins after it', () => {
    const block = forcedColorsBlock();
    for (const s of ["[aria-pressed='true']", '[aria-current]', "[aria-selected='true']", 'Highlight'])
      expect(block, s).toContain(s);
    expect(block.indexOf('*:focus-visible')).toBeGreaterThan(block.indexOf("[aria-pressed='true']"));
  });
  it('the layer list shows the pressed block and layer with a bar and bold, not by color alone', () => {
    const css = read(join(SRC, 'editor', 'LayerList.svelte'));
    const rule = css.match(/\.lname\[aria-pressed='true'\][^{]*\{([^}]*)\}/)?.[1] ?? '';
    expect(rule).toContain('border-left-color: var(--c-primary)');
    expect(rule).toContain('font-weight: 700');
    expect(css).not.toMatch(/li\.sel\s*\{/);
  });
  it('the lock toggle shows its state by the shape of the mark (ui の段1設計 決め181)', () => {
    expect(read(join(SRC, 'editor', 'LayerList.svelte'))).toContain("l.locked ? 'lock' : 'unlock'");
    expect(read(join(SRC, 'components', 'Icon.svelte'))).toMatch(/\bunlock: '/);
  });
});
