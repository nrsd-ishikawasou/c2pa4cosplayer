// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// T-L3-07（焦点の順序）。

// 第10章 2.7 の焦点の行「焦点の順序を画面ごとに文書化する」（WCAG 2.4.3）：画面ごとの焦点の順序を、画面の描きから
// 生成物 dev/generated/focus-order.json に置き、今の画面と同じかを見る。正の tabindex を使わないので順序は DOM の順
// （WCAG の失敗の例 F44）。キーボードだけの操作の手順（T-L6-09）はこの順で巡る。ui の段1設計 決め178。
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { mount, unmount, flushSync } from 'svelte';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { FOCUSABLE } from '../src/lib/a11y';
import { Router, SCREENS, type ScreenId } from '../src/lib/router.svelte';
import { store } from '../src/lib/store.svelte';
import { screens } from '../src/screens';
import type { T } from '../src/lib/bindings';
import { fixtureOf, useFixtures } from './fixtures';

const OUT = join(__dirname, '..', '..', 'dev', 'generated', 'focus-order.json');
const STARTUP = fixtureOf('get_startup_state') as T.app_client.commands.startup.StartupState;
const tick = () => new Promise((r) => setTimeout(r, 30));
type Entry = { kind: string; name: string };

beforeEach(() => {
  useFixtures();
  store.startup = STARTUP;
  store.lang = 'ja';
});

afterEach(() => {
  document.body.innerHTML = '';
});

const squash = (s: string | null | undefined) => (s ?? '').replace(/\s+/g, ' ').trim();

function entry(el: HTMLElement): Entry {
  const role = el.getAttribute('role');
  const type = el instanceof HTMLInputElement ? `:${el.type}` : '';
  const label =
    el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement || el instanceof HTMLSelectElement
      ? squash(el.labels?.[0]?.textContent)
      : '';
  // 中身の字は読み上げと同じく aria-hidden の中を除く（G-21 の未読の印「●」。ui の決め191）
  const shown = el.cloneNode(true) as HTMLElement;
  shown.querySelectorAll('[aria-hidden="true"]').forEach((n) => n.remove());
  // aria-labelledby が指す要素の字（select は選んだ option の字。AccName 1.2 の 2B・2E。G-10 の見本の区画。決め215）
  const labelledBy = squash(
    (el.getAttribute('aria-labelledby') ?? '')
      .split(/\s+/)
      .filter(Boolean)
      .map((id) => {
        const r = document.getElementById(id);
        return r instanceof HTMLSelectElement
          ? (r.selectedOptions[0]?.textContent ?? '')
          : (r?.textContent ?? '');
      })
      .join(' '),
  );
  const name =
    el.getAttribute('data-testid') ||
    squash(el.getAttribute('aria-label')) ||
    labelledBy ||
    label ||
    squash(shown.textContent).slice(0, 40);
  return { kind: role ?? `${el.tagName.toLowerCase()}${type}`, name };
}

async function render(id: ScreenId) {
  const target = document.createElement('main');
  document.body.append(target);
  const router = new Router(() => 'normal');
  router.current = id;
  const app = mount(screens[id], { target, props: { router } });
  flushSync();
  await tick();
  await tick();
  flushSync();
  return { target, app };
}

describe('focus order (第10章 2.7)', () => {
  it('dev/generated/focus-order.json matches the screens', async () => {
    const out: Record<string, Entry[]> = {};
    for (const id of SCREENS) {
      const { target, app } = await render(id);
      out[id] = [...target.querySelectorAll<HTMLElement>(FOCUSABLE)].map(entry);
      unmount(app);
      document.body.innerHTML = '';
    }
    const text = JSON.stringify({ schema: 'nrsd.generated.focus_order/1', screens: out }, null, 2) + '\n';
    if (process.env.NRSD_WRITE_FOCUS_ORDER === '1') writeFileSync(OUT, text);
    const now = existsSync(OUT) ? readFileSync(OUT, 'utf8') : '';
    expect(now, 'cd ui && NRSD_WRITE_FOCUS_ORDER=1 npx vitest run tests/focus.test.ts で作り直す').toBe(text);
  }, 30_000);
  for (const id of SCREENS) {
    it(`${id} has no positive tabindex (the order is the DOM order)`, async () => {
      const { target, app } = await render(id);
      const bad = [...target.querySelectorAll('[tabindex]')]
        .map((e) => e.getAttribute('tabindex')!)
        .filter((v) => Number(v) > 0);
      expect(bad).toEqual([]);
      unmount(app);
    });
  }
});
