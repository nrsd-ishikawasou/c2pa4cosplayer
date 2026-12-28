// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 画面の待ち方・OS の窓の操作・記録の場所（段2設計 2026-10-12）。
import { spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { join } from 'node:path';

import { $, browser } from '@wdio/globals';

import { binPath } from './bin.ts';
import { CAP_MS, QUIET_MS, settlePage } from './settle.ts';
import { SHOTS } from './shotsflag.ts';
import { type FitResult, fitInner } from './window.ts';
import {
  measureAxe,
  measureReflow,
  measureScrollers,
  measureTargets,
  measureText,
  probeAxe,
  probeReflow,
  setMinWindow,
} from './targets.ts';

const IDENT = 'jp.nrsd.c2pa4cosplayer';

/** 殻の記録の場所（tauri の app_local_data_dir。Linux は $XDG_DATA_HOME/<identifier>、Windows は %LOCALAPPDATA%\<identifier>）。 */
export function dataDir(): string {
  if (process.platform === 'win32') return join(process.env.LOCALAPPDATA!, IDENT);
  return join(process.env.XDG_DATA_HOME!, IDENT);
}

export const tid = (name: string) => $(`[data-testid="${name}"]`);

/**
 * App の根の data-screen（起動を終えて画面を描いている時だけ付く）と、字形の読み込みの状態（W3C CSS Font Loading 3）。
 * 先に配置を今決めさせる：WebKit は要る字形の読み込みを配置の中で始めるので、DOM を変えた直後に読むと loaded を見誤り得る
 * （ui の段1設計 決め171）。
 */
async function settled(): Promise<{ screen: string; fonts: string }> {
  return browser.execute(() => {
    document.body.getBoundingClientRect();
    return {
      screen: document.querySelector('[data-testid="app"]')?.getAttribute('data-screen') ?? '',
      fonts: document.fonts.status,
    };
  });
}

/**
 * 今の画面が `screen` になり、字形の読み込みが無くなるまで待つ。字形は font-display: swap なので、届く前の配置で押すと
 * 差し替えの描き直しで押す物がずれ、押しが届かない（W3C WebDriver の Element Click は押す点を決めてから押す。決め171）。
 * 時間切れの文には最後に見た画面と字形の状態を出す。
 */
export async function waitScreen(screen: string, timeout = 30_000): Promise<void> {
  let seen = { screen: '', fonts: '' };
  try {
    await browser.waitUntil(
      async () => {
        seen = await settled();
        return seen.screen === screen && seen.fonts === 'loaded';
      },
      { timeout },
    );
  } catch (e) {
    throw new Error(
      `screen ${screen} did not open (now: ${seen.screen || 'none'}, fonts: ${seen.fonts || 'unknown'}): ${String(e)}`,
      { cause: e },
    );
  }
  await measureAll(screen);
}

/**
 * 画面と、開いている時だけ描かれる部品を開いた状態を、3つの測りで測る（記録だけ。spec の最後の it が並べる。
 * ui の段1設計 決め206）：的の大きさ（T-L4-08。決め174）、字を2.0倍にした時と字間を広げた時の字の欠け（T-L4-11。
 * 決め195）、最小の窓での横のはみ出し（T-L4-12。決め203・205）。spec は状態を開いた所でもこれを呼ぶ。
 */
export async function measureAll(name: string): Promise<void> {
  // Flathub の screenshot の写しの流しは窓が 1000×700 で最小の窓と違うので測らない（測りはふだんの e2e。P-9 の段1設計 決め52）
  if (SHOTS) return;
  // 後から届く中身で配置が動いている間を測らない（決め213）
  await browser.execute(settlePage, QUIET_MS, CAP_MS);
  await measureTargets(name);
  await measureText(name);
  await measureReflow(name);
  // キーボードで届かないスクロールする箱（T-L4-13。決め215）
  await measureScrollers(name);
  // 実の WebView の axe-core（T-L4-14。決め223）
  await measureAxe(name);
}

/**
 * 窓の中を仕様の最小 1024×700 にそろえる（第10章 3.1・2.7「再配置」。T-L4-12。ui の段1設計 決め203・253）。WebDriver で
 * 窓の大きさを置き、中の大きさが落ち着いてから比べ、違えば差（窓の枠）を足して置き直す（論理は window.ts）。そろったか、
 * 最後に読んだ中の大きさ、握った誤りを返す（運び手が窓を変えられない時は偽）。
 */
export async function useMinWindow(): Promise<FitResult> {
  const want = { w: 1024, h: 700 };
  // Flathub の screenshot の写しの流しは手引きの大きさ 1000×700（ナビはアイコンだけ。第10章 3.1。P-9 の段1設計 決め52）
  const size = SHOTS ? { w: 1000, h: 700 } : want;
  return fitInner(
    {
      setOuter: (w, h) => browser.setWindowSize(w, h),
      inner: () => browser.execute(() => ({ w: window.innerWidth, h: window.innerHeight })),
      sleep: (ms) => browser.pause(ms),
      now: () => Date.now(),
    },
    size,
  );
}

/**
 * 要素の click を差し替える（ui の段1設計 決め172。wdio.conf.ts の before で1度）。WebKitWebDriver の押しは、窓の下に
 * はみ出した物や押す直前に動いた物に何も起こさず、誤りも返さない（流れ4 の g14-register、G-01 の始めるボタン）。押す前に
 * 要素を真ん中へ送り、中心が窓の中で矩形が続けて2度同じになるまで待つ。5秒で満たさなければ押さずに、矩形と窓の大きさを出す。
 */
export function installClickGuard(): void {
  browser.overwriteCommand(
    'click',
    async function (this: WebdriverIO.Element, original, options?: unknown) {
      await this.scrollIntoView({ block: 'center', inline: 'nearest', behavior: 'instant' });
      let last = '';
      let seen = 'unread';
      try {
        await browser.waitUntil(
          async () => {
            const r = await browser.execute((el: HTMLElement) => {
              const b = el.getBoundingClientRect();
              const cx = b.left + b.width / 2;
              const cy = b.top + b.height / 2;
              return {
                rect: [b.left, b.top, b.width, b.height].map((v) => Math.round(v)).join(','),
                inside: cx >= 0 && cy >= 0 && cx < window.innerWidth && cy < window.innerHeight,
                view: `${window.innerWidth}x${window.innerHeight}`,
              };
            }, this);
            const settled = r.inside && r.rect === last;
            last = r.rect;
            seen = `${r.rect} in ${r.view}`;
            return settled;
          },
          { timeout: 5_000, interval: 100 },
        );
      } catch (e) {
        throw new Error(
          `${String(this.selector)} is not settled inside the window before the click (${seen}): ${String(e)}`,
          {
            cause: e,
          },
        );
      }
      return original(options as never);
    },
    { attachToElement: true },
  );
}

/** 字形の読み込みが無くなるまで待つ（起動の状態を読む間に出る窓を押す前。決め171）。 */
async function fontsLoaded(timeout = 30_000): Promise<void> {
  await browser.waitUntil(async () => (await settled()).fonts === 'loaded', {
    timeout,
    timeoutMsg: 'fonts did not finish loading',
  });
}

export async function currentScreen(): Promise<string> {
  return (await $('[data-testid="app"]').getAttribute('data-screen')) ?? '';
}

/** 起動の直後：Secret Service の無い Linux では合言葉の窓（第10章 3.6）が出るので開ける。 */
/**
 * 流れと測りの全部を最小の窓で行う（T-L4-12。ui の段1設計 決め203・205）。アプリの根が出た後、最初の画面を待つ前に
 * 呼ぶ（`boot` と流れ1）。Linux の WebKitWebDriver は窓を変えられる（手元で確かめた）ので、変えられなければ止める。
 * ほかの OS で変えられなければ回さず、`NOTICE` の行を記録に出す（known_red.py が notice の注記にする）。そろったら
 * 測りが実の WebView で働く事を確かめる。
 */
export async function enterMinWindow(): Promise<void> {
  // axe-core が実の WebView で働く事を確かめる（窓の大きさに依らない。T-L4-14。決め223）。写しの流しは測らない
  if (!SHOTS) await probeAxe();
  const fit = await useMinWindow();
  setMinWindow(fit.ok);
  // 測った中の大きさと握った誤りを文に出す（別の訳で落ちた時に記録で読む。決め253 (c)）
  const seen = `inner ${fit.view}${fit.error ? `, ${fit.error}` : ''}`;
  if (!fit.ok && process.platform === 'linux')
    throw new Error(`the window could not be set to 1024x700 (T-L4-12): ${seen}`);
  if (!fit.ok) {
    const cap = (browser.capabilities as { setWindowRect?: unknown }).setWindowRect;
    console.warn(
      `NOTICE T-L4-12 is not run on ${process.platform}: the driver could not set the window to 1024x700 (setWindowRect=${String(cap)}, ${seen})`,
    );
    return;
  }
  if (SHOTS) return;
  await probeReflow();
}

export async function boot(passphrase: string): Promise<void> {
  await $('[data-testid="app"]').waitForExist({ timeout: 90_000 });
  await enterMinWindow();
  // 窓は get_startup_state の後に出る。出るまで（出ないなら 6 秒）待つ
  const prompted = await browser
    .waitUntil(() => tid('startup-passphrase').isExisting(), { timeout: 6_000 })
    .catch(() => false);
  if (prompted) {
    // 起動の合言葉の窓の的を測る（根の data-screen が付く前なので名は startup。ui の段1設計 決め179）
    await fontsLoaded();
    await measureAll('startup');
    await tid('startup-passphrase').setValue(passphrase);
    await fontsLoaded();
    await tid('dialog-open').click();
    await browser.waitUntil(async () => !(await tid('startup-passphrase').isExisting()), {
      timeout: 30_000,
      timeoutMsg: 'keystore did not unlock',
    });
  }
}

export async function waitFile(path: string, timeout = 60_000): Promise<void> {
  await browser.waitUntil(() => existsSync(path), { timeout, timeoutMsg: `file ${path} did not appear` });
}

/**
 * 走っているアプリにファイルを渡す：殻をもう1つ起動して path を引数に渡すと、単一起動（tauri-plugin-single-instance）が
 * 1つ目へ argv を送り、落とされたファイル（B-295 の DroppedFiles）として今の画面に届く（第1章 7、app-client `Startup::second_instance`）。
 * OS のファイル選択の窓を使わずに済む（WebDriver は WebView の外に届かない）。
 */
export async function handFiles(paths: string[]): Promise<void> {
  const r = spawnSync(binPath(), paths, { timeout: 30_000, stdio: 'ignore' });
  if (r.error) throw r.error;
  await browser.pause(1500);
}

/**
 * 窓にファイルを落とす：OS が出す落としの事件（`tauri://drag-drop`）と同じ物を、頁の中から窓の main へ出す（tauri 2.12.3 の
 * `emit_to`。WebDriver は OS のドラッグ＆ドロップを打てない）。画面の受け → B-293 `dropped` → 中心 → 受け先の画面までは
 * 本物の道を通る（ui の段1設計 決め156）。
 */
export async function dropFiles(paths: string[]): Promise<void> {
  await browser.execute(async (p: string[]) => {
    const w = window as unknown as {
      __TAURI_INTERNALS__: { invoke: (cmd: string, args: Record<string, unknown>) => Promise<unknown> };
    };
    await w.__TAURI_INTERNALS__.invoke('plugin:event|emit_to', {
      target: { kind: 'AnyLabel', label: 'main' },
      event: 'tauri://drag-drop',
      payload: { paths: p, position: { x: 10, y: 10 } },
    });
  }, paths);
  await browser.pause(1500);
}

/** 頁の例外と未処理の拒否を拾い始める（調べるため）。 */
export async function watchPageErrors(): Promise<void> {
  await browser.execute(() => {
    const w = window as unknown as { __e2eErrors?: string[] };
    w.__e2eErrors = [];
    window.addEventListener('error', (e) =>
      w.__e2eErrors!.push(`error: ${e.message} @${e.filename}:${e.lineno}`),
    );
    window.addEventListener('unhandledrejection', (e) =>
      w.__e2eErrors!.push(
        `rejection: ${JSON.stringify(e.reason, Object.getOwnPropertyNames(e.reason ?? {})).slice(0, 300)}`,
      ),
    );
  });
}

export async function pageErrors(): Promise<string[]> {
  return browser.execute(() => (window as unknown as { __e2eErrors?: string[] }).__e2eErrors ?? []);
}

/** G-25 の上端の保存の状態の時刻（事件 `save_state` の `saved_at`。無ければ空）。 */
export async function savedAt(): Promise<string> {
  const e = tid('g25-save-state');
  return (await e.isExisting()) ? ((await e.getAttribute('data-saved')) ?? '') : '';
}

/**
 * G-25 の上端の保存の状態が `before` から変わるのを待ち、保存の失敗の表示が無い事を確かめて、事件の文書の id が
 * 開いている文書（`g25-state` の `data-target`）と同じかを返す（T-L4-02 の「保存済み」。ui の段1設計 決め238）。
 */
export async function saveStateChanges(before: string): Promise<{ saved: string; sameDocument: boolean }> {
  await browser.waitUntil(async () => (await savedAt()) !== before && (await savedAt()) !== '', {
    timeout: 30_000,
    timeoutMsg: `the save state of G-25 did not change from "${before}"`,
  });
  if (await tid('save-failed').isExisting())
    throw new Error(`G-25 shows a failed save: ${await tid('save-failed').getText()}`);
  const session = (await tid('g25-save-state').getAttribute('data-session')) ?? '';
  const target = (await tid('g25-state').getAttribute('data-target')) ?? '';
  return { saved: await savedAt(), sameDocument: session !== '' && session === target };
}
