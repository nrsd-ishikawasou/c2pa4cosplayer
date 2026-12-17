// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 流れ7 この端末の記録を消す（第9章 2.3 の4・5。app-client の段1設計 決め120、ui の決め148）：消せない物があると殻は
// 終えずに答えを返し、窓はナビを出さずに消せなかった物（場所と理由）の一覧と「終了する」だけになる。押すと殻が終わる。記録を消すので
// 流れの最後に置く。消せない物は、記録の場所の下の書けないフォルダー（中のファイルを消せない）で作る。Linux だけ回す
// （Windows で消せない物を作るには、WebDriver の外でファイルを開いたままにする工程が要る）。root で流す時（CI の容器）も
// 回さない（root は書けないフォルダーの中も消せる）。終えた後に記録の場所へ新しく書かれた物が無いことも見る
// （app-client の段1設計 決め120 の WP2・決め127：閉じる時の保存が消した場所に書き戻さない）。T-L4-07。
import { spawnSync } from 'node:child_process';
import { chmodSync, mkdirSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

import { $, browser, expect } from '@wdio/globals';

import { boot, dataDir, measureAll, tid, waitScreen } from '../helpers/app.ts';
import { CONFIRM_WORD, E2E_LANG } from '../helpers/lang.ts';
import { assertTargets } from '../helpers/targets.ts';
import { PASSPHRASE } from '../helpers/user.ts';

/** W3C WebDriver の鍵の字（Shift と Tab。仕様の Keyboard actions の表）。 */
const SHIFT = String.fromCharCode(0xe008);
const TAB = String.fromCharCode(0xe004);

/** 殻の工程が残っているか（wdio.conf.ts の `pkill -x` と同じ名で見る）。 */
const running = () => spawnSync('pgrep', ['-x', 'c2pa4cosplayer'], { stdio: 'ignore' }).status === 0;
/** 記録の場所の中身（場所と書き換えの時刻）。終えた後に書き戻しが無いかを比べる。 */
const snapshot = (dir: string) =>
  readdirSync(dir, { recursive: true })
    .map(String)
    .sort()
    .map((p) => `${p}:${statSync(join(dir, p)).mtimeMs}`);
const isRoot = process.getuid?.() === 0;

(process.platform === 'win32' || isRoot ? describe.skip : describe)('流れ7 この端末の記録を消す', () => {
  it('消せない物があると一覧と「終了する」だけを出し、押すと殻が終わる', async () => {
    await boot(PASSPHRASE);
    await waitScreen('G07');
    const locked = join(dataDir(), 'e2e-locked');
    mkdirSync(locked, { recursive: true });
    writeFileSync(join(locked, 'f'), 'x');
    chmodSync(locked, 0o500);
    try {
      await tid('nav-G20').click();
      await waitScreen('G20');
      await tid('g20-wipe').click();
      // 消す確かめの窓（部品の一覧。第10章 2.6）の的を、開いている間に測る（ui の段1設計 決め179）
      await $('#wipe-word').waitForExist({ timeout: 10_000 });
      await measureAll('G20');
      // 焦点は一度も窓の外へ出ない（T-L4-10。ui の段1設計 決め192）。窓の外で焦点を受けた要素を名で集める（戻しで通らない
      // 形。誤りの文に何が焦点を受けたかが出る。決め251）。WebKitGTK の Shift＋Tab は key が Unidentified で届く（DF8）
      await browser.execute(() => {
        const w = window as unknown as { __outside: string[] };
        w.__outside = [];
        document.addEventListener(
          'focusin',
          (e) => {
            const el = e.target;
            if (el instanceof Element && el.closest('[role="dialog"]')) return;
            const testid = el instanceof Element ? el.getAttribute('data-testid') : null;
            w.__outside.push(
              el instanceof Element
                ? `${el.tagName.toLowerCase()}${el.id ? `#${el.id}` : ''}${testid ? `[${testid}]` : ''}`
                : String(el),
            );
          },
          true,
        );
      });
      const focusState = () =>
        browser.execute(() => ({
          id: document.activeElement?.getAttribute('data-testid') ?? document.activeElement?.id ?? null,
          inside: document.activeElement?.closest('[role="dialog"]') !== null,
          outside: (window as unknown as { __outside: string[] }).__outside,
        }));
      // 窓の先頭（消す語の欄）で Shift＋Tab を送っても窓の中。行き先は、鍵として受ければ最後の押せる物（控えが無ければ
      // 「先に控えを作る」）、受けなければ戻しの「やめる」で、WebView による（仕様は外へ出ない事。ui の決め250）
      await $('#wipe-word').click();
      await browser.action('key').down(SHIFT).down(TAB).up(TAB).up(SHIFT).perform();
      expect(await focusState()).toMatchObject({ inside: true, outside: [] });
      // 窓の本文を押して（焦点は窓の箱へ。祖先の main でなく。決め251）から Shift＋Tab を送っても窓の中
      await tid('dialog-body').click();
      await browser.action('key').down(SHIFT).down(TAB).up(TAB).up(SHIFT).perform();
      expect(await focusState()).toMatchObject({ inside: true, outside: [] });
      await $('#wipe-word').setValue(CONFIRM_WORD[E2E_LANG]);
      await tid('dialog-wipe').click();
      await tid('g20-wipe-failed').waitForExist({ timeout: 60_000 });
      const text = await tid('g20-wipe-failed').getText();
      expect(text).toContain(dataDir());
      expect(text).toContain('os error 13');
      expect(await $('[data-testid^="nav-"]').isExisting()).toBe(false);
      // 消せなかった物があるので、殻は終えていない。消せる物は全部消え、残るのは書けないフォルダーだけ（決め127）
      expect(running()).toBe(true);
      const left = snapshot(dataDir());
      expect(left.map((l) => l.split(':')[0])).toEqual(['e2e-locked', join('e2e-locked', 'f')]);
      // 「終了する」で殻が終わる（押した答えが返る前に終わり得るので、押しの誤りは見ない）
      await tid('g20-wipe-exit')
        .click()
        .catch(() => undefined);
      const until = Date.now() + 30_000;
      while (running() && Date.now() < until) await new Promise((r) => setTimeout(r, 500));
      expect(running()).toBe(false);
      // 終えた後も記録の場所に書き戻しが無い
      expect(snapshot(dataDir())).toEqual(left);
    } finally {
      chmodSync(locked, 0o700);
    }
  });

  it('的は44×44 CSS 画素以上（第10章 2.7）', assertTargets);
});
