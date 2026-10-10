// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 第11章 4.2 の［要実測］：中心が組む定型の文（core.*）を intl-messageformat で組み、JSON（言語 → 鍵 → 文）を標準出力に出す。
// Rust 側（core-common の試験 i18n_crosscheck_dump）と tools/i18n_crosscheck.py が比べる。引数の規則は両側で同じ。
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import IntlMessageFormat from 'intl-messageformat';

const here = dirname(fileURLToPath(import.meta.url));
const I18N = join(here, '..', '..', 'i18n');
const LOCALE = { ja: 'ja-JP', zh: 'zh-Hans-CN', en: 'en-US' };
const NUMERIC = new Set(['n', 'count', 'total', 'days', 'remaining', 'matched', 'items']);

function sampleArgs(msg) {
  const args = {};
  const re = /\{([A-Za-z0-9_]+)/g;
  let m;
  while ((m = re.exec(msg))) args[m[1]] = NUMERIC.has(m[1]) ? '3' : 'x';
  return args;
}

const out = {};
for (const lang of Object.keys(LOCALE)) {
  const d = JSON.parse(readFileSync(join(I18N, `${lang}.json`), 'utf8'));
  out[lang] = {};
  for (const [k, v] of Object.entries(d)) {
    if (!k.startsWith('core.') || typeof v !== 'string') continue;
    out[lang][k] = new IntlMessageFormat(v, LOCALE[lang]).format(sampleArgs(v));
  }
}
process.stdout.write(JSON.stringify(out, null, 2) + '\n');
