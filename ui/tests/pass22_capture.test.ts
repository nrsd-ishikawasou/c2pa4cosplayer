// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 通しの22番目 P-14（ブラウザの拡張）で足した画面の振る舞い（P-14 の段1設計 決め14・16、ui の段1設計 決め73、
// P-14 の段2設計 2026-12-11 の項6）：届いた拡張の記録の帯と G-21 の知らせから G-14 へ、G-20 の拡張の保存の場所。
import { mount, unmount, flushSync } from 'svelte';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { Router } from '../src/lib/router.svelte';
import { store } from '../src/lib/store.svelte';
import { screens } from '../src/screens';
import { setInvoke } from '../src/lib/runtime';
import App from '../src/App.svelte';
import type { T } from '../src/lib/bindings';
import { fixtureOf } from './fixtures';

type Call = { cmd: string; args?: Record<string, unknown> };
type Answer = (args?: Record<string, unknown>) => unknown;

const STARTUP = fixtureOf('get_startup_state') as T.app_client.commands.startup.StartupState;
const WACZ = '/home/u/Downloads/c2pa4cosplayer/capture-20261211T010203-site.test.wacz';
const PAGE = 'https://site.test/p?x=1';
const tick = () => new Promise((r) => setTimeout(r, 30));
const mounted: Record<string, unknown>[] = [];

beforeEach(() => {
  store.startup = { ...STARTUP, state: 'normal', has_identity: true, successor_instance: false };
  store.lang = 'ja';
  store.busy = null;
  store.progress = null;
  store.settings = [];
  store.notices = [];
  store.banners = [];
});

afterEach(() => {
  for (const c of mounted.splice(0)) unmount(c);
  document.body.innerHTML = '';
});

/** 命令を記録し、答えの無い命令は fixture（無ければ null）を返す。 */
function record(answers: Record<string, Answer>): Call[] {
  const calls: Call[] = [];
  setInvoke(async (cmd, args) => {
    calls.push({ cmd, args });
    const f = answers[cmd];
    if (f) return (await f(args)) as never;
    try {
      return fixtureOf(cmd) as never;
    } catch {
      return null as never;
    }
  });
  return calls;
}
const argsOf = (calls: Call[], cmd: string) => calls.filter((c) => c.cmd === cmd).map((c) => c.args);

function mountScreen(id: keyof typeof screens, params: Record<string, unknown> = {}) {
  const target = document.createElement('main');
  document.body.append(target);
  const router = new Router(() => 'normal');
  router.current = id;
  router.params = params;
  mounted.push(mount(screens[id], { target, props: { router } }) as Record<string, unknown>);
  flushSync();
  return { target, router };
}

describe('capture_banner', () => {
  it('届いた記録の帯だけに「開く」があり、押すと G-14 に記録と URL が入る。受け取れない時はファイルを選ばせる', async () => {
    const calls = record({
      get_startup_state: () => ({ ...STARTUP, state: 'normal', has_identity: true, consented_version: '1' }),
      crash_reports: () => [],
      notices: () => [],
      tsa_accounts: () => [],
      normalize_url: () => null,
      pick_files: () => [],
    });
    const root = document.createElement('div');
    document.body.append(root);
    mounted.push(mount(App, { target: root }) as Record<string, unknown>);
    await tick();
    await tick();
    flushSync();
    store.receive({ kind: 'notice', key: 'notice.save_failed', number: null, args: {} } as never);
    store.receive({
      kind: 'notice',
      key: 'notice.capture_arrived',
      number: null,
      args: { host: { Text: 'site.test' }, path: { Text: WACZ }, url: { Text: PAGE } },
    } as never);
    flushSync();
    const banners = [...document.querySelectorAll('.banner')];
    expect(banners).toHaveLength(2);
    expect(banners[0]!.querySelector('.open')).toBeNull();
    expect(banners[1]!.textContent).toContain('拡張の記録が届きました（site.test）');
    (banners[1]!.querySelector('.open') as HTMLButtonElement).click();
    await tick();
    flushSync();
    expect(document.querySelector('#g14-title')).not.toBeNull();
    expect((document.querySelector('#url') as HTMLInputElement).value).toBe(PAGE);
    expect(document.body.textContent).toContain(WACZ);
    expect(argsOf(calls, 'normalize_url')).toEqual([{ url: PAGE }]);
    // 受け取れなかった時は G-14 でページの記録のファイルを選ばせる
    store.receive({
      kind: 'notice',
      key: 'notice.capture_failed',
      number: 'INP-020',
      args: { path: { Text: '/x.wacz' } },
    } as never);
    flushSync();
    const failed = [...document.querySelectorAll('.banner')].find((b) =>
      b.textContent?.includes('受け取れませんでした'),
    );
    expect(failed?.textContent).toContain('INP-020');
    (failed!.querySelector('.open') as HTMLButtonElement).click();
    await tick();
    expect(argsOf(calls, 'pick_files')).toContainEqual({ filter: ['wacz'] });
  });
});

describe('capture_notice', () => {
  it('G-21 の届いた記録は既読にして、G-14 を記録と URL を入れて開く', async () => {
    const item = {
      id: 'capture:abc',
      kind: 'capture',
      key: 'notice.capture_arrived',
      date: '2026-12-11T01:02:03Z',
      number: null,
      detail: { path: WACZ, url: PAGE, host: 'site.test' },
      read: false,
    };
    const calls = record({ notices: () => [item], mark_read: () => null });
    const { target, router } = mountScreen('G21');
    await tick();
    flushSync();
    const row = [...target.querySelectorAll<HTMLButtonElement>('button.notice')].find((b) =>
      b.textContent?.includes('拡張の記録が届きました（site.test）'),
    );
    expect(row).toBeDefined();
    row!.click();
    await tick();
    expect(argsOf(calls, 'mark_read')).toEqual([{ id: 'capture:abc' }]);
    expect(router.current).toBe('G14');
    expect(router.params).toEqual({ wacz: WACZ, url: PAGE });
  });
});

describe('g20_watch_folder', () => {
  it('拡張の保存の場所は選んでいない時に既定を示し、選ぶと設定に書く（P-14 の決め14）', async () => {
    const calls = record({
      get_settings: () => [
        { key: 'device.registration.watch_folder', value: null, is_default: true, device_scoped: true },
      ],
      pick_folder: () => '/w',
      set_setting: () => null,
    });
    const { target } = mountScreen('G20');
    await tick();
    flushSync();
    expect(target.textContent).toContain('ダウンロードの下の c2pa4cosplayer');
    (target.querySelector('[data-testid="g20-watch-folder"]') as HTMLButtonElement).click();
    await tick();
    expect(argsOf(calls, 'set_setting')).toContainEqual({
      key: 'device.registration.watch_folder',
      value: '/w',
    });
  });
});
