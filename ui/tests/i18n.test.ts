// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// T-L3-02（文言）。

// 文言（第10章 5・6.3、第1章 10.3）：3言語の鍵の集合、ICU の構文、台帳の全番号、設定の全鍵、画面が使う鍵。
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { MESSAGES, brokenMessages, defaultLang, errorParts, hasKey, translate } from '../src/lib/i18n';
import { ABBREVIATIONS } from '../src/lib/abbreviations';
import type { Lang } from '../src/lib/lang';

const ROOT = join(__dirname, '..', '..');
const LANGS: Lang[] = ['ja', 'zh', 'en'];

function walk(dir: string, out: string[] = []): string[] {
  for (const e of readdirSync(dir)) {
    const p = join(dir, e);
    // 組み立ての出力（cargo の target、npm の node_modules）は字句の元でない。歩くと時間切れになる
    if (e === 'target' || e === 'node_modules') continue;
    if (statSync(p).isDirectory()) walk(p, out);
    else if (/\.(svelte|ts|rs)$/.test(e)) out.push(p);
  }
  return out;
}

describe('message files', () => {
  // 略語の一覧（G-22）の並びと文言の鍵 `abbr.*` は同じ（WCAG 3.1.4 の G62。ui の決め201）
  it('the abbreviation list of G-22 shows every abbr.* message', () => {
    const keys = Object.keys(MESSAGES.ja)
      .filter((k) => k.startsWith('abbr.'))
      .map((k) => k.slice('abbr.'.length))
      .sort();
    expect([...ABBREVIATIONS].map((a) => a.toLowerCase()).sort()).toEqual(keys);
  });
  it('have the same key set in all three languages', () => {
    const ja = Object.keys(MESSAGES.ja).sort();
    for (const l of ['zh', 'en'] as const) {
      const other = Object.keys(MESSAGES[l]).sort();
      const missing = ja.filter((k) => !other.includes(k));
      const extra = other.filter((k) => !ja.includes(k));
      expect({ lang: l, missing, extra }).toEqual({ lang: l, missing: [], extra: [] });
    }
  });
  it('every message parses as ICU MessageFormat', () => {
    for (const l of LANGS) expect({ lang: l, broken: brokenMessages(l) }).toEqual({ lang: l, broken: [] });
  });
  // ui の決め89（第10章 5 の用語の統一）：文言の中で「」で引く画面の名は、画面が出す名（どこかの文言の値か、その始まり）
  // と同じ字。外の名（他のアプリ・拡張の部品）、字句、利用者が告知に書く字は決まった一覧。
  it('screen names quoted in messages are the names the screens show', () => {
    // 外の名：Instagram の部品、ブラウザの拡張の釦、告知コードの頭と道の字句、利用者が告知に書く字、外の検証サイトの表示
    const outside: Record<Lang, string[]> = {
      ja: [
        'プロフィールを編集',
        '証拠を残す',
        'NRSD-',
        '..',
        '旧コード（今日の日付まで）',
        '古いコードは今日以降使わない',
        'Valid（改ざんはないが、署名者は保証されていない）',
        // ブラウザのページ全体の画面の記録の機能の名（第6章 2.2.2。ui の決め103）
        'ページ全体を保存',
        'フルサイズのスクリーンショット',
      ],
      en: [
        'Keep evidence',
        'Edit profile',
        '..',
        "old code (until today's date)",
        'the old code is not used from today on',
        'Save full page',
        'Capture full size screenshot',
      ],
      zh: [
        '编辑主页',
        '保存证据',
        '..',
        '旧码（到今天为止）',
        '旧码自今日起不再使用',
        'Valid（未被篡改，但签名者未经担保）',
        '保存整个页面',
        '截取完整尺寸的屏幕截图',
      ],
    };
    const quote: Record<Lang, RegExp> = {
      ja: /「([^」{}]{1,40})」/g,
      en: /[“"]([^”"{}]{1,40})[”"]/g,
      zh: /[“「]([^”」{}]{1,40})[”」]/g,
    };
    const bad: string[] = [];
    for (const l of LANGS) {
      const values = Object.values(MESSAGES[l]).map((v) => v.trim());
      for (const [k, v] of Object.entries(MESSAGES[l]))
        for (const q of v.matchAll(quote[l])) {
          const name = q[1]!;
          if (outside[l].includes(name) || values.some((x) => x === name || x.startsWith(name))) continue;
          bad.push(`${l} ${k}: ${name}`);
        }
    }
    expect(bad).toEqual([]);
  });
  // ui の決め91・92：用語集（第10章 5「用語の統一」。`glossary.<名>.term`）の語を含む文言は、英中も用語集の語を使う
  // （英語は大文字小文字と、複合の形の `-` を区別しない。中国語は字と漢字の間の空白を区別しない）
  it('glossary words are used in every language', () => {
    const ja = MESSAGES.ja as Record<string, string>;
    const en = MESSAGES.en as Record<string, string>;
    const zh = MESSAGES.zh as Record<string, string>;
    const names = Object.keys(ja)
      .filter((k) => k.startsWith('glossary.') && k.endsWith('.term'))
      .map((k) => k.slice('glossary.'.length, -'.term'.length));
    const bad: string[] = [];
    for (const n of names) {
      const key = `glossary.${n}.term`;
      const [jaTerm, enTerm, zhTerm] = [ja[key]!, en[key]!.toLowerCase(), zh[key]!];
      for (const [k, v] of Object.entries(ja)) {
        if (k.startsWith('glossary.') || !v.includes(jaTerm)) continue;
        if (!(en[k] ?? '').toLowerCase().replaceAll('-', ' ').includes(enTerm))
          bad.push(`en ${k}: ${enTerm}`);
        if (!(zh[k] ?? '').replaceAll(' ', '').includes(zhTerm.replaceAll(' ', '')))
          bad.push(`zh ${k}: ${zhTerm}`);
      }
    }
    expect(bad).toEqual([]);
  });
  it('keys are lower-case letters, digits, dots, underscores and hyphens (第10章 5)', () => {
    for (const k of Object.keys(MESSAGES.ja))
      // 外の識別子をそのままの綴りで鍵に持つ物は例外（C2PA の検証の状態の番号 `core.sign.status.<番号>` は
      // 第3章 10.2 の表の番号。core-sign の段2設計 項11）
      expect(k).toMatch(
        /^[a-z0-9_.-]+$|^err\.[A-Z]{3}-\d{3}\.(what|safe|next)$|^settings\.[a-z_.]+\.[A-Za-z0-9_]+$|^existing\.[A-Za-z]+$|^g11\.issue\.[A-Za-z]+$|^layout_issue\.[A-Za-z]+$|^country\.[A-Z]{2}$|^timestamp_state\.[a-z_]+$|^scope\.[A-Z]\d\.[a-z]+$|^core\.sign\.status\.[A-Za-z.]+$/,
      );
  });
  it('has what/safe/next for every number in dev/errors.yaml', () => {
    const yaml = readFileSync(join(ROOT, 'dev', 'errors.yaml'), 'utf8');
    const numbers = [...yaml.matchAll(/^ {2}- number: ([A-Z]{3}-\d{3})/gm)].map((m) => m[1]!);
    expect(numbers.length).toBeGreaterThan(100);
    for (const l of LANGS) {
      const missing = numbers.flatMap((n) =>
        ['what', 'safe', 'next'].filter((p) => !hasKey(l, `err.${n}.${p}`)).map((p) => `${n}.${p}`),
      );
      expect({ lang: l, missing }).toEqual({ lang: l, missing: [] });
    }
  });
  it('has label/help for every settings key of core-store (KEYS)', () => {
    const rs = readFileSync(join(ROOT, 'dev', 'src', 'core-store', 'src', 'defaults.rs'), 'utf8');
    const block = rs.slice(rs.indexOf('pub const KEYS'));
    const keys = [...block.slice(0, block.indexOf('];')).matchAll(/"([a-z_.]+)"/g)].map((m) => m[1]!);
    expect(keys.length).toBeGreaterThanOrEqual(20);
    for (const l of LANGS) {
      const missing = keys.flatMap((k) =>
        ['label', 'help'].filter((p) => !hasKey(l, `settings.${k}.${p}`)).map((p) => `${k}.${p}`),
      );
      expect({ lang: l, missing }).toEqual({ lang: l, missing: [] });
    }
  });
  it('has help title/body for every screen G-01〜G-25', () => {
    for (let i = 1; i <= 25; i++) {
      const g = `help.g_${String(i).padStart(2, '0')}`;
      for (const l of LANGS) {
        expect(hasKey(l, `${g}.title`)).toBe(true);
        expect(hasKey(l, `${g}.body`)).toBe(true);
      }
    }
  });
  it('contains every literal key the screens use', () => {
    const used = new Set<string>();
    for (const f of walk(join(__dirname, '..', 'src'))) {
      const s = readFileSync(f, 'utf8');
      for (const m of s.matchAll(/\bt\(\s*'([^']+)'/g)) used.add(m[1]!);
    }
    expect(used.size).toBeGreaterThan(400);
    const missing = [...used].filter((k) => !hasKey('ja', k));
    expect(missing).toEqual([]);
  });
  it('contains the notice keys the Rust crates emit', () => {
    const kinds = new Set<string>();
    for (const f of walk(join(ROOT, 'dev', 'src'))) {
      if (!f.endsWith('.rs') || f.includes('tests')) continue;
      const rs = readFileSync(f, 'utf8');
      for (const m of rs.matchAll(/"notice\.([a-z0-9_]+)"/g)) kinds.add(m[1]!);
    }
    expect(kinds.size).toBeGreaterThan(15);
    for (const k of kinds) {
      expect(hasKey('ja', `notice.${k}.text`)).toBe(true);
      expect(hasKey('ja', `notice_kind.${k}`)).toBe(true);
    }
  });
  // 第10章 5「画面に文字を直書きしない」「日付・数値の表記は CLDR の地域のデータ（Intl）による」（ui の決め117。(37)）：
  // 画面の源の注釈の外に全角の記号（区切り・名と値・括弧・範囲・並べ）を書かない。言語の選びの自称の行は除く。
  it('screens do not hard-code full-width punctuation', () => {
    const bad: string[] = [];
    for (const f of walk(join(__dirname, '..', 'src'))) {
      if (!/\.(svelte|ts)$/.test(f)) continue;
      const text = readFileSync(f, 'utf8')
        .replace(/<!--[\s\S]*?-->/g, (m) => m.replace(/[^\n]/g, ''))
        .replace(/\/\*[\s\S]*?\*\//g, (m) => m.replace(/[^\n]/g, ''))
        .replace(/\/\/.*$/gm, '');
      text.split('\n').forEach((line, i) => {
        if (/label: '(日本語|简体中文)'/.test(line)) return;
        if (/[・：、（）〜]/.test(line)) bad.push(`${f}:${i + 1} ${line.trim()}`);
      });
    }
    expect(bad).toEqual([]);
  });
  // ui の決め98 (b)：中心が選んで画面へ返す鍵（第10章 5 の `core.<ブロック>.<名>`、`*_key` の欄）も文言にある。
  // 知らせと履歴の段の名だけを見ていたので、G-22 の `feedback.privacy`（文言に無く鍵の字が出た）を見逃した
  it('contains the keys the Rust crates return to screens', () => {
    const found = new Map<string, string>();
    for (const f of walk(join(ROOT, 'dev', 'src'))) {
      if (!f.endsWith('.rs') || /[\\/]tests[\\/]|[\\/]tests\.rs$|[\\/]testing\.rs$/.test(f)) continue;
      const rs = readFileSync(f, 'utf8');
      // 末尾がピリオドの前置き（format! に渡す物）は集めない
      for (const m of rs.matchAll(/"(core\.[a-z0-9_]+(?:\.[a-z0-9_]+)+)"/g)) found.set(m[1]!, f);
      for (const m of rs.matchAll(/\b[a-z_]*_key:\s*"([^"]+)"/g)) found.set(m[1]!, f);
    }
    expect(found.size).toBeGreaterThan(10);
    const missing = [...found].filter(([k]) => !hasKey('ja', k)).map(([k, f]) => `${k} (${f})`);
    expect(missing).toEqual([]);
  });
  // ui の決め96 の UV20（第10章 2.7 の「言語」：全画面の要素の `lang` を CI で確かめる。第10章 5 の BCP 47、中国語は
  // zh-Hans）：画面の動的な `lang={…}` は LANG_ATTR か langAttr() を通す
  it('dynamic lang attributes go through LANG_ATTR', () => {
    const found: string[] = [];
    for (const f of walk(join(__dirname, '..', 'src'))) {
      if (!f.endsWith('.svelte')) continue;
      const s = readFileSync(f, 'utf8');
      for (const m of s.matchAll(/\blang=\{([^}]*)\}/g)) found.push(`${m[1]} (${f})`);
    }
    expect(found.length).toBeGreaterThan(0);
    expect(found.filter((x) => !/LANG_ATTR\[|langAttr\(\)/.test(x))).toEqual([]);
  });
  it('contains the history step labels core-work emits', () => {
    const rs =
      readFileSync(join(ROOT, 'dev', 'src', 'core-work', 'src', 'editor.rs'), 'utf8') +
      readFileSync(join(ROOT, 'dev', 'src', 'core-work', 'src', 'history.rs'), 'utf8');
    const labels = new Set([...rs.matchAll(/"(core\.work\.step\.[a-z_]+)"/g)].map((m) => m[1]!));
    expect(labels.size).toBeGreaterThan(10);
    for (const k of labels) expect(hasKey('ja', k)).toBe(true);
  });
});

describe('translate', () => {
  it('formats ICU arguments and returns the key when missing', () => {
    expect(translate('ja', 'g07.photos', { n: 3 })).toBe('3 枚');
    expect(translate('en', 'g07.photos', { n: 3 })).toBe('3 photos');
    expect(translate('ja', 'nope.key')).toBe('nope.key');
  });
  it('error parts are the four fields (第10章 DD-10-8)', () => {
    const p = errorParts('ja', 'STO-006');
    expect(p.number).toBe('STO-006');
    expect(p.what.length).toBeGreaterThan(5);
    expect(p.safe.length).toBeGreaterThan(5);
    expect(p.next.length).toBeGreaterThan(5);
  });
  it('default language follows the OS language', () => {
    expect(defaultLang('ja-JP')).toBe('ja');
    expect(defaultLang('zh-CN')).toBe('zh');
    expect(defaultLang('zh-Hant-TW')).toBe('zh');
    expect(defaultLang('fr-FR')).toBe('en');
    expect(defaultLang(undefined)).toBe('en');
  });
});
