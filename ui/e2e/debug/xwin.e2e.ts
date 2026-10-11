// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 調べるためだけの spec（通常の実行には含めない。`npm run e2e -- --spec e2e/debug/xwin.e2e.ts`）：
// 試験の worker から見える X の窓と、殻のプロセスの DISPLAY を出す。
import { execFileSync } from 'node:child_process';
import { readFileSync, readdirSync } from 'node:fs';

import { $ } from '@wdio/globals';

describe('X の窓の調べ', () => {
  it('窓の木と殻の DISPLAY', async () => {
    await $('[data-testid="app"]').waitForExist({ timeout: 90_000 });
    console.log(`[xdbg] worker DISPLAY=${process.env.DISPLAY ?? ''}`);
    const run = (cmd: string, args: string[]) => {
      try {
        return execFileSync(cmd, args, { encoding: 'utf8' });
      } catch (e) {
        return `ERR ${String(e).slice(0, 200)}`;
      }
    };
    console.log(`[xdbg] tree: ${run('xwininfo', ['-root', '-tree']).replace(/\s+/g, ' ').slice(0, 600)}`);
    console.log(`[xdbg] search: ${run('xdotool', ['search', '--name', '.']).replace(/\s+/g, ',')}`);
    for (const pid of readdirSync('/proc').filter((p) => /^\d+$/.test(p))) {
      try {
        const cmd = readFileSync(`/proc/${pid}/cmdline`, 'utf8');
        if (!/c2pa4cosplayer|tauri-driver|WebKitWebDriver/.test(cmd)) continue;
        const env = readFileSync(`/proc/${pid}/environ`, 'utf8').split('\0');
        const d = env.find((e) => e.startsWith('DISPLAY=')) ?? 'DISPLAY unset';
        console.log(`[xdbg] pid ${pid} ${cmd.replace(/\0/g, ' ').slice(0, 80)} :: ${d}`);
      } catch {
        /* 消えたプロセス */
      }
    }
  });
});
