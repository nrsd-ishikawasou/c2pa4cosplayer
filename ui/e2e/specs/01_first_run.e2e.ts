// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 流れ1（第10章 2.4）：初回の入力と告知の掲示 G-01 → G-02 → G-03 → G-04 → G-07。T-L4-01。
import { existsSync } from 'node:fs';
import { join } from 'node:path';

import { $, expect } from '@wdio/globals';

import { dataDir, enterMinWindow, tid, waitScreen } from '../helpers/app.ts';
import { assertTargets } from '../helpers/targets.ts';
import { HANDLE, PASSPHRASE } from '../helpers/user.ts';

describe('流れ1 初回の入力と告知の掲示', () => {
  it('G-01 から G-04 を通り、署名の情報が記録の場所に残る', async () => {
    // 最初の画面から最小の窓で測る（T-L4-12。ui の段1設計 決め205 (a)）
    await $('[data-testid="app"]').waitForExist({ timeout: 90_000 });
    await enterMinWindow();
    await waitScreen('G01', 90_000);
    await tid('g01-understood').click();
    await tid('g01-start').click();
    await waitScreen('G02');
    await tid('g02-agree').click();
    await waitScreen('G03');
    await tid('g03-handle').setValue(HANDLE);
    // Secret Service の無い Linux だけ合言葉の欄が出る（第10章 G-03）
    if (await tid('g03-pp1').isExisting()) {
      await tid('g03-pp1').setValue(PASSPHRASE);
      await tid('g03-pp2').setValue(PASSPHRASE);
    }
    await tid('g03-role-cosplayer').click();
    await tid('g03-account-1').setValue('https://x.com/e2e_cosplayer');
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
