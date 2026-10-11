// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 文言（第10章 5）。ICU MessageFormat の JSON（i18n/<lang>.json。P-4）。鍵は `<画面>.<部品>.<役割>`。段1設計 4。

import IntlMessageFormat from 'intl-messageformat';
import ja from '../../../i18n/ja.json';
import zh from '../../../i18n/zh.json';
import en from '../../../i18n/en.json';
import type { Lang } from '$lib/lang';

export type Messages = Record<string, string>;

export const MESSAGES: Record<Lang, Messages> = {
  ja: ja as Messages,
  zh: zh as Messages,
  en: en as Messages,
};

/** `lang` 属性（BCP 47）。 */
export const LANG_ATTR: Record<Lang, string> = { ja: 'ja', zh: 'zh-Hans', en: 'en' };
/** Intl の地域。 */
export const LOCALE: Record<Lang, string> = { ja: 'ja-JP', zh: 'zh-Hans-CN', en: 'en-US' };

/** OS の言語から既定を選ぶ（ja、zh で始まる物、他は en）。 */
export function defaultLang(navigatorLanguage: string | undefined): Lang {
  const l = (navigatorLanguage ?? '').toLowerCase();
  if (l.startsWith('ja')) return 'ja';
  if (l.startsWith('zh')) return 'zh';
  return 'en';
}

export function asLang(code: string | null | undefined): Lang {
  return defaultLang(code ?? undefined);
}

const cache = new Map<string, IntlMessageFormat>();

/** 文を当てる。無い鍵は鍵をそのまま返す（試験で鍵の有無を確かめる）。 */
export function translate(lang: Lang, key: string, args: Record<string, unknown> = {}): string {
  const msg = MESSAGES[lang][key];
  if (msg === undefined) return key;
  const ck = `${lang}\u0000${key}`;
  let f = cache.get(ck);
  if (!f) {
    try {
      f = new IntlMessageFormat(msg, LOCALE[lang]);
    } catch {
      return msg;
    }
    cache.set(ck, f);
  }
  try {
    const out = f.format(args);
    return Array.isArray(out) ? out.join('') : String(out);
  } catch {
    return msg;
  }
}

export function hasKey(lang: Lang, key: string): boolean {
  return MESSAGES[lang][key] !== undefined;
}

/** `err.<番号>` の4つ（第10章 6.3）。 */
export function errorParts(
  lang: Lang,
  number: string,
): { what: string; safe: string; next: string; number: string } {
  return {
    what: translate(lang, `err.${number}.what`),
    safe: translate(lang, `err.${number}.safe`),
    next: translate(lang, `err.${number}.next`),
    number,
  };
}

/** 全文の ICU の構文を確かめる（試験と CI）。壊れた鍵を返す。 */
export function brokenMessages(lang: Lang): string[] {
  const out: string[] = [];
  for (const [k, v] of Object.entries(MESSAGES[lang])) {
    try {
      new IntlMessageFormat(v, LOCALE[lang]);
    } catch {
      out.push(k);
    }
  }
  return out;
}
