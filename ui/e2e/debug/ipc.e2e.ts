// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 調べるためだけの spec：命令を殻に直接送り、戻るか・何秒かかるかを見る（流れ1の後に流す）。
import { join } from 'node:path';

import { browser } from '@wdio/globals';

import { boot } from '../helpers/app.ts';
import { PASSPHRASE } from '../helpers/user.ts';
import { REPOST_URL } from '../helpers/site.ts';

type Internals = { invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown> };

async function call(cmd: string, args: Record<string, unknown>, ms: number): Promise<string> {
  return browser.execute(
    async (cmd: string, args: Record<string, unknown>, ms: number) => {
      const t0 = Date.now();
      const w = window as unknown as { __TAURI_INTERNALS__: Internals };
      const timeout = new Promise<string>((ok) => setTimeout(() => ok(`${cmd}: TIMEOUT after ${ms}ms`), ms));
      const run = w.__TAURI_INTERNALS__.invoke(cmd, args).then(
        (r) => `${cmd}: ok in ${Date.now() - t0}ms ${JSON.stringify(r).slice(0, 160)}`,
        (e) => `${cmd}: ERR in ${Date.now() - t0}ms ${JSON.stringify(e).slice(0, 160)}`,
      );
      return Promise.race([run, timeout]);
    },
    cmd,
    args,
    ms,
  );
}

describe('IPC の調べ', () => {
  it('register_case → case_detail、inspect_image', async () => {
    await boot(PASSPHRASE);
    const photo = join(import.meta.dirname, '..', 'fixtures', 'photo1.png');
    console.log(`[ipc] ${await call('inspect_image', { path: photo }, 60_000)}`);
    const reg = await call(
      'register_case',
      {
        input: {
          url: REPOST_URL,
          screenshots: [],
          capture_page: true,
          notes: {},
          tsa: 'free',
          screen_opened_at: new Date().toISOString(),
        },
      },
      120_000,
    );
    console.log(`[ipc] ${reg}`);
    const m = /"case_id":"([^"]+)"/.exec(reg);
    if (m) console.log(`[ipc] ${await call('case_detail', { id: m[1] }, 60_000)}`);
  });
});
