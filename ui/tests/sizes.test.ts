// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// T-L3-09（押せる要素の CSS の大きさ）。

// 第10章 2.7 の的の大きさ（押せる的は44×44 CSS 画素以上）を、e2e の流れが描かない状態の部品も含めて源で見る：押せる要素に
// 付く class・要素の名に当たる規則が、幅・高さに44未満の画素を書かない。実の配置の測りは e2e（T-L4-08）。ui の段1設計 決め186。
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { join, relative } from 'node:path';
import { describe, expect, it } from 'vitest';

const SRC = join(__dirname, '..', 'src');
const MIN = 44;

function svelteFiles(dir: string): string[] {
  const out: string[] = [];
  for (const n of readdirSync(dir)) {
    const p = join(dir, n);
    if (statSync(p).isDirectory()) out.push(...svelteFiles(p));
    else if (p.endsWith('.svelte')) out.push(p);
  }
  return out;
}

/** 開きの印（波括弧と引用符の外の `>` まで）。 */
function openTags(markup: string): string[] {
  const out: string[] = [];
  for (let i = markup.indexOf('<'); i >= 0; i = markup.indexOf('<', i + 1)) {
    if (!/[a-zA-Z]/.test(markup[i + 1] ?? '')) continue;
    let depth = 0;
    let quote = '';
    let j = i + 1;
    for (; j < markup.length; j++) {
      const c = markup[j]!;
      if (quote) {
        if (c === quote) quote = '';
      } else if (c === '"' || c === "'") quote = c;
      else if (c === '{') depth++;
      else if (c === '}') depth--;
      else if (c === '>' && depth === 0) break;
    }
    out.push(markup.slice(i, j + 1));
  }
  return out;
}

const OPERABLE =
  /^<(button|summary|select|textarea)\b|^<a\b[^>]*\bhref=|role="(button|tab|option|menuitem|checkbox|radio|switch|slider)"/;

/** 押せる要素に付く class の名（`class="a b"` と `class:x`）と、要素の名。 */
function operableNames(markup: string): Set<string> {
  const names = new Set<string>();
  for (const tag of openTags(markup)) {
    if (!OPERABLE.test(tag)) continue;
    names.add(tag.match(/^<([a-zA-Z]+)/)![1]!.toLowerCase());
    for (const m of tag.matchAll(/\bclass="([^"{}]*)"/g))
      for (const c of m[1]!.split(/\s+/)) if (c) names.add(`.${c}`);
    for (const m of tag.matchAll(/\bclass:([a-zA-Z0-9_-]+)/g)) names.add(`.${m[1]}`);
  }
  return names;
}

describe('operable elements are not sized below 44 CSS px (第10章 2.7。ui の段1設計 決め186)', () => {
  it('no style rule for an operable element sets a width or height below 44px', () => {
    const bad: string[] = [];
    for (const f of svelteFiles(SRC)) {
      const src = readFileSync(f, 'utf8');
      const style = src.match(/<style[^>]*>([\s\S]*?)<\/style>/)?.[1];
      if (!style) continue;
      const markup = src.replace(/<script[\s\S]*?<\/script>/g, '').replace(/<style[\s\S]*?<\/style>/g, '');
      const names = operableNames(markup);
      for (const m of style.replace(/\/\*[\s\S]*?\*\//g, '').matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
        for (const sel of m[1]!.split(',').map((s) => s.trim())) {
          if (sel.includes('::') || /\binput\b[^ ]*$/.test(sel)) continue;
          const last = sel.split(/[\s>+~]+/).pop() ?? '';
          const parts = last.match(/^[a-zA-Z]+|\.[a-zA-Z0-9_-]+/g) ?? [];
          if (!parts.some((p) => names.has(p.startsWith('.') ? p : p.toLowerCase()))) continue;
          for (const d of m[2]!.matchAll(/(?:^|;)\s*((?:min-)?(?:width|height))\s*:\s*(\d+(?:\.\d+)?)px/g))
            if (Number(d[2]) < MIN) bad.push(`${relative(SRC, f)}: ${sel} { ${d[1]}: ${d[2]}px }`);
        }
      }
    }
    expect(bad).toEqual([]);
  });
});
