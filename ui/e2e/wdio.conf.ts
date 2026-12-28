// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 端から端の試験（L4。全体実装設計書 第17稿 6.1、第10章 2.4 の4つの流れ）。
// 組んだ殻（release の binary）を動かす。Linux は tauri-driver（external）で webkit2gtk-driver。Windows は試験の道具が
// 殻を起こして WebView2 に調べの口を開かせ、Edge WebDriver をその口につなぐ（attach。ui の段1設計 決め166）。
// macOS は tauri-driver が無い（@wdio/tauri-service の Platform Support の表）ので回さない。
import { type ChildProcess, spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import type { TauriCapabilities } from '@wdio/tauri-service';

import { binPath } from './helpers/bin.ts';
import { E2E_LANG } from './helpers/lang.ts';
import { SHOTS } from './helpers/shotsflag.ts';
import { PROXY_URL, startProxy, stopProxy } from './helpers/site.ts';

const bin = binPath();
const WIN = process.platform === 'win32';
/** Windows の WebView2 の調べの口と msedgedriver の口（決め166。maxInstances 1 で並ばない）。 */
const DEBUG_PORT = 9222;
const DRIVER_PORT = 4444;
let edgeDriver: ChildProcess | undefined;

/** WebView2 の実行部の版（EdgeUpdate の Clients の `pv`。HKLM の WOW6432Node、無ければ HKCU）。 */
function webview2Version(): string {
  const key = 'Microsoft\\EdgeUpdate\\Clients\\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}';
  for (const k of [`HKLM\\SOFTWARE\\WOW6432Node\\${key}`, `HKCU\\Software\\${key}`]) {
    const r = spawnSync('reg', ['query', k, '/v', 'pv'], { encoding: 'utf8' });
    const v = /pv\s+REG_SZ\s+([\d.]+)/.exec(r.stdout ?? '')?.[1];
    if (v) return v;
  }
  throw new Error('the WebView2 runtime version is not in the registry');
}

/**
 * 落とす msedgedriver の版：`LATEST_RELEASE_<主の版>` の中身（UTF-16 の BOM があれば UTF-16 として読む）。数字と点で
 * ないか主の版が違えば実行部の版（tauri-service 1.5.0 の getDriverVersionForEdge と同じ順。決め167）。
 */
async function edgeDriverVersion(runtime: string): Promise<string> {
  const major = runtime.split('.')[0]!;
  try {
    const res = await fetch(`https://msedgedriver.microsoft.com/LATEST_RELEASE_${major}`);
    if (res.ok) {
      const bytes = new Uint8Array(await res.arrayBuffer());
      const utf16 = bytes[0] === 0xff && bytes[1] === 0xfe;
      const text = new TextDecoder(utf16 ? 'utf-16le' : 'utf-8').decode(bytes).trim();
      if (/^\d+(\.\d+)+$/.test(text) && text.split('.')[0] === major) return text;
    }
  } catch {
    /* 索引が引けない時は実行部の版 */
  }
  return runtime;
}

/** 実行部の主の版に合う msedgedriver を一時の置き場に落として道を返す（tauri-service 1.5.0 の ensureMsEdgeDriver と同じ URL）。 */
async function edgeDriverPath(): Promise<string> {
  const version = await edgeDriverVersion(webview2Version());
  const dir = join(tmpdir(), 'msedgedriver', version);
  const exe = join(dir, 'msedgedriver.exe');
  if (existsSync(exe)) return exe;
  mkdirSync(dir, { recursive: true });
  const res = await fetch(`https://msedgedriver.microsoft.com/${version}/edgedriver_win64.zip`);
  if (!res.ok) throw new Error(`msedgedriver ${version}: HTTP ${res.status}`);
  const zip = join(dir, 'edgedriver_win64.zip');
  writeFileSync(zip, Buffer.from(await res.arrayBuffer()));
  // 展開は PowerShell の Expand-Archive（bash の段の PATH の先の tar は GNU tar で、zip を読めず `C:` を別の機械と読む。決め168）
  const q = (p: string) => `'${p.replace(/'/g, "''")}'`;
  const r = spawnSync(
    'powershell.exe',
    [
      '-NoProfile',
      '-NonInteractive',
      '-Command',
      `$ErrorActionPreference = 'Stop'; Expand-Archive -LiteralPath ${q(zip)} -DestinationPath ${q(dir)} -Force`,
    ],
    { encoding: 'utf8' },
  );
  if (r.status !== 0 || !existsSync(exe))
    throw new Error(`msedgedriver ${version}: could not unpack (${r.stderr})`);
  return exe;
}

/**
 * 殻と同じ Windows の Downloads（Known Folder の FOLDERID_Downloads。`shell:Downloads` はその名で、移した所も指す）。
 * 殻の deep link の取り込みは Downloads の下の物だけを受けるので、流れ5 はここに記録を置く（決め169）。
 */
function windowsDownloads(): string {
  const r = spawnSync(
    'powershell.exe',
    [
      '-NoProfile',
      '-NonInteractive',
      '-Command',
      "(New-Object -ComObject Shell.Application).NameSpace('shell:Downloads').Self.Path",
    ],
    { encoding: 'utf8' },
  );
  const dir = (r.stdout ?? '').trim();
  if (!dir) throw new Error(`the Downloads known folder could not be read (${r.stderr})`);
  return dir;
}

/** `url` が答えるまで待つ（`ms` で諦めて、何が答えないかを英語の誤りで返す）。 */
async function waitHttp(url: string, ms: number, what: string): Promise<void> {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    try {
      if ((await fetch(url)).ok) return;
    } catch {
      /* まだ開いていない */
    }
    await new Promise((r) => setTimeout(r, 500));
  }
  throw new Error(`${what} did not answer within ${ms / 1000} s (${url})`);
}

/** 私的なセッションの D-Bus の番号（終わりに止める）。 */
let privateBusPid: number | null = null;

/**
 * Linux：私的なセッションの D-Bus を起こし、殻・単一起動・2つ目の起動をそこで動かす（試験設計書 04 の「L4 の切り離し」）。
 * 利用者の鍵保管（Secret Service）に触らない。設定はサービスの置き場（servicedir）を持たないので、鍵保管のデーモンも
 * 自動では起きない（殻は Secret Service が無いので合言葉のファイルの鍵保管を使う）。
 */
function startPrivateBus(home: string): void {
  const conf = join(home, 'session-bus.conf');
  writeFileSync(
    conf,
    [
      '<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"',
      ' "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">',
      '<busconfig>',
      '  <type>session</type>',
      '  <listen>unix:tmpdir=/tmp</listen>',
      '  <auth>EXTERNAL</auth>',
      '  <policy context="default">',
      '    <allow send_destination="*" eavesdrop="true"/>',
      '    <allow eavesdrop="true"/>',
      '    <allow own="*"/>',
      '  </policy>',
      '</busconfig>',
      '',
    ].join('\n'),
  );
  const r = spawnSync(
    'dbus-daemon',
    [`--config-file=${conf}`, '--fork', '--print-address=1', '--print-pid=1'],
    {
      encoding: 'utf8',
      timeout: 10_000,
    },
  );
  if (r.status !== 0) throw new Error(`dbus-daemon failed: ${r.stderr}`);
  const [address, pid] = r.stdout.trim().split('\n');
  process.env.DBUS_SESSION_BUS_ADDRESS = address;
  privateBusPid = Number(pid);
}

const IDENT = 'jp.nrsd.c2pa4cosplayer';

// Windows の殻は記録の置き場を環境変数でなく Known Folder で決めるので、試験の場所に切り離せない。使い捨ての CI の
// 機械でだけ流す（開発機の利用者の記録に触らない。ui の段1設計 決め165）。onPrepare の誤りは wdio が記録に書くだけで
// 先へ進むので、設定のファイルを読む時に止める
if (process.platform === 'win32' && process.env.GITHUB_ACTIONS !== 'true') {
  throw new Error(
    "e2e on Windows runs only on CI: the shell reads the real Known Folder, and the tests must not touch the user's records",
  );
}

/**
 * OS の本人の確かめ（第2章 7.4）は利用者のパスワードを要し実機の L6（実機だけの確かめの行）で見るので、初めの起動の前に試験の場所の
 * 設定の記録（`nrsd.settings/1`）で切る（試験設計書 04 の「L4 の切り離し」。L1 の組み立てと同じ値。画面から切るには
 * 本人の確かめが要る）。
 */
function seedSettings(dataDir: string): void {
  mkdirSync(dataDir, { recursive: true });
  const entry = (value: unknown) => ({ value, updated_at: '2026-01-01T00:00:00Z', device: '00000000' });
  // 画面の言語は機械の言語に依らず `E2E_LANG`（無ければ日本語。CI の機械は英語。ui の段1設計 決め164・209）
  const entries = {
    'device.identity.os_auth': entry(false),
    'device.display.language': entry(E2E_LANG),
  };
  writeFileSync(
    join(dataDir, 'settings.json'),
    `${JSON.stringify({ schema: 'nrsd.settings/1', entries })}\n`,
  );
}

/**
 * 記録の場所を試験ごとに空にする。Linux は OS の標準の環境変数（freedesktop の XDG）で app_local_data_dir 等の根を替える。
 * Windows は殻が Known Folder の LOCALAPPDATA を読むので、CI の使い捨ての機械の本物の置き場を空にして使う（決め165）。
 */
export function isolateHome(): string {
  const home = mkdtempSync(join(tmpdir(), 'c2pa4cosplayer-e2e-'));
  if (process.platform === 'win32') {
    const real = join(process.env.LOCALAPPDATA!, IDENT);
    rmSync(real, { recursive: true, force: true });
    seedSettings(real);
  } else {
    if (SHOTS) {
      // Flathub の screenshot の写しの流しは、tools/flathub_shots.sh が立てた画面の無い GNOME Shell（Wayland）の socket の
      // 絶対の道を WAYLAND_DISPLAY で渡す（影と丸い角は GTK が Wayland の上で描く。P-9 の段1設計 決め52）
      if (!process.env.WAYLAND_DISPLAY?.startsWith('/'))
        throw new Error(
          'the screenshot run needs WAYLAND_DISPLAY set to the socket path of a headless GNOME Shell',
        );
      process.env.GDK_BACKEND = 'wayland';
    } else {
      // GTK は WAYLAND_DISPLAY を DISPLAY より先に使うので、Xvfb（X11）に窓を出させる（2026-10-12：殻の窓が本物の机に出て xdotool が見えなかった）
      process.env.GDK_BACKEND = 'x11';
      delete process.env.WAYLAND_DISPLAY;
    }
    process.env.XDG_DATA_HOME = join(home, 'data');
    process.env.XDG_CACHE_HOME = join(home, 'cache');
    process.env.XDG_CONFIG_HOME = join(home, 'config');
    // 利用者の Downloads も試験の場所に（app-client の downloads_dir は $XDG_CONFIG_HOME/user-dirs.dirs を読む。
    // 拡張からの受け渡しの試験が使い、利用者の本物の Downloads に触らない）
    mkdirSync(join(home, 'config'), { recursive: true });
    mkdirSync(join(home, 'Downloads'), { recursive: true });
    // 流れ5 が拡張の記録を置く所（殻の Downloads と同じ所。Windows は onPrepare で Known Folder を置く。決め169）
    process.env.C2PA4COSPLAYER_E2E_DOWNLOADS = join(home, 'Downloads');
    writeFileSync(join(home, 'config', 'user-dirs.dirs'), `XDG_DOWNLOAD_DIR="${join(home, 'Downloads')}"\n`);
    seedSettings(join(home, 'data', IDENT));
    // 実行時の置き場（落ちた時の報告の子のソケット。core-common の段1設計 決め41）も試験の場所に。利用者の
    // /run/user/<uid> に触らない（XDG Base Directory の決まりどおり 0700）
    mkdirSync(join(home, 'run'), { recursive: true, mode: 0o700 });
    process.env.XDG_RUNTIME_DIR = join(home, 'run');
    startPrivateBus(home);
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
  // Windows は試験の道具が起こした msedgedriver につなぐ（決め166）
  ...(WIN ? { hostname: '127.0.0.1', port: DRIVER_PORT } : {}),
  services: WIN
    ? []
    : [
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
    WIN
      ? ({
          browserName: 'webview2',
          'ms:edgeOptions': { debuggerAddress: `127.0.0.1:${DEBUG_PORT}` },
          // 既に開いた口につなぐ形は classic の WebDriver で求める（wdio は既定で BiDi を足す。決め167）
          'wdio:enforceWebDriverClassic': true,
        } as WebdriverIO.Capabilities)
      : ({
          browserName: 'tauri',
          'tauri:options': { application: bin },
        } satisfies TauriCapabilities as WebdriverIO.Capabilities),
  ],
  onPrepare: async () => {
    isolateHome();
    // 外の網を手元の代理に替える（試験の設計書 04 の「L4 の切り離し」と E-5。ui の段1設計 決め236・237）。殻は起動役の
    // 環境で起こされる（tauri-service の tauri-driver、Windows は beforeSession）ので、その前に置く。手元は NO_PROXY で外す
    try {
      await startProxy();
    } catch (e) {
      // onPrepare の誤りは wdio が記録に書くだけで先へ進むので、訳を書いて止める（P-10 の決め167 と同じ形）
      console.error(`e2e setup failed: the local proxy could not listen: ${(e as Error).message}`);
      process.exit(1);
    }
    for (const k of ['HTTP_PROXY', 'HTTPS_PROXY', 'http_proxy', 'https_proxy']) process.env[k] = PROXY_URL;
    for (const k of ['NO_PROXY', 'no_proxy']) process.env[k] = '127.0.0.1,localhost';
    if (WIN) {
      try {
        process.env.C2PA4COSPLAYER_E2E_DOWNLOADS = windowsDownloads();
        edgeDriver = spawn(await edgeDriverPath(), [`--port=${DRIVER_PORT}`], { stdio: 'ignore' });
        await waitHttp(`http://127.0.0.1:${DRIVER_PORT}/status`, 30_000, 'msedgedriver');
      } catch (e) {
        // onPrepare の誤りは wdio が記録に書くだけで先へ進むので、訳を書いて止める（決め167）
        console.error(`e2e setup on Windows failed: ${(e as Error).message}`);
        process.exit(1);
      }
    }
  },
  // Windows：session の前に殻を起こし、WebView2 に調べの口を開かせて、開くまで待つ（決め166）
  beforeSession: async () => {
    if (!WIN) return;
    spawn(bin, [], {
      env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${DEBUG_PORT}` },
      stdio: 'ignore',
    });
    await waitHttp(`http://127.0.0.1:${DEBUG_PORT}/json/version`, 90_000, 'the WebView2 debugging port');
  },
  onComplete: async () => {
    edgeDriver?.kill();
    await stopProxy();
    if (privateBusPid) {
      try {
        process.kill(privateBusPid);
      } catch {
        /* もう止まっている */
      }
    }
  },
  // 殻が残ると次の起動は単一起動で1つ目へ送って終わり、WebDriver の session が作れない（AppImage は展開した子が残る）。
  // 殻は SIGTERM で OS の終了の流れ（保存と正しく終わった印）を通ってから終わる（app-client の決め173 (F)）ので、生きている
  // 工程（zombie を除く）が居なくなるまで待ち（15秒まで）、残れば止める（ui の決め246）
  afterSession: async () => {
    if (process.platform === 'win32') {
      spawnSync('taskkill', ['/IM', 'c2pa4cosplayer.exe', '/F'], { stdio: 'ignore' });
      return;
    }
    spawnSync('pkill', ['-x', 'c2pa4cosplayer'], { stdio: 'ignore' });
    const until = Date.now() + 15_000;
    while (
      Date.now() < until &&
      spawnSync('pgrep', ['-x', '-r', 'D,R,S,T', 'c2pa4cosplayer'], { stdio: 'ignore' }).status === 0
    )
      await new Promise((r) => setTimeout(r, 200));
    spawnSync('pkill', ['-KILL', '-x', 'c2pa4cosplayer'], { stdio: 'ignore' });
  },
  // 要素の click を、押す前に窓の中へ送って止まるのを待つ形に差し替える（ui の段1設計 決め172）。worker の中だけで読む
  before: async () => {
    const { installClickGuard } = await import('./helpers/app.ts');
    installClickGuard();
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
