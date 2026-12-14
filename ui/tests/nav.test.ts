// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// T-L3-01（遷移）の続き：どの画面にもヘルプの印（第10章 3.2「どの画面 → G-22：ヘルプの印、F1 キー」、2.7 の一貫性
// 「ヘルプの入口は全画面の同じ位置」、DD-10-3）。初回の入力の前と確かめるだけの状態でもナビを出し、開けない画面の項目は
// 押せない形にする。ui の段1設計 決め184。
import { mount, unmount } from 'svelte';
import { afterEach, describe, expect, it } from 'vitest';
import App from '../src/App.svelte';
import { setInvoke } from '../src/lib/runtime';
import { store } from '../src/lib/store.svelte';
import type { T } from '../src/lib/bindings';
import { fixtureOf } from './fixtures';

const STARTUP = fixtureOf('get_startup_state') as T.app_client.commands.startup.StartupState;
const tick = () => new Promise((r) => setTimeout(r, 30));

afterEach(() => {
  document.body.innerHTML = '';
});

describe('help entry on every screen (第10章 3.2・2.7)', () => {
  for (const state of ['before_first_run', 'verify_only'] as const) {
    it(`${state}: the nav shows help (G-22) as operable and the screens it cannot open as disabled`, async () => {
      setInvoke(async (cmd) => {
        if (cmd === 'get_startup_state') return { ...STARTUP, state, has_identity: false } as never;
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
      const help = root.querySelector<HTMLButtonElement>('[data-testid="nav-G22"]');
      expect(help, 'nav-G22').not.toBeNull();
      expect(help!.disabled).toBe(false);
      expect(root.querySelector<HTMLButtonElement>('[data-testid="nav-G07"]')!.disabled).toBe(true);
      unmount(app);
    });
  }
});
