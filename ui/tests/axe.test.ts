// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// T-L3-03（見やすさの自動の検査）・T-A-01（第10章 2.7 の達成基準のうち機械で見る分）。

// 見やすさの自動の検査（第10章 2.7「CI で自動の検査（axe-core の系統）を全画面に回し、違反があれば止める」、第11章 8.1）。
// jsdom で全画面を mount して axe-core を回す。中心の代わりは setInvoke。jsdom では配置と色が無いので、その規則は除く（下の DISABLED）。
// 実の WebView では、e2e の T-L4-14 が DISABLED の規則も含めて全画面と開いている部品に回す（target-size を除く。
// ui/e2e/helpers/targets.ts の measureAxe。ui の段1設計 決め223）。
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
/** 既定で回らない試しの規則（tag `experimental`）のうち WCAG の A・AA に当たる物（axe-core 4.11 の `getRules`。
 *  第10章 2.7 は A・AA を全部満たす。ui の段1設計 決め191）。 */
const EXPERIMENTAL_A_AA = ['css-orientation-lock', 'p-as-heading', 'table-fake-caption'];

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
        rules: Object.fromEntries([
          ...DISABLED.map((r) => [r, { enabled: false }]),
          ...EXPERIMENTAL_A_AA.map((r) => [r, { enabled: true }]),
        ]),
        resultTypes: ['violations'],
      });
      const text = results.violations
        .map((v) => `${v.id}: ${v.help}\n  ${v.nodes.map((n) => n.html.slice(0, 120)).join('\n  ')}`)
        .join('\n');
      expect(results.violations, text).toEqual([]);
      expect(labelInName(target)).toEqual([]);
      unmount(app);
    });
  }
});

// 試しの規則が jsdom の上で働くか（違反の0件を確かめと取らない。ui の決め191 の AX1）：わざと違反する小さな文書に当てる。
// `label-content-name-mismatch`（2.5.3）と `td-has-header`（1.3.1）は、見えるか・データの表かを配置で決めるので jsdom では
// 当たる要素が無く、わざと違反させても何も出さなかった（1度流して確かめた）。2.5.3 は下の labelInName で見る。表の部品は
// どの列にも `scope="col"` の見出しを持ち、描く画面に表は無い。
describe('the experimental A/AA rules work in jsdom', () => {
  const cases: [string, string][] = [
    [
      'p-as-heading',
      '<p style="font-weight:bold;font-size:200%">Title of the part</p><p>First paragraph of the body text here.</p><p>Second paragraph of the body text here.</p>',
    ],
    [
      'table-fake-caption',
      '<table><tr><td colspan="2">Caption in a cell</td></tr><tr><th>A</th><th>B</th></tr><tr><td>1</td><td>2</td></tr></table>',
    ],
    [
      'css-orientation-lock',
      '<style>@media (orientation: portrait) { html { transform: rotate(90deg); } }</style><p>x</p>',
    ],
  ];
  for (const [rule, html] of cases) {
    it(rule, async () => {
      const target = document.createElement('main');
      target.innerHTML = html;
      document.body.append(target);
      const results = await axe.run(document, {
        runOnly: { type: 'rule', values: [rule] },
        rules: { [rule]: { enabled: true } },
      });
      expect(results.violations.map((v) => v.id)).toEqual([rule]);
    });
  }
  it('labelInName (2.5.3)', () => {
    const target = document.createElement('main');
    target.innerHTML = [
      '<button aria-label="Delete the file">Rename</button>',
      '<button aria-label="Rename the template">Rename</button>',
      '<button aria-label="名前を変える">…</button>',
      '<button aria-label="SAVE now">Save!</button>',
      '<button aria-label="Close"><span aria-hidden="true">×</span></button>',
      '<section aria-label="Tools">Many words that are not a label</section>',
    ].join('');
    document.body.append(target);
    expect(labelInName(target)).toEqual(['button aria-label="Delete the file" text="Rename"']);
  });
});

/** 2.5.3 名に見える字（W3C の Understanding 2.5.3）：押せる要素の aria-label は、見える字（aria-hidden の中を除く）を含む。
 *  記号として使う字（1字や、字と数字の無い物。「…」「×」）は見える字の名とみなさない。大文字小文字・句読点・空白は比べない。
 *  axe の `label-content-name-mismatch` は jsdom で働かないので、本文の定めをここで当てる（ui の決め191）。 */
function labelInName(root: Element): string[] {
  const sel = [
    'button',
    'a[href]',
    'summary',
    '[role="button"]',
    '[role="link"]',
    '[role="checkbox"]',
    '[role="radio"]',
    '[role="tab"]',
    '[role="switch"]',
    '[role="menuitem"]',
    '[role="option"]',
  ].join(',');
  const norm = (s: string) => s.toLowerCase().replace(/[\p{P}\p{S}\s]/gu, '');
  const bad: string[] = [];
  for (const el of Array.from(root.querySelectorAll<HTMLElement>(sel))) {
    const name = el.getAttribute('aria-label');
    if (!name) continue;
    const shown = el.cloneNode(true) as HTMLElement;
    shown.querySelectorAll('[aria-hidden="true"]').forEach((n) => n.remove());
    const text = (shown.textContent ?? '').replace(/\s+/g, ' ').trim();
    const t = norm(text);
    if (t.length <= 1 || !/[\p{L}\p{N}]/u.test(t)) continue;
    if (!norm(name).includes(t)) bad.push(`${el.tagName.toLowerCase()} aria-label="${name}" text="${text}"`);
  }
  return bad;
}
