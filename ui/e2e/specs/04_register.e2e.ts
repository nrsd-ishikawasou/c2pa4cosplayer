// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 流れ4（第10章 2.4）：転載の登録 G-14 → G-16 → G-17（手元の代理が返す投稿先 X の転載のページ。時刻証明は保留のまま）。T-L4-04。
import { existsSync, readdirSync } from 'node:fs';
import { join } from 'node:path';

import { $, $$, browser, expect } from '@wdio/globals';

import { boot, currentScreen, dataDir, dropFiles, measureAll, tid, waitScreen } from '../helpers/app.ts';
import { SHOTS, samplePhoto, sampleScreen, shot } from '../helpers/shots.ts';
import { assertTargets } from '../helpers/targets.ts';
import { PASSPHRASE } from '../helpers/user.ts';
import { REPOST_URL } from '../helpers/site.ts';

describe('流れ4 転載の登録', () => {
  it('URL と転載の画像と画面の画像で登録し、証拠の一覧と対処の案内の文面が出る（T-L4-04）', async () => {
    await boot(PASSPHRASE);
    await waitScreen('G07');
    await tid('g07-register').click();
    await waitScreen('G14');
    await tid('g14-url').setValue(REPOST_URL);
    // 転載の画像と画面の画像（第6章 2.2.2）を1つずつ窓に落とす：1つ目は画像の欄、2つ目からは画面の画像
    // （G14.svelte の落としの受け。ui の段1設計 決め237）
    const home = process.env.C2PA4COSPLAYER_E2E_HOME!;
    // 転載の画像と画面の画像の見本（Flathub の screenshot の写しの流しは The Met の CC0 の写真と例の域名の頁の画像。
    // helpers/shots.ts。P-9 の段1設計 決め52）
    const image = samplePhoto(1, home);
    const screen = sampleScreen(join(home, 'repost-screen.png'));
    await dropFiles([image]);
    await browser.waitUntil(async () => (await tid('g14-image-file').getText()) === image, {
      timeout: 30_000,
      timeoutMsg: 'the dropped image did not fill the image field',
    });
    await dropFiles([screen]);
    await tid('g14-shot').waitForExist({ timeout: 30_000 });
    expect(await tid('g14-shot').getText()).toBe(screen);
    await tid('g14-register').waitForEnabled();
    // 窓の下にはみ出した物は、click の差し替えが押す前に真ん中へ送る（helpers/app.ts の installClickGuard。ui の決め172）
    await tid('g14-register').click();
    // 初回だけ「ページの記録を取る」の確かめの窓（第10章 3.6。ui 段2設計の G-14）→ 取る
    await tid('dialog-capture').waitForClickable({ timeout: 10_000 });
    // 確かめの窓（部品の一覧。第10章 2.6）の的を、開いている間に測る（ui の段1設計 決め179）
    await measureAll('G14');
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
    // 証拠の一覧：転載の画像・画面の画像・ページの記録（第6章 2.1）
    const kinds = await $$('[data-testid="g16-evidence"]').map(
      async (e) => (await e.getAttribute('data-kind')) ?? '',
    );
    expect(kinds).toContain('image');
    expect(kinds).toContain('screenshot');
    expect(kinds.some((k) => k === 'wacz' || k === 'warc')).toBe(true);
    // Flathub の screenshot の 4.png（G-16 の証拠の一覧が出た所。写しの流しの時だけ。helpers/shots.ts）
    await shot('4');
    // 写しの流しの転載は例の域名で、投稿先の窓口（G-17 が X の行から出す物）が無いので、ここで終える（P-9 の段1設計 決め52）
    if (SHOTS) return;
    // G-16 は waitScreen を通さずに着くので、ここで的を測る。続けて G-17（対処の案内）と G-15（転載の一覧）も開く
    // （ui の段1設計 決め174 の (c)）
    await measureAll('G16');
    await tid('g16-act').click();
    await waitScreen('G17');
    // 対処の案内の文面（第7章 3）：立場と窓口（投稿先 X の行から）の1つ目を選び、2つの確かめに印を付けて文面を出す
    // 立場・窓口・確かめの文は複数あるので、`$` でなく `$$` の1つ目を選ぶ（WebdriverIO の strict の選び。決め243）
    await $$('[data-testid^="g17-standing-"]')[0]!.click();
    await browser.waitUntil(async () => (await $$('[data-testid^="g17-venue-"]').length) > 0, {
      timeout: 30_000,
      timeoutMsg: 'G-17 does not list the venues of the posting site',
    });
    await $$('[data-testid^="g17-venue-"]')[0]!.click();
    // 申立てで個人の情報が渡り得る事と、法的な助言でない事の文（R-10-4-2。第7章。ui の段1設計 決め240）
    await browser.waitUntil(async () => (await $$('[data-testid="g17-consent-note"]').length) > 0, {
      timeout: 30_000,
      timeoutMsg: 'G-17 does not show the confirmation notes',
    });
    const notes = await $$('[data-testid="g17-consent-note"]').map(
      async (e) => (await e.getAttribute('data-key')) ?? '',
    );
    expect(notes.some((k) => k.startsWith('core.guidance.privacy.'))).toBe(true);
    expect(notes.some((k) => k.startsWith('core.guidance.liability.'))).toBe(true);
    await tid('g17-consent-personal').waitForClickable({ timeout: 30_000 });
    await tid('g17-consent-personal').click();
    await tid('g17-consent-confirm').click();
    await tid('g17-show-draft').waitForEnabled({ timeout: 30_000 });
    await tid('g17-show-draft').click();
    await tid('g17-draft-text').waitForExist({ timeout: 60_000 });
    expect((await tid('g17-draft-text').getText()).trim().length).toBeGreaterThan(0);
    // 窓口・確かめ・文面が描かれた G-17 の的も測る
    await measureAll('G17');
    await tid('nav-G15').click();
    await waitScreen('G15');
  });

  it('的は44×44 CSS 画素以上（第10章 2.7）', assertTargets);
});
