// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 流れ4（第10章 2.4）：転載の登録 G-14 → G-16（手元の HTTP サーバーの転載のページ。時刻証明は保留のまま）。T-L4-04。
import { existsSync, readdirSync } from 'node:fs';
import { join } from 'node:path';

import { $, browser, expect } from '@wdio/globals';

import { boot, currentScreen, dataDir, tid, waitScreen } from '../helpers/app.ts';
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
    // 押す物が窓の下にはみ出していると中心が画面の外になり押せない → 見える所まで送る
    await tid('g14-register').scrollIntoView({ block: 'center', behavior: 'instant' });
    await browser.pause(300);
    await tid('g14-register').click();
    // 初回だけ「ページの記録を取る」の確かめの窓（第10章 3.6。ui 段2設計の G-14）→ 取る
    await tid('dialog-capture').waitForClickable({ timeout: 10_000 });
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
  });
});
