// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// T-L3-06（言語の属性）。

// 第10章 2.7 の言語の行（WCAG 3.1.1・3.1.2「全画面の要素の lang を CI で確かめる」）と 5 の字形（BCP 47 の ja・zh-Hans・en）。
// 根と html の lang が画面の言語、描いた全部の lang が3つのどれか、言語の自称の名はその言語の lang の中（WCAG の
// Understanding 3.1.2 の例「Alternative language links」。ui の段1設計 決め176）。
import { mount, unmount, flushSync } from 'svelte';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import App from '../src/App.svelte';
import { LANG_ATTR, MESSAGES } from '../src/lib/i18n';
import type { Lang } from '../src/lib/lang';
import { Router, SCREENS, type ScreenId } from '../src/lib/router.svelte';
import { store } from '../src/lib/store.svelte';
import { screens } from '../src/screens';
import type { T } from '../src/lib/bindings';
import { fixtureOf, useFixtures } from './fixtures';

const STARTUP = fixtureOf('get_startup_state') as T.app_client.commands.startup.StartupState;
const LANGS: Lang[] = ['ja', 'zh', 'en'];
const ALLOWED = new Set(Object.values(LANG_ATTR));
/** 言語の自称の名（文言の設定の言語の選択肢。3言語の文言で同じ字）→ その言語。 */
const AUTONYMS = new Map(LANGS.map((l) => [MESSAGES.ja[`settings.device.display.language.${l}`]!, l]));
const tick = () => new Promise((r) => setTimeout(r, 30));

beforeEach(() => {
  useFixtures();
  store.startup = STARTUP;
  // 前の試験（App）が html に置いた lang に頼らない
  document.documentElement.removeAttribute('lang');
});

afterEach(() => {
  document.body.innerHTML = '';
});

async function render(id: ScreenId, lang: Lang) {
  store.lang = lang;
  const target = document.createElement('main');
  document.body.append(target);
  const router = new Router(() => 'normal');
  router.current = id;
  const app = mount(screens[id], { target, props: { router } });
  flushSync();
  await tick();
  return { target, app };
}

/** 描いた中の言語の自称の名の text の節と、その最も近い lang。 */
function autonymNodes(root: HTMLElement): { name: string; want: string; got: string | null }[] {
  const out: { name: string; want: string; got: string | null }[] = [];
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  for (let n = walker.nextNode(); n; n = walker.nextNode()) {
    const name = (n.textContent ?? '').trim();
    const l = AUTONYMS.get(name);
    if (l)
      out.push({
        name,
        want: LANG_ATTR[l],
        got: n.parentElement?.closest('[lang]')?.getAttribute('lang') ?? null,
      });
  }
  return out;
}

describe('lang of the root (3.1.1)', () => {
  for (const l of LANGS) {
    it(`App and html carry ${LANG_ATTR[l]} when the screen language is ${l}`, async () => {
      const root = document.createElement('div');
      document.body.append(root);
      const app = mount(App, { target: root });
      await tick();
      await tick();
      store.lang = l;
      flushSync();
      expect(document.documentElement.lang).toBe(LANG_ATTR[l]);
      expect(root.querySelector('[data-testid="app"]')?.getAttribute('lang')).toBe(LANG_ATTR[l]);
      unmount(app);
    });
  }
});

describe('lang of the parts on every screen (3.1.2)', () => {
  for (const l of LANGS)
    for (const id of SCREENS) {
      it(`${id} in ${l}: lang values are ja, zh-Hans or en, and language names carry their own lang`, async () => {
        const { target, app } = await render(id, l);
        const bad = [...target.querySelectorAll('[lang]')]
          .map((e) => e.getAttribute('lang')!)
          .filter((v) => !ALLOWED.has(v));
        expect(bad).toEqual([]);
        expect(autonymNodes(target).filter((x) => x.got !== x.want)).toEqual([]);
        unmount(app);
      });
    }
  for (const l of LANGS)
    for (const id of ['G01', 'G04', 'G20'] as ScreenId[]) {
      it(`${id} in ${l} shows the language names (the check above is not empty)`, async () => {
        const { target, app } = await render(id, l);
        expect(autonymNodes(target).length).toBeGreaterThanOrEqual(3);
        unmount(app);
      });
    }
});
