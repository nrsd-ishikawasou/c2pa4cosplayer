// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// T-L3-04（色のコントラスト）。

// 見やすさ（第10章 2.3・2.7）：色の全組み合わせのコントラスト比を WCAG の式で確かめる。
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { join, relative } from 'node:path';
import { describe, expect, it } from 'vitest';
import {
  DARK,
  LIGHT,
  MIN_TARGET_PX,
  MIN_WINDOW,
  TEXT_COLORS,
  contrast,
  luminance,
  type ColorName,
} from '../src/lib/a11y';

const SRC = join(__dirname, '..', 'src');
const THEME = readFileSync(join(SRC, 'lib', 'theme.css'), 'utf8');
/** 字を置く地（2.3 の表の bg と、カード・入力欄・確かめの窓の surface）。 */
const BACKGROUNDS: ColorName[] = ['bg', 'surface'];
/** 色の付いた地と、その上の字（2.3 の表の「〜に対して」の行と作業の画面の焦点）。 */
const ON_PAIRS: [ColorName, ColorName][] = [
  ['on-primary', 'primary'],
  ['on-danger', 'danger'],
  ['on-warn', 'warn'],
  ['work-text', 'work-bg'],
  ['focus-inner', 'work-bg'],
];
const PALETTES = [
  ['light', LIGHT],
  ['dark', DARK],
] as const;
const pick = (p: Record<string, string>, n: ColorName) => p[n] ?? `missing ${n}`;
const ratio = (a: string, b: string) =>
  /^#[0-9a-f]{6}$/i.test(a) && /^#[0-9a-f]{6}$/i.test(b) ? contrast(a, b) : 0;

/** theme.css の区画（`head` の後の最初の `{…}`）の `--c-<名>` の値。 */
function themeVars(head: string, from = 0): Record<string, string> {
  const i = THEME.indexOf(head, from);
  if (i < 0) throw new Error(`theme.css has no ${head}`);
  const body = THEME.slice(THEME.indexOf('{', i) + 1, THEME.indexOf('}', i));
  const out: Record<string, string> = {};
  for (const m of body.matchAll(/--c-([a-z-]+)\s*:\s*([^;]+);/g)) out[m[1]!] = m[2]!.trim().toUpperCase();
  return out;
}

/** ui/src の CSS（.svelte の style と .css。theme.css を除く）の一番内側の宣言の塊。 */
function cssBlocks(): { file: string; decls: [string, string][] }[] {
  const out: { file: string; decls: [string, string][] }[] = [];
  const add = (file: string, css: string) => {
    for (const m of css.replace(/\/\*[\s\S]*?\*\//g, '').matchAll(/\{([^{}]*)\}/g)) {
      const decls = m[1]!
        .split(';')
        .map((d) => d.trim())
        .filter((d) => d.includes(':'))
        .map(
          (d) => [d.slice(0, d.indexOf(':')).trim(), d.slice(d.indexOf(':') + 1).trim()] as [string, string],
        );
      out.push({ file, decls });
    }
  };
  const walk = (dir: string) => {
    for (const n of readdirSync(dir)) {
      const p = join(dir, n);
      if (statSync(p).isDirectory()) walk(p);
      else if (p.endsWith('.svelte'))
        for (const s of readFileSync(p, 'utf8').matchAll(/<style[^>]*>([\s\S]*?)<\/style>/g))
          add(relative(SRC, p), s[1]!);
      else if (p.endsWith('.css') && p !== join(SRC, 'lib', 'theme.css'))
        add(relative(SRC, p), readFileSync(p, 'utf8'));
    }
  };
  walk(SRC);
  return out;
}

describe('theme colors (第10章 2.3・2.7。ui の段1設計 決め175)', () => {
  it('theme.css holds the values of the table, light, dark and the OS dark setting', () => {
    const upper = (p: Record<string, string>) =>
      Object.fromEntries(Object.entries(p).map(([k, v]) => [k, v.toUpperCase()]));
    const light = themeVars(':root {');
    const dark = { ...light, ...themeVars(":root[data-theme='dark'] {") };
    const system = {
      ...light,
      ...themeVars(":root[data-theme='system'] {", THEME.indexOf('@media (prefers-color-scheme: dark)')),
    };
    expect(light).toEqual(upper(LIGHT));
    expect(dark).toEqual(upper(DARK));
    expect(system).toEqual(upper(DARK));
  });
  it('every text color is 7:1 on bg and surface, borders 3:1, and every colored ground with its text 7:1', () => {
    const bad: string[] = [];
    for (const [name, p] of PALETTES) {
      for (const c of TEXT_COLORS)
        for (const b of BACKGROUNDS) {
          const r = ratio(pick(p, c), pick(p, b));
          if (r < 7) bad.push(`${name} ${c} on ${b} ${r.toFixed(2)}`);
        }
      for (const b of BACKGROUNDS) {
        const r = ratio(pick(p, 'border'), pick(p, b));
        if (r < 3) bad.push(`${name} border on ${b} ${r.toFixed(2)}`);
      }
      for (const [fg, bg] of ON_PAIRS) {
        const r = ratio(pick(p, fg), pick(p, bg));
        if (r < 7) bad.push(`${name} ${fg} on ${bg} ${r.toFixed(2)}`);
      }
    }
    expect(bad).toEqual([]);
  });
  it('the screens set text and ground only in the checked pairs', () => {
    const allowed = new Set([
      ...TEXT_COLORS.flatMap((c) => BACKGROUNDS.map((b) => `${c}/${b}`)),
      ...ON_PAIRS.map(([fg, bg]) => `${fg}/${bg}`),
    ]);
    const bad: string[] = [];
    const seen = new Set<string>();
    for (const { file, decls } of cssBlocks()) {
      const bg = decls
        .find(([k]) => k === 'background' || k === 'background-color')?.[1]
        .match(/^var\(--c-([a-z-]+)\)$/)?.[1];
      const fg = decls.find(([k]) => k === 'color')?.[1].match(/^var\(--c-([a-z-]+)\)$/)?.[1];
      if (bg && fg) seen.add(`${fg}/${bg}`);
      if (bg && fg && !allowed.has(`${fg}/${bg}`)) bad.push(`${file}: ${fg} on ${bg}`);
    }
    expect(bad).toEqual([]);
    // 読みが空振りしていない（主のボタンと warn の札の組を拾う）
    expect([...seen]).toEqual(
      expect.arrayContaining(['on-primary/primary', 'on-danger/danger', 'on-warn/warn']),
    );
  });
  it('components hold no direct color values (2.3)', () => {
    const prop =
      /^(color|background(-color)?|border(-(top|right|bottom|left|block|inline))?(-color)?|outline(-color)?|fill|stroke|box-shadow|text-shadow|caret-color|accent-color|text-decoration(-color)?)$/;
    const literal = /#[0-9a-f]{3,8}\b|\b(rgba?|hsla?)\(|\b(black|white)\b/i;
    const bad: string[] = [];
    for (const { file, decls } of cssBlocks())
      for (const [k, v] of decls)
        if (prop.test(k) && literal.test(v.replace(/var\([^)]*\)/g, ''))) bad.push(`${file}: ${k}: ${v}`);
    expect(bad).toEqual([]);
  });
});

describe('contrast', () => {
  it('matches WCAG reference values', () => {
    expect(contrast('#000000', '#FFFFFF')).toBeCloseTo(21, 1);
    expect(luminance('#FFFFFF')).toBeCloseTo(1, 5);
    expect(luminance('#000000')).toBe(0);
  });
  it('text colors are 7:1 or better on the background (1.4.6), light and dark', () => {
    for (const [name, palette] of [
      ['light', LIGHT],
      ['dark', DARK],
    ] as const) {
      for (const c of TEXT_COLORS) {
        const ratio = contrast(palette[c], palette.bg);
        expect({ name, c, ratio: Math.round(ratio * 10) / 10 }).toSatisfy(
          (x: { ratio: number }) => x.ratio >= 7,
        );
      }
    }
  });
  it('border is 3:1 or better (1.4.11)', () => {
    expect(contrast(LIGHT.border, LIGHT.bg)).toBeGreaterThanOrEqual(3);
    expect(contrast(DARK.border, DARK.bg)).toBeGreaterThanOrEqual(3);
  });
  it('button text on primary and danger is 7:1 or better', () => {
    expect(contrast(LIGHT['on-primary'], LIGHT.primary)).toBeGreaterThanOrEqual(7);
    expect(contrast(DARK['on-primary'], DARK.primary)).toBeGreaterThanOrEqual(7);
    expect(contrast(LIGHT['on-danger'], LIGHT.danger)).toBeGreaterThanOrEqual(7);
    expect(contrast(DARK['on-danger'], DARK.danger)).toBeGreaterThanOrEqual(7);
  });
  it('work screen text and focus ring on the gray background', () => {
    expect(contrast(LIGHT['work-text'], LIGHT['work-bg'])).toBeGreaterThanOrEqual(7);
    expect(contrast(DARK['work-text'], DARK['work-bg'])).toBeGreaterThanOrEqual(7);
    // accent の焦点の枠は明るい表示の work-bg では足りない（第10章 2.3）：だから work-focus を使う
    expect(contrast(LIGHT.accent, LIGHT['work-bg'])).toBeLessThan(3);
    expect(contrast('#FFFFFF', LIGHT['work-bg'])).toBeGreaterThanOrEqual(7);
  });
  it('matches the values written in 第10章 2.3', () => {
    expect(contrast(LIGHT.text, LIGHT.bg)).toBeCloseTo(12.5, 0);
    expect(contrast(LIGHT.primary, LIGHT.bg)).toBeCloseTo(7.2, 0);
    expect(contrast(DARK.primary, DARK.bg)).toBeCloseTo(8.1, 0);
    expect(contrast(LIGHT.border, LIGHT.bg)).toBeCloseTo(3.4, 0);
  });
  it('targets and window minimum (2.7, 3.3)', () => {
    expect(MIN_TARGET_PX).toBe(44);
    expect(MIN_WINDOW).toEqual({ width: 1024, height: 700 });
  });
  // 空白の無い長い字（URL・道・ファイル名・ハッシュ・ハンドルネーム）は欄の幅で折る（第10章 2.7「再配置」。ui の段1設計
  // 決め211。e2e の T-L4-12 で G-16 の URL の行が頁を横に押し広げた）。min-content を変えない break-word
  // 作業の画面の灰色の地は写真を置く所だけ（第10章 2.1・2.3。ui の段1設計 決め224）：灰色の上で7:1に届く字は白だけで、
  // 帯・ナビ・段の表示・欄は通常の地の色の組（2.3 の表）に入れる。e2e の T-L4-14 で段の表示と上の帯のボタンが足りなかった
  it('the grey work ground is only behind photos, and notes directly on it are white', () => {
    const places: string[] = [];
    const walk = (dir: string) => {
      for (const e of readdirSync(dir, { withFileTypes: true })) {
        const p = join(dir, e.name);
        if (e.isDirectory()) walk(p);
        else if (p.endsWith('.svelte') && /\bdata-work\b/.test(readFileSync(p, 'utf8')))
          for (const m of readFileSync(p, 'utf8').matchAll(/<(\w+)\s+([^>]*?)\bdata-work\b/g))
            places.push(`${p.slice(SRC.length + 1)} ${/class="([^"]+)"/.exec(m[2]!)?.[1] ?? m[1]}`);
      }
    };
    walk(SRC);
    expect(places.sort()).toEqual(['editor/Canvas.svelte canvas', 'screens/G09.svelte center']);
    expect(THEME).toMatch(/\[data-work\] > \.note \{\s*color: var\(--c-work-text\);/);
  });

  it('marks and lines drawn over the photo use the two colours of work-focus (1.4.11 on any photo. 決め227)', () => {
    const canvas = readFileSync(join(SRC, 'editor', 'Canvas.svelte'), 'utf8');
    const style = canvas.slice(canvas.indexOf('<style>'));
    const rule = (sel: string) => {
      const i = style.indexOf(`\n  ${sel} {`);
      if (i < 0) throw new Error(`Canvas.svelte has no rule ${sel}`);
      return style.slice(i, style.indexOf('}', i));
    };
    // 塊の枠・選んだ塊・取っ手・選んだ層の印・寄せの線
    for (const sel of ['.block', '.block.sel', '.handle::after', '.layer-sel', '.guide']) {
      const body = rule(sel);
      expect(body, sel).toContain('var(--c-focus-inner)');
      expect(body, sel).toContain('var(--c-focus-outer)');
      expect(body, sel).not.toContain('var(--c-accent)');
    }
    // 白と黒：写真のどの明るさの色に対しても、どちらかが 3:1 以上
    for (const p of [LIGHT, DARK]) {
      let worst = Infinity;
      for (let v = 0; v <= 255; v++) {
        const grey = `#${v.toString(16).padStart(2, '0').repeat(3)}`;
        worst = Math.min(worst, Math.max(contrast(p['focus-inner'], grey), contrast(p['focus-outer'], grey)));
      }
      expect(worst).toBeGreaterThanOrEqual(3);
    }
  });

  it('body breaks long unbreakable strings within the line (1.4.10)', () => {
    const bodies = [...THEME.matchAll(/(?:^|\n)body \{([^}]*)\}/g)].map((m) => m[1]!);
    expect(bodies.some((b) => /overflow-wrap:\s*break-word;/.test(b))).toBe(true);
  });

  // 決め249：確かめの窓の中身が窓より高い時（2.0倍の字・小さい窓）も、窓の箱（role="dialog"）の中で動かして上と下に届く
  // （固定の覆いの中央寄せは上下を見える所の外へ押し出していた）。動かせる箱は窓の中に置き、覆いは動かさない（覆いを動かすと
  // 窓の本文を押した時に窓の外の覆いへ焦点が入る）
  it('confirm dialogs scroll inside the dialog box when taller than the window (1.4.4, 1.4.10)', () => {
    const css = readFileSync(join(import.meta.dirname, '../src/components/ConfirmDialog.svelte'), 'utf8');
    const backdrop = css.match(/\.backdrop \{([^}]*)\}/)?.[1] ?? '';
    const dialog = css.match(/\.dialog \{([^}]*)\}/)?.[1] ?? '';
    expect(dialog).toMatch(/max-height:\s*100%;/);
    expect(dialog).toMatch(/overflow-y:\s*auto;/);
    // 上限は余白を含めた箱の高さ（content-box では余白 24px×2 が乗り、覆いの下の縁を 8px 越えた。HTML の標準の
    // dialog:modal も縁と余白を引いた上限）
    expect(dialog).toMatch(/box-sizing:\s*border-box;/);
    expect(backdrop).not.toMatch(/overflow/);
  });

  // 決め247：道（ファイル・フォルダーの場所）は語でないのでどこでも折る（Windows の `\` は UAX #14 で折れ目にならず、
  // flex・grid の項を押し広げる。e2e（windows）の T-L4-12 の G-14 の外れ）。道を出す要素は全部 `.path` を持つ
  it('file paths shown on screens break anywhere (1.4.10)', () => {
    const rule = THEME.match(/(?:^|\n)\.path \{([^}]*)\}/)?.[1] ?? '';
    expect(rule).toMatch(/overflow-wrap:\s*anywhere;/);
    expect(rule).toMatch(/min-width:\s*0;/);
    const src = (f: string) => readFileSync(join(import.meta.dirname, '../src', f), 'utf8');
    const shown: [string, RegExp][] = [
      ['screens/G14.svelte', /class="note path"\s+data-testid="g14-image-file">\{imageFile\}/],
      ['screens/G14.svelte', /<li class="note path" data-testid="g14-shot">\{s\}<\/li>/],
      ['screens/G14.svelte', /<span class="note path">\{wacz\}<\/span>/],
      ['screens/G13.svelte', /<span class="note path">\{path\}<\/span>/],
      ['screens/G11.svelte', /<span class="grow note path" data-testid="g11-output-dir">\{d\}<\/span>/],
      ['screens/G05.svelte', /<span class="note path">\{c\.dest\.path\}<\/span>/],
      ['screens/G05.svelte', /<span class="note path">\{d\.path\}<\/span>/],
      ['screens/G12.svelte', /<span lang="en" class="path">\{f\.path\}<\/span>/],
      ['screens/G22.svelte', /<p class="note path">\{crash\.dir\}<\/p>/],
      ['components/WipeFailed.svelte', /<code class="path">\{path\}<\/code>/],
    ];
    for (const [f, re] of shown) expect(src(f), `${f} ${re}`).toMatch(re);
  });
});
