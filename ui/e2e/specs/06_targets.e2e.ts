// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 流れの通らない画面を開いて的の大きさを測る（第10章 2.7「全画面の的を CI で測る」。ui の段1設計 決め174 の (c)）。
// 入口は画面の源の行き先：G-21 は G-07 の知らせ、G-12・G-22・G-20 はナビ、G-05・G-06・G-18・G-19・G-23 は G-20 の行の
// ボタン。開くだけで操作はしない（どの画面も開いた時は読むだけの命令を呼ぶ）。G-24 は他人の痕跡のある画像が要るので
// ここでは開かない。記録を消す流れ（07_wipe）の前に置く。画面は字句で書く（tools/tests の test_ci が全画面を数える）。T-L4-08。
import { boot, tid, waitScreen } from '../helpers/app.ts';
import { assertTargets } from '../helpers/targets.ts';
import { PASSPHRASE } from '../helpers/user.ts';

/** G-20 の行のボタンで開き、測った後に G-20 へ戻る。 */
async function fromSettings(testid: string, open: () => Promise<void>): Promise<void> {
  await tid(testid).click();
  await open();
  await tid('nav-G20').click();
  await waitScreen('G20');
}

describe('流れの通らない画面の的', () => {
  it('G-21・G-12・G-22・G-20 と、G-20 から開く5つの画面を開く', async () => {
    await boot(PASSPHRASE);
    await waitScreen('G07');
    await tid('g07-notices').click();
    await waitScreen('G21');
    await tid('nav-G12').click();
    await waitScreen('G12');
    await tid('nav-G22').click();
    await waitScreen('G22');
    await tid('nav-G20').click();
    await waitScreen('G20');
    await fromSettings('g20-open-g05', () => waitScreen('G05'));
    await fromSettings('g20-open-g06', () => waitScreen('G06'));
    await fromSettings('g20-open-g18', () => waitScreen('G18'));
    await fromSettings('g20-open-g19', () => waitScreen('G19'));
    await fromSettings('g20-open-g23', () => waitScreen('G23'));
  });

  it('的は44×44 CSS 画素以上（第10章 2.7）', assertTargets);
});
