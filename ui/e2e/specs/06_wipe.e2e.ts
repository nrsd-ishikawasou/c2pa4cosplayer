// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 流れ7 この端末の記録を消す（第9章 2.3 の4・5。app-client の段1設計 決め120、ui の決め148）：消せない物があると殻は
// 終えずに答えを返し、窓はナビを出さずに消せなかった物（場所と理由）の一覧と「終了する」だけになる。押すと殻が終わる。記録を消すので
// 流れの最後に置く。消せない物は、記録の場所の下の書けないフォルダー（中のファイルを消せない）で作る。Linux だけ回す
// （Windows で消せない物を作るには、WebDriver の外でファイルを開いたままにする工程が要る）。T-L4-07。
import { spawnSync } from 'node:child_process';
import { chmodSync, mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

import { $, expect } from '@wdio/globals';

import { boot, dataDir, tid, waitScreen } from '../helpers/app.ts';
import { PASSPHRASE } from '../helpers/user.ts';

/** 殻の工程が残っているか（wdio.conf.ts の `pkill -x` と同じ名で見る）。 */
const running = () => spawnSync('pgrep', ['-x', 'c2pa4cosplayer'], { stdio: 'ignore' }).status === 0;

(process.platform === 'win32' ? describe.skip : describe)('流れ7 この端末の記録を消す', () => {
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
      await $('#wipe-word').setValue('消す');
      await tid('dialog-wipe').click();
      await tid('g20-wipe-failed').waitForExist({ timeout: 60_000 });
      const text = await tid('g20-wipe-failed').getText();
      expect(text).toContain(dataDir());
      expect(text).toContain('os error 13');
      expect(await $('[data-testid^="nav-"]').isExisting()).toBe(false);
      // 消せなかった物があるので、殻は終えていない
      expect(running()).toBe(true);
      // 「終了する」で殻が終わる（押した答えが返る前に終わり得るので、押しの誤りは見ない）
      await tid('g20-wipe-exit')
        .click()
        .catch(() => undefined);
      const until = Date.now() + 30_000;
      while (running() && Date.now() < until) await new Promise((r) => setTimeout(r, 500));
      expect(running()).toBe(false);
    } finally {
      chmodSync(locked, 0o700);
    }
  });
});
