// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 流れ5 拡張からの受け渡し（第6章 2.2.2。P-14 の段1設計 決め16〜18）：Linux・Windows は2つ目の起動の引数で
// `c2pa4cosplayer://import?path=…` が届く。記録は Downloads の直下（既定の監視の外）に置くので、受け渡しの道だけで届く。
// 帯の知らせの「開く」で G-14 に記録と記録の頁の URL（datapackage.json の mainPageUrl）が入る。T-L4-06。
import { spawnSync } from 'node:child_process';
import { mkdirSync } from 'node:fs';
import { join, resolve } from 'node:path';

import { $, $$, browser, expect } from '@wdio/globals';

import { boot, measureAll, tid, waitScreen } from '../helpers/app.ts';
import { assertTargets } from '../helpers/targets.ts';
import { binPath } from '../helpers/bin.ts';
import { longestLiteral } from '../helpers/lang.ts';
import { PASSPHRASE } from '../helpers/user.ts';

describe('流れ5 拡張からの受け渡し', () => {
  it('2つ目の起動の引数の deep link で記録が届き、帯から G-14 に記録と URL が入る', async () => {
    await boot(PASSPHRASE);
    await waitScreen('G07');
    // 拡張が Node で組む固定物（extension/tests/make_fixture.mjs。頁の URL は https://site.test/p?x=1）
    // 置き場は殻の Downloads と同じ所（殻の取り込みは Downloads の下の物だけを受ける。ui の段1設計 決め169）
    const downloads = process.env.C2PA4COSPLAYER_E2E_DOWNLOADS!;
    mkdirSync(downloads, { recursive: true });
    const wacz = join(downloads, 'capture-e2e.wacz');
    const fixture = resolve(import.meta.dirname, '..', '..', '..', 'extension', 'tests', 'make_fixture.mjs');
    const made = spawnSync('node', [fixture, wacz], { stdio: 'ignore' });
    expect(made.status).toBe(0);
    // OS がする事と同じく、殻をもう1つ起動して URL を渡す（単一起動が1つ目へ送る）
    const r = spawnSync(binPath(), ['c2pa4cosplayer://import?path=' + encodeURIComponent(wacz)], {
      timeout: 30_000,
      stdio: ['ignore', 'ignore', 'pipe'],
      encoding: 'utf8',
    });
    if (r.error) throw r.error;
    // 「開く」は直す画面がある帯に付く（ui の段1設計 決め73・115）。拡張の記録の帯を、流す言語の文言の字で選んで押す
    // （決め209）
    const words = longestLiteral('notice.capture_arrived.text');
    expect(words.includes('"')).toBe(false);
    const open = $(
      `//div[contains(@class,"banner")][contains(., "${words}")]//button[contains(@class,"open")]`,
    );
    await open.waitForClickable({ timeout: 90_000 }).catch(async (e: Error) => {
      // CI で落ちた時に訳が見えるよう、出ている帯の字と2つ目の起動の終わり方を添える（取り込みの誤りは帯にだけ
      // 出る。P-10 の段1設計 決め51）
      const banners: string[] = [];
      for (const b of await $$('//div[contains(@class,"banner")]')) banners.push(await b.getText());
      const stderr = (r.stderr ?? '').slice(-2000);
      throw new Error(
        `${e.message}\nbanners: ${JSON.stringify(banners)}\nsecond launch: status ${r.status}, stderr: ${stderr}`,
      );
    });
    // 知らせの帯（部品の一覧。第10章 2.6）の的を、出ている間に測る（ui の段1設計 決め179）
    await measureAll('G07');
    await open.click();
    await waitScreen('G14');
    await browser.waitUntil(async () => (await tid('g14-url').getValue()) === 'https://site.test/p?x=1', {
      timeout: 10_000,
      timeoutMsg: 'the page URL of the record was not filled in',
    });
    expect(await $('body').getText()).toContain('capture-e2e.wacz');
  });

  it('的は44×44 CSS 画素以上（第10章 2.7）', assertTargets);
});
