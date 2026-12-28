// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 流れ1（第10章 2.4）：初回の入力と告知の掲示 G-01 → G-02 → G-03 → G-04 → G-07。T-L4-01。
import { existsSync } from 'node:fs';
import { join } from 'node:path';

import { $, browser, expect } from '@wdio/globals';

import { dataDir, enterMinWindow, measureAll, tid, waitScreen } from '../helpers/app.ts';
import { CAP_MS, QUIET_MS, settlePage } from '../helpers/settle.ts';
import { assertTargets } from '../helpers/targets.ts';
import { ACCOUNT, HANDLE, LONG_HANDLE, PASSPHRASE } from '../helpers/user.ts';

describe('流れ1 初回の入力と告知の掲示', () => {
  it('G-01 から G-04 を通り、署名の情報が記録の場所に残る', async () => {
    // 最初の画面から最小の窓で測る（T-L4-12。ui の段1設計 決め205 (a)）
    await $('[data-testid="app"]').waitForExist({ timeout: 90_000 });
    await enterMinWindow();
    await waitScreen('G01', 90_000);
    // 本システムが守るもの・守らないもの（3つの点と原作の権利の節。R-10-4-1。ui の段1設計 決め240）
    expect(await tid('g01-points').$$('li').length).toBe(3);
    expect((await tid('g01-original').getText()).trim()).not.toBe('');
    await tid('g01-understood').click();
    await tid('g01-start').click();
    await waitScreen('G02');
    // 同意の前に規約の本文が見える（R-10-4-1）
    await tid('g02-terms').waitForExist({ timeout: 30_000 });
    expect((await tid('g02-terms').getText()).trim()).not.toBe('');
    await tid('g02-agree').click();
    await waitScreen('G03');
    // 誤りの状態も測りの標本にする（T-A-02。ui の段1設計 決め239）：上限を1字超えるハンドルネームで欄を離れると、欄の
    // 横に誤りの文が出る（INP-010）。正しい値に直して誤りの文が消えてから進む
    const leaveField = () => browser.execute(() => (document.activeElement as HTMLElement | null)?.blur());
    const handleError = async () => (await $('#handle-err').getText()).trim();
    await tid('g03-handle').setValue(LONG_HANDLE + 'x');
    await leaveField();
    await browser.waitUntil(async () => (await handleError()) !== '', {
      timeout: 30_000,
      timeoutMsg: 'G-03 did not show the error of a too long handle',
    });
    await measureAll('G03');
    await tid('g03-handle').setValue(HANDLE);
    await leaveField();
    await browser.waitUntil(async () => (await handleError()) === '', {
      timeout: 30_000,
      timeoutMsg: 'the error of the handle did not clear',
    });
    // Secret Service の無い Linux だけ合言葉の欄が出る（第10章 G-03）
    if (await tid('g03-pp1').isExisting()) {
      await tid('g03-pp1').setValue(PASSPHRASE);
      await tid('g03-pp2').setValue(PASSPHRASE);
    }
    await tid('g03-role-cosplayer').click();
    await tid('g03-account-1').setValue(ACCOUNT);
    // 欄を離れた時の確かめ（G03.svelte の onblur）で、主な投稿先でない告知先には注が出て下の物が動く。押す前に離れて
    // 落ち着くのを待つ（WebKitWebDriver は押す最中に動いた物に何も起こさない。CLAUDE.local.md 8.7。P-9 の段1設計 決め52）
    await leaveField();
    await browser.execute(settlePage, QUIET_MS, CAP_MS);
    await tid('g03-create').click();
    await waitScreen('G04', 60_000);
    const code = await tid('g04-code').getText();
    expect(code).toMatch(/^NRSD-/);
    const id = join(dataDir(), 'identity');
    expect(existsSync(join(id, 'root.der'))).toBe(true);
    expect(existsSync(join(id, 'signing.der'))).toBe(true);
    expect(existsSync(join(id, 'profile.json'))).toBe(true);
    await tid('g04-skip-home').click();
    await waitScreen('G07');
  });

  it('的は44×44 CSS 画素以上（第10章 2.7）', assertTargets);
});
