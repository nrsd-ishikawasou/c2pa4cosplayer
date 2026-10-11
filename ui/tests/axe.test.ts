// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// T-L3-03（見やすさの自動の検査）・T-A-01（第10章 2.7 の達成基準のうち機械で見る分）。

// 見やすさの自動の検査（第10章 2.7「CI で自動の検査（axe-core の系統）を全画面に回し、違反があれば止める」、第11章 8.1）。
// jsdom で全画面を mount して axe-core を回す。中心の代わりは setInvoke。jsdom では配置と色が無いので、その規則は除く（下の DISABLED）。
// 実機のブラウザでの検査は未確認（P-10 段1設計 11）。
import axe from 'axe-core';
import { mount, unmount, flushSync } from 'svelte';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { Router, SCREENS } from '../src/lib/router.svelte';
import { store } from '../src/lib/store.svelte';
import { screens } from '../src/screens';
import type { T } from '../src/lib/bindings';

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

// 中心の代わりは L1 の試験が書いた fixtures（第17稿 5.7）。起動の状態だけは試験ごとに差し替える。
import { fixtureOf, useFixtures } from './fixtures';
const STARTUP = fixtureOf('get_startup_state') as T.app_client.commands.startup.StartupState;

beforeEach(() => {
  useFixtures();
  store.startup = STARTUP;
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
