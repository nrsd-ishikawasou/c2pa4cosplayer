// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 見やすさの自動の検査（第10章 2.7「CI で自動の検査（axe-core の系統）を全画面に回し、違反があれば止める」、第11章 8.1）。
// jsdom で全画面を mount して axe-core を回す。中心の代わりは setInvoke。jsdom では配置と色が無いので、その規則は除く（下の DISABLED）。
// 実機のブラウザでの検査は未確認（P-10 段1設計 11）。
import axe from 'axe-core';
import { mount, unmount, flushSync } from 'svelte';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setInvoke } from '../src/lib/api';
import { Router, SCREENS } from '../src/lib/router.svelte';
import { store } from '../src/lib/store.svelte';
import { screens } from '../src/screens';

/** jsdom では判定できない規則（色の対比・大きさ・位置）。ui/tests/a11y.test.ts が色の対比を式で確かめる。 */
const DISABLED = [
  'color-contrast',
  'color-contrast-enhanced',
  'target-size',
  'scrollable-region-focusable',
  'region',
  'page-has-heading-one',
  'landmark-one-main',
  'bypass',
];

/** 中心の代わり：命令ごとの返り値。無い命令は空の object（画面は空の記録として描く）。 */
const DEFAULTS: Record<string, unknown> = {
  get_startup_state: {
    state: 'normal',
    lang: 'ja',
    app_version: '0.1.0',
    consented_version: '1',
    terms_changed: false,
    keystore_locked: false,
    last_exit_was_clean: true,
    has_identity: true,
  },
  get_terms: { version: '1', effective_date: '2026-10-10', text: 'x', summary: 'x' },
  webview_info: { name: 'jsdom', version: '0' },
  notice_code: { code: 'NRSD-00000-00000-00000-00000', accounts: [] },
  keystore_status: { locked: false, kind: 'memory' },
};
const LIST_LIKE =
  /^(list|search|find|recent|history|templates|works|cases|peers|notices|destinations|get_notices|get_history)/;

beforeEach(() => {
  setInvoke(async (cmd: string) => {
    if (cmd in DEFAULTS) return DEFAULTS[cmd] as never;
    if (LIST_LIKE.test(cmd)) return [] as never;
    return {} as never;
  });
  store.startup = DEFAULTS.get_startup_state as never;
  store.lang = 'ja';
});

afterEach(() => {
  document.body.innerHTML = '';
});

describe('axe-core on every screen (jsdom)', () => {
  for (const id of SCREENS) {
    it(`${id} has no axe violations`, async () => {
      const target = document.createElement('main');
      document.body.append(target);
      const router = new Router(() => 'normal');
      router.current = id;
      const app = mount(screens[id], { target, props: { router } });
      flushSync();
      // 中心の代わりの応答が描かれるのを待つ
      await new Promise((r) => setTimeout(r, 30));
      const results = await axe.run(target, {
        rules: Object.fromEntries(DISABLED.map((r) => [r, { enabled: false }])),
        resultTypes: ['violations'],
      });
      const text = results.violations
        .map((v) => `${v.id}: ${v.help}\n  ${v.nodes.map((n) => n.html.slice(0, 120)).join('\n  ')}`)
        .join('\n');
      expect(results.violations, text).toEqual([]);
      unmount(app);
    });
  }
});
