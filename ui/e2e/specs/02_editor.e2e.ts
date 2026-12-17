// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 流れ2（第10章 2.4）：画像編集 G-25（テンプレートに文字の層を足して保存）。T-L4-02。
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';

import { $, $$, browser, expect } from '@wdio/globals';

import { boot, dataDir, measureAll, savedAt, saveStateChanges, tid, waitScreen } from '../helpers/app.ts';
import { assertTargets } from '../helpers/targets.ts';
import { PASSPHRASE } from '../helpers/user.ts';

describe('流れ2 画像編集', () => {
  it('文字の層を足し、取り消し・やり直し、動かして保存すると、テンプレートの版が上がる（T-L4-02）', async () => {
    await boot(PASSPHRASE);
    await waitScreen('G07');
    await tid('g07-make-signature').click();
    await waitScreen('G25');
    await tid('g25-add-text').waitForClickable();
    const tdir = join(dataDir(), 'templates');
    type Tpl = { version: number; blocks: { inset: number[]; layers: { kind: string }[] }[] };
    const read = (d: string) => JSON.parse(readFileSync(join(tdir, d, 'template.json'), 'utf8')) as Tpl;
    const texts = (t: Tpl) => t.blocks.flatMap((b) => b.layers).filter((l) => l.kind === 'text').length;
    const mtime = (d: string) => statSync(join(tdir, d, 'template.json')).mtimeMs;
    const before = new Map(readdirSync(tdir).map((d) => [d, { mtime: mtime(d), tpl: read(d) }]));
    // 層の一覧の行の数（ui の段1設計 決め235）
    const rows = async () => (await $$('.layers li')).length;
    const n0 = await rows();
    // 上端の保存の状態（テンプレートの下書きの自動の保存。決め238）：足す前の時刻を読み、秒を進めてから足す
    const savedBefore = await savedAt();
    await browser.pause(1100);
    await tid('g25-add-text').click();
    await browser.waitUntil(async () => (await rows()) === n0 + 1, {
      timeout: 30_000,
      timeoutMsg: 'the text layer was not added',
    });
    expect((await saveStateChanges(savedBefore)).sameDocument).toBe(true);
    // 履歴：取り消しで戻り、やり直しで戻る（第4章 9.2）
    await tid('g25-undo').click();
    await browser.waitUntil(async () => (await rows()) === n0, {
      timeout: 30_000,
      timeoutMsg: 'undo did not remove the added layer',
    });
    await tid('g25-redo').click();
    await browser.waitUntil(async () => (await rows()) === n0 + 1, {
      timeout: 30_000,
      timeoutMsg: 'redo did not bring the layer back',
    });
    // 動かす：区画を選んで右の道具の位置の欄（百分の値。Inspector.svelte）に1度の入力の事件で 12.5 を入れる
    // （打つ字ごとに置き直すと欄が描き直されるので、値を置いて input を1つ送る）
    // 区画の名のボタンは区画ごとにあるので1つ目を選ぶ（WebdriverIO の strict の選び。決め243）
    await $$('[data-testid="g25-block-select"]')[0]!.click();
    await $('#insx').waitForExist({ timeout: 30_000 });
    await browser.execute(() => {
      const el = document.getElementById('insx') as HTMLInputElement;
      el.value = '12.5';
      el.dispatchEvent(new Event('input', { bubbles: true }));
    });
    await tid('g25-save').click();
    await browser.waitUntil(() => readdirSync(tdir).some((d) => mtime(d) !== before.get(d)?.mtime), {
      timeout: 30_000,
      timeoutMsg: 'template.json was not rewritten',
    });
    const changed = readdirSync(tdir).find((d) => mtime(d) !== before.get(d)?.mtime)!;
    const tpl = read(changed);
    const prev = before.get(changed)!.tpl;
    // 保存のたびに版が1つ上がる（第4章 8.2）。足した文字の層と動かした区画が残る
    expect(tpl.version).toBe(prev.version + 1);
    expect(texts(tpl)).toBe(texts(prev) + 1);
    expect(tpl.blocks.some((b) => Math.abs((b.inset[0] ?? 0) - 0.125) < 1e-9)).toBe(true);
    // 層を足した後に右に出る編集の道具の的も測る（ui の段1設計 決め185）
    await measureAll('G25');
    await tid('nav-G07').click();
    await waitScreen('G07');
  });

  it('的は44×44 CSS 画素以上（第10章 2.7）', assertTargets);
});
