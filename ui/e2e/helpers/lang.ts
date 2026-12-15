// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// e2e の画面の言語（ui の段1設計 決め209）。第10章 5「英語の長さで崩れないことを確かめる」ため、CI は e2e（linux）を
// 日本語、dist（linux）の AppImage を英語、e2e（windows）を中国語で流す（試験の設計書 04「L4 の言語」）。spec は画面の
// 字に頼らず、字が要る所はここから引く。
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

export type Lang = 'ja' | 'en' | 'zh';

/** 環境変数 `E2E_LANG`（無ければ ja）。設定の記録 `device.display.language` の値と同じ字（G-20 の選択肢）。 */
export const E2E_LANG: Lang = (() => {
  const v = process.env.E2E_LANG ?? 'ja';
  if (v !== 'ja' && v !== 'en' && v !== 'zh') throw new Error(`E2E_LANG must be ja, en or zh: ${v}`);
  return v;
})();

const messages = JSON.parse(
  readFileSync(join(import.meta.dirname, '..', '..', '..', 'i18n', `${E2E_LANG}.json`), 'utf8'),
) as Record<string, string>;

/** 文言のファイルの文（差し込みの `{…}` はそのまま）。 */
export function message(key: string): string {
  const m = messages[key];
  if (m === undefined) throw new Error(`no message ${key} in ${E2E_LANG}.json`);
  return m;
}

/** 文の差し込み（`{…}`）の外の最も長い字。画面の字を XPath の contains で探す時に使う。 */
export function longestLiteral(key: string): string {
  const parts = message(key)
    .split(/\{[^}]*\}/)
    .map((s) => s.trim())
    .sort((a, b) => b.length - a.length);
  return parts[0] ?? '';
}

/** この端末の記録を消す確かめの語（app-client の `wipe::confirm_word` と同じ。tools/tests の test_ci が比べる）。 */
export const CONFIRM_WORD: Record<Lang, string> = { ja: '消す', zh: '删除', en: 'Delete' };
