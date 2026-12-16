// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// manifest の版の組み合わせ（P-14 の段1設計 決め23）：MV3 で background に scripts（Firefox）と service_worker（Chrome）の
// 両方を書く時、Chrome は 121 より前は拡張を読み込まず、Firefox は 121 より前は背景の頁を起こさない（MDN の
// manifest.json/background の「Browser support」）。両方の最低の版を 121 以上にする。

import { describe, it, expect } from 'vitest';
import { readFileSync } from 'node:fs';

const manifest = JSON.parse(readFileSync(new URL('../manifest.json', import.meta.url), 'utf8'));
const major = (v) => Number(String(v).split('.')[0]);

describe('manifest', () => {
  it('both background keys need Chrome 121 and Firefox 121 or later', () => {
    expect(manifest.manifest_version).toBe(3);
    const bg = manifest.background;
    expect(Array.isArray(bg.scripts) && typeof bg.service_worker === 'string').toBe(true);
    expect(major(manifest.minimum_chrome_version)).toBeGreaterThanOrEqual(121);
    expect(major(manifest.browser_specific_settings.gecko.strict_min_version)).toBeGreaterThanOrEqual(121);
  });
});
