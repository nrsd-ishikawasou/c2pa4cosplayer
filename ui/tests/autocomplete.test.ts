// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 入力の目的の印（WCAG 1.3.5。第10章 2.7「規格」。ui の段1設計 決め217）：利用者自身の情報を集める欄は、WCAG 2.2 の
// 第7節（Input Purposes）の目的を autocomplete で示す。ハンドルネームは nickname（"Casual name, screen name, handle"）。
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';

const SRC = join(__dirname, '..', 'src');

/** ui/src の .svelte の `<Field … />` の塊（id と autocomplete と type）。 */
function fields(): { file: string; id: string; autocomplete: string | null; type: string | null }[] {
  const out: { file: string; id: string; autocomplete: string | null; type: string | null }[] = [];
  const walk = (dir: string) => {
    for (const e of readdirSync(dir, { withFileTypes: true })) {
      const p = join(dir, e.name);
      if (e.isDirectory()) walk(p);
      else if (p.endsWith('.svelte')) {
        const text = readFileSync(p, 'utf8');
        for (const m of text.matchAll(/<Field\b[\s\S]*?\/>/g)) {
          const block = m[0];
          const id = /\bid=(?:"([^"]+)"|\{`([^`]+)`\}|\{([^}]+)\})/.exec(block);
          out.push({
            file: p.slice(SRC.length + 1),
            id: id ? (id[1] ?? id[2] ?? id[3] ?? '') : '',
            autocomplete: /\bautocomplete="([^"]+)"/.exec(block)?.[1] ?? null,
            type: /\btype="([^"]+)"/.exec(block)?.[1] ?? null,
          });
        }
      }
    }
  };
  walk(SRC);
  return out;
}

describe('input purposes (WCAG 1.3.5。決め217)', () => {
  it('fields that collect information about the user name their purpose', () => {
    const all = fields();
    const expected: [string, string, string][] = [
      ['screens/G03.svelte', 'handle', 'nickname'],
      ['screens/G03.svelte', 'pp1', 'new-password'],
      ['screens/G03.svelte', 'pp2', 'new-password'],
      ['screens/G03.svelte', 'acc-${i}', 'url'],
      ['screens/G01.svelte', 'g01-pp1', 'new-password'],
      ['screens/G01.svelte', 'g01-pp2', 'new-password'],
      ['screens/G05.svelte', 'bk-unlock', 'current-password'],
      ['screens/G05.svelte', 'bk-pp', 'new-password'],
      ['screens/G05.svelte', 'bk-pp2', 'new-password'],
      ['App.svelte', 'startup-passphrase', 'current-password'],
      ['components/OsPasswordDialog.svelte', 'os-password', 'current-password'],
      ['screens/G06.svelte', 'rs-pp', 'current-password'],
      ['screens/G20.svelte', 'rk-pp', 'new-password'],
      ['screens/G20.svelte', 'rk-pp2', 'new-password'],
      ['screens/G20.svelte', 'tsa-user', 'username'],
      ['screens/G20.svelte', 'tsa-pass', 'current-password'],
      ['screens/G16.svelte', 'bf-name', 'name'],
    ];
    for (const [file, id, token] of expected) {
      const f = all.find((x) => x.file === file && x.id === id);
      expect(f, `${file} ${id}`).toBeDefined();
      expect(f!.autocomplete, `${file} ${id}`).toBe(token);
    }
  });

  // 認証の手立て（WCAG 3.3.8・3.3.9。ui の段1設計 決め222）：合言葉は貼り付けと合言葉の管理の道具で入れられる。貼り付けを
  // 止める受けをどの源にも置かない
  it('no source blocks pasting into inputs', () => {
    const BLOCK = /\bonpaste\s*=|addEventListener\(\s*['"]paste['"]/;
    expect(BLOCK.test('<input onpaste={(e) => e.preventDefault()} />')).toBe(true);
    expect(BLOCK.test("el.addEventListener('paste', stop)")).toBe(true);
    const found: string[] = [];
    const walk = (dir: string) => {
      for (const e of readdirSync(dir, { withFileTypes: true })) {
        const p = join(dir, e.name);
        if (e.isDirectory()) walk(p);
        else if (/\.(svelte|ts)$/.test(p) && BLOCK.test(readFileSync(p, 'utf8')))
          found.push(p.slice(SRC.length + 1));
      }
    };
    walk(SRC);
    expect(found).toEqual([]);
  });

  it('every password field says whether it is a new or the current password', () => {
    const passwords = fields().filter((f) => f.type === 'password');
    expect(passwords.length).toBeGreaterThanOrEqual(13);
    for (const f of passwords)
      expect(['new-password', 'current-password'], `${f.file} ${f.id}`).toContain(f.autocomplete);
  });
});
