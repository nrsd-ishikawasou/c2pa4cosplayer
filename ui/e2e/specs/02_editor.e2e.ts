// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 流れ2（第10章 2.4）：画像編集 G-25（テンプレートに文字の層を足して保存）。T-L4-02。
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';

import { browser, expect } from '@wdio/globals';

import { boot, dataDir, tid, waitScreen } from '../helpers/app.ts';
import { assertTargets, measureTargets } from '../helpers/targets.ts';
import { PASSPHRASE } from '../helpers/user.ts';

describe('流れ2 画像編集', () => {
  it('文字の層を足して保存すると template.json が書き換わる', async () => {
    await boot(PASSPHRASE);
    await waitScreen('G07');
    await tid('g07-make-signature').click();
    await waitScreen('G25');
    await tid('g25-add-text').waitForClickable();
    const tdir = join(dataDir(), 'templates');
    const before = new Map(
      readdirSync(tdir).map((d) => [d, statSync(join(tdir, d, 'template.json')).mtimeMs]),
    );
    await tid('g25-add-text').click();
    await tid('g25-save').click();
    await browser.waitUntil(
      () => readdirSync(tdir).some((d) => statSync(join(tdir, d, 'template.json')).mtimeMs !== before.get(d)),
      { timeout: 30_000, timeoutMsg: 'template.json was not rewritten' },
    );
    const changed = readdirSync(tdir).find(
      (d) => statSync(join(tdir, d, 'template.json')).mtimeMs !== before.get(d),
    )!;
    const tpl = JSON.parse(readFileSync(join(tdir, changed, 'template.json'), 'utf8')) as {
      blocks: { layers: { kind: string }[] }[];
    };
    expect(tpl.blocks.flatMap((b) => b.layers).filter((l) => l.kind === 'text').length).toBeGreaterThan(0);
    // 層を足した後に右に出る編集の道具の的も測る（ui の段1設計 決め185）
    await measureTargets('G25');
    await tid('nav-G07').click();
    await waitScreen('G07');
  });

  it('的は44×44 CSS 画素以上（第10章 2.7）', assertTargets);
});
