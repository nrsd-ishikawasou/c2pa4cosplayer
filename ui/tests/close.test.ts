// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// ui の決め245（app-client の決め173 (D)、第1章 10.5）：長い処理の途中の閉じるで中心が `close_blocked` を送ると、App が
// 確かめの窓（処理の名つき）を出す。「止めて閉じる」は `confirm_close` の後に窓を閉じ、「閉じない」は何もしない。
import { mount, unmount } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import App from '../src/App.svelte';
import { setInvoke } from '../src/lib/runtime';
import { store } from '../src/lib/store.svelte';
import type { T } from '../src/lib/bindings';
import { fixtureOf } from './fixtures';
import ja from '../../i18n/ja.json';

const JA = ja as Record<string, string>;
/** 確かめの本文（処理の名を差し込んだ物）。 */
const body = (op: string) => (JA['dialog.close_busy.body'] ?? '').replace('{op}', JA[op] ?? '');
const { closed } = vi.hoisted(() => ({ closed: [] as string[] }));
vi.mock('@tauri-apps/api/window', () => ({
  getCurrentWindow: () => ({
    close: async () => {
      closed.push('close');
    },
  }),
}));

const STARTUP = fixtureOf('get_startup_state') as T.app_client.commands.startup.StartupState;
const tick = () => new Promise((r) => setTimeout(r, 30));

afterEach(() => {
  document.body.innerHTML = '';
  store.closeBlocked = false;
  store.busy = null;
  closed.length = 0;
});

async function mountApp(calls: string[]) {
  setInvoke(async (cmd) => {
    calls.push(cmd);
    if (cmd === 'get_startup_state') return { ...STARTUP, state: 'normal', has_identity: true } as never;
    try {
      return fixtureOf(cmd) as never;
    } catch {
      return null as never;
    }
  });
  store.lang = 'ja';
  const root = document.createElement('div');
  document.body.append(root);
  const app = mount(App, { target: root });
  await tick();
  await tick();
  return app;
}

describe('close_blocked asks before stopping', () => {
  it('「止めて閉じる」で中心に印を立ててから窓を閉じる', async () => {
    const calls: string[] = [];
    const app = await mountApp(calls);
    store.busy = 'export';
    store.receive({ kind: 'close_blocked' });
    await tick();
    expect(document.body.querySelector('[data-testid="dialog-body"]')?.textContent).toBe(
      body('dialog.close_busy.op.export'),
    );
    document.body.querySelector<HTMLButtonElement>('[data-testid="dialog-close"]')!.click();
    await tick();
    await tick();
    expect(calls).toContain('confirm_close');
    expect(closed).toEqual(['close']);
    expect(document.body.querySelector('[data-testid="dialog-body"]')).toBeNull();
    unmount(app);
  });

  it('「閉じない」は印を立てず窓も閉じない（処理の名が無ければ「処理」）', async () => {
    const calls: string[] = [];
    const app = await mountApp(calls);
    store.receive({ kind: 'close_blocked' });
    await tick();
    expect(document.body.querySelector('[data-testid="dialog-body"]')?.textContent).toBe(
      body('dialog.close_busy.op.other'),
    );
    document.body.querySelector<HTMLButtonElement>('[data-testid="dialog-cancel"]')!.click();
    await tick();
    expect(calls).not.toContain('confirm_close');
    expect(closed).toEqual([]);
    expect(document.body.querySelector('[data-testid="dialog-body"]')).toBeNull();
    unmount(app);
  });
});
