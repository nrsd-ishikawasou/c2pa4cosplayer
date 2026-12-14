// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 流れ4（第10章 2.4）：転載の登録 G-14 → G-16（手元の HTTP サーバーの転載のページ。時刻証明は保留のまま）。T-L4-04。
import { existsSync, readdirSync } from 'node:fs';
import { join } from 'node:path';

import { $, browser, expect } from '@wdio/globals';

import { boot, currentScreen, dataDir, tid, waitScreen } from '../helpers/app.ts';
import { assertTargets, measureTargets } from '../helpers/targets.ts';
import { PASSPHRASE } from '../helpers/user.ts';
import { REPOST_URL } from '../helpers/site.ts';

describe('流れ4 転載の登録', () => {
  it('URL だけで登録でき、事件のフォルダーができる', async () => {
    await boot(PASSPHRASE);
    await waitScreen('G07');
    await tid('g07-register').click();
    await waitScreen('G14');
    await tid('g14-url').setValue(REPOST_URL);
    await tid('g14-register').waitForEnabled();
    // 窓の下にはみ出した物は、click の差し替えが押す前に真ん中へ送る（helpers/app.ts の installClickGuard。ui の決め172）
    await tid('g14-register').click();
    // 初回だけ「ページの記録を取る」の確かめの窓（第10章 3.6。ui 段2設計の G-14）→ 取る
    await tid('dialog-capture').waitForClickable({ timeout: 10_000 });
    // 確かめの窓（部品の一覧。第10章 2.6）の的を、開いている間に測る（ui の段1設計 決め179）
    await measureTargets('G14');
    await tid('dialog-capture').click();
    // G-16 が開くか、失敗の表示が出るまで待つ（失敗なら番号を出して落とす）
    await browser.waitUntil(
      async () => (await currentScreen()) === 'G16' || (await $('[data-testid="error-view"]').isExisting()),
      { timeout: 120_000, timeoutMsg: 'neither G16 nor an error appeared' },
    );
    if ((await currentScreen()) !== 'G16') {
      const n = await $('[data-testid="error-view"]').getAttribute('data-number');
      throw new Error(`register_case failed: ${n}`);
    }
    await tid('g16-case-id').waitForExist({ timeout: 30_000 });
    const id = await tid('g16-case-id').getText();
    expect(id.length).toBeGreaterThan(0);
    const dir = join(dataDir(), 'cases', id);
    expect(existsSync(dir)).toBe(true);
    expect(readdirSync(dir).length).toBeGreaterThan(0);
    // G-16 は waitScreen を通さずに着くので、ここで的を測る。続けて G-17（対処の案内）と G-15（転載の一覧）も開く
    // （ui の段1設計 決め174 の (c)）
    await measureTargets('G16');
    await tid('g16-act').click();
    await waitScreen('G17');
    await tid('nav-G15').click();
    await waitScreen('G15');
  });

  it('的は44×44 CSS 画素以上（第10章 2.7）', assertTargets);
});
