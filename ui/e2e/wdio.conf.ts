// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 端から端の試験（L4。全体実装設計書 第17稿 6.1、第10章 2.4 の4つの流れ）。
// 組んだ殻（release の binary）を tauri-driver（external）で動かす。Linux は webkit2gtk-driver、Windows は Edge WebDriver。
// macOS は tauri-driver が無い（@wdio/tauri-service の Platform Support の表）ので回さない。
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import type { TauriCapabilities } from '@wdio/tauri-service';

import { binPath } from './helpers/bin.ts';
import { startSite, stopSite } from './helpers/site.ts';

const bin = binPath();

/** 記録の場所を試験ごとに空にする：OS の標準の環境変数で app_local_data_dir 等の根を替える（freedesktop の XDG、Windows の LOCALAPPDATA）。 */
export function isolateHome(): string {
  const home = mkdtempSync(join(tmpdir(), 'c2pa4cosplayer-e2e-'));
  if (process.platform === 'win32') {
    process.env.LOCALAPPDATA = join(home, 'Local');
    process.env.APPDATA = join(home, 'Roaming');
  } else {
    // GTK は WAYLAND_DISPLAY を DISPLAY より先に使うので、Xvfb（X11）に窓を出させる（2026-10-12：殻の窓が本物の机に出て xdotool が見えなかった）
    process.env.GDK_BACKEND = 'x11';
    delete process.env.WAYLAND_DISPLAY;
    process.env.XDG_DATA_HOME = join(home, 'data');
    process.env.XDG_CACHE_HOME = join(home, 'cache');
    process.env.XDG_CONFIG_HOME = join(home, 'config');
  }
  process.env.C2PA4COSPLAYER_E2E_HOME = home;
  return home;
}

export const config: WebdriverIO.Config = {
  runner: 'local',
  specs: ['./specs/**/*.e2e.ts'],
  maxInstances: 1,
  logLevel: 'warn',
  framework: 'mocha',
  mochaOpts: { ui: 'bdd', timeout: 300_000 },
  reporters: ['spec'],
  waitforTimeout: 30_000,
  connectionRetryTimeout: 120_000,
  services: [
    [
      '@wdio/tauri-service',
      {
        driverProvider: 'external',
        appBinaryPath: bin,
        autoInstallTauriDriver: false,
        startTimeout: 60_000,
        captureBackendLogs: true,
        captureFrontendLogs: true,
        frontendLogLevel: 'warn',
      },
    ],
  ],
  capabilities: [
    {
      browserName: 'tauri',
      'tauri:options': { application: bin },
    } satisfies TauriCapabilities as WebdriverIO.Capabilities,
  ],
  onPrepare: async () => {
    isolateHome();
    await startSite();
  },
  onComplete: async () => {
    await stopSite();
  },
  // 殻が残ると次の起動は単一起動で1つ目へ送って終わり、WebDriver の session が作れない（AppImage は展開した子が残る）
  afterSession: () => {
    if (process.platform === 'win32')
      spawnSync('taskkill', ['/IM', 'c2pa4cosplayer.exe', '/F'], { stdio: 'ignore' });
    else spawnSync('pkill', ['-x', 'c2pa4cosplayer'], { stdio: 'ignore' });
  },
  // 落ちた試験の画面を e2e/out/ に残す（Git に入れない）
  afterTest: async (test, _ctx, result) => {
    if (result.passed) return;
    const { browser } = await import('@wdio/globals');
    const dir = join(import.meta.dirname, 'out');
    mkdirSync(dir, { recursive: true });
    const name = `${test.parent}-${test.title}`.replace(/[^\p{L}\p{N}_-]+/gu, '_');
    await browser.saveScreenshot(join(dir, `${name}.png`)).catch(() => undefined);
  },
};
