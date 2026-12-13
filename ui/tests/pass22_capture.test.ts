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
import { dispatchDrop } from '../src/lib/events';
import { dropTarget } from '../src/lib/drop';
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

// ui の決め157（(66)。第1章 10.8、第5章 5）：G-20 で同封文書の国を参照情報の国から選び、選ぶたびに設定に書く
describe('g20_countries', () => {
  it('国を選ぶと設定に書き、参照情報の国が無い時は今の値を字で示す', async () => {
    const setting = { key: 'rights.countries', value: ['JP'], is_default: false, device_scoped: false };
    const calls = record({
      get_settings: () => [setting],
      available_countries: () => ['CN', 'JP', 'US'],
      set_setting: () => null,
    });
    const { target } = mountScreen('G20');
    await tick();
    flushSync();
    const boxes = [...target.querySelectorAll<HTMLInputElement>('input[name="rights.countries"]')];
    expect(boxes.map((b) => b.value)).toEqual(['CN', 'JP', 'US']);
    expect(boxes.filter((b) => b.checked).map((b) => b.value)).toEqual(['JP']);
    boxes[2]!.click();
    await tick();
    expect(argsOf(calls, 'set_setting')).toContainEqual({ key: 'rights.countries', value: ['JP', 'US'] });
    for (const c of mounted.splice(0)) unmount(c);
    document.body.innerHTML = '';
    record({ get_settings: () => [setting], available_countries: () => [] });
    const again = mountScreen('G20');
    await tick();
    flushSync();
    expect(again.target.querySelector('input[name="rights.countries"]')).toBeNull();
    expect(again.target.textContent).toContain('JP');
  });
});

// ui の決め115（(34)。第10章 2.6・3.7 の表の後、第2章 4.2）：帯だけで出す知らせのうち、直す操作が別の画面にある物に
// 「開く」を1つ出し、その画面へ移る。原本の帯は件数と直し方を示し、G-12 を原本に問題がある作品に絞って開く。
describe('banner_opens_the_fixing_screen', () => {
  async function mountApp() {
    record({
      get_startup_state: () => ({ ...STARTUP, state: 'normal', has_identity: true, consented_version: '1' }),
      crash_reports: () => [],
      notices: () => [],
      tsa_accounts: () => [],
    });
    const root = document.createElement('div');
    document.body.append(root);
    mounted.push(mount(App, { target: root }) as Record<string, unknown>);
    await tick();
    await tick();
    flushSync();
  }
  const notice = (key: string, args: Record<string, unknown> = {}, number: string | null = null) => {
    store.receive({ kind: 'notice', key, number, args } as never);
    flushSync();
  };

  it('原本の帯は件数と直し方を示し、「開く」で G-12 を原本に問題がある作品だけに絞って開く', async () => {
    await mountApp();
    notice('notice.originals', { n: { Number: 1 } });
    const b = [...document.querySelectorAll('.banner')].find((x) => x.textContent?.includes('原本を探す'));
    expect(b?.textContent).toContain('1 件');
    (b!.querySelector('.open') as HTMLButtonElement).click();
    await tick();
    await tick();
    flushSync();
    expect(document.querySelector('#g12-title')).not.toBeNull();
    // fixture の original_issues は fixed-1 だけに問題がある。fixed-4 は出ない
    expect(document.body.textContent).toContain('fixed-1');
    expect(document.body.textContent).not.toContain('fixed-4');
    const only = document.querySelector('[data-testid="g12-only-original-issues"]') as HTMLInputElement;
    expect(only.checked).toBe(true);
    // G-12 を開いている間に届いた帯から開いても絞る（App は同じ画面を据え直さない）
    only.click();
    flushSync();
    expect(document.body.textContent).toContain('fixed-4');
    notice('notice.originals', { n: { Number: 1 } });
    const again = [...document.querySelectorAll('.banner')].at(-1)!;
    (again.querySelector('.open') as HTMLButtonElement).click();
    await tick();
    flushSync();
    expect(
      (document.querySelector('[data-testid="g12-only-original-issues"]') as HTMLInputElement).checked,
    ).toBe(true);
    expect(document.body.textContent).not.toContain('fixed-4');
  });

  it('文が別の画面の操作を求める帯は、その画面へ移る', async () => {
    const cases: [string, string | null, string][] = [
      ['notice.evidence_missing', 'CAS-005', 'g06'],
      ['notice.chain_broken', 'STO-001', 'g06'],
      ['notice.records_set_aside', null, 'g06'],
      ['notice.identity_diverged', null, 'g03'],
      ['notice.backup_verify_failed', 'BAK-011', 'g05'],
    ];
    for (const [key, number, screen] of cases) {
      await mountApp();
      notice(key, { n: { Number: 1 }, name: { Text: 'x.json' } }, number);
      const b = [...document.querySelectorAll('.banner')].at(-1)!;
      (b.querySelector('.open') as HTMLButtonElement).click();
      await tick();
      flushSync();
      expect(document.querySelector(`#${screen}-title`), key).not.toBeNull();
      for (const c of mounted.splice(0)) unmount(c);
      document.body.innerHTML = '';
      store.banners = [];
    }
  });

  it('文に別の画面の操作が無い帯には「開く」が無い', async () => {
    await mountApp();
    notice('notice.backup_verify_space', {}, 'BAK-008');
    notice('notice.model_fault', {});
    const banners = [...document.querySelectorAll('.banner')];
    expect(banners).toHaveLength(2);
    for (const b of banners) expect(b.querySelector('.open')).toBeNull();
  });
});

// ui の決め116（(35c)。第10章 3.7 の表の後、台帳 UPD-002「手動の入れ直しを案内」）：更新の取得の失敗の帯と G-21 の行の
// 「開く」は、公開ページの画面の言語の入口（「入手」の節が配布物へ結ぶ）を閲覧器で開く。検証に通らない更新には出さない。
describe('update_failed_opens_the_public_site', () => {
  it('帯と G-21 の行から、画面の言語の公開ページの入口を開く', async () => {
    const calls = record({
      get_startup_state: () => ({ ...STARTUP, state: 'normal', has_identity: true, consented_version: '1' }),
      crash_reports: () => [],
      notices: () => [],
      tsa_accounts: () => [],
      open_url: () => null,
    });
    const root = document.createElement('div');
    document.body.append(root);
    mounted.push(mount(App, { target: root }) as Record<string, unknown>);
    await tick();
    await tick();
    flushSync();
    store.receive({ kind: 'notice', key: 'notice.update_unverified', number: 'UPD-003', args: {} } as never);
    store.receive({ kind: 'notice', key: 'notice.update_failed', number: 'UPD-002', args: {} } as never);
    flushSync();
    const [unverified, failed] = [...document.querySelectorAll('.banner')];
    expect(unverified!.querySelector('.open')).toBeNull();
    (failed!.querySelector('.open') as HTMLButtonElement).click();
    await tick();
    expect(argsOf(calls, 'open_url')).toEqual([{ url: 'https://c2pa4cosplayer.nrsd.jp/ja/' }]);
    for (const c of mounted.splice(0)) unmount(c);
    document.body.innerHTML = '';
    // G-21 の行も同じ所を開く
    const calls21 = record({
      notices: () => [
        {
          id: 'update_failed',
          kind: 'update',
          key: 'notice.update_failed',
          date: null,
          number: 'UPD-002',
          detail: {},
          read: false,
        },
      ],
      mark_read: () => null,
      open_url: () => null,
    });
    const { target } = mountScreen('G21');
    await tick();
    flushSync();
    const row = [...target.querySelectorAll<HTMLButtonElement>('button.notice')].find((b) =>
      b.textContent?.includes('UPD-002'),
    );
    row!.click();
    await tick();
    await tick();
    expect(argsOf(calls21, 'open_url')).toEqual([{ url: 'https://c2pa4cosplayer.nrsd.jp/ja/' }]);
  });
});

/** ui の段1設計 決め156：窓に落とした物は、今の画面が受け先の時だけ `dropped` で中心へ渡す（第10章 8）。 */
describe('window_drop', () => {
  it('受け先は G-06・G-07・G-08・G-13・G-14 で、消した後は無い', () => {
    for (const s of ['G06', 'G07', 'G08', 'G13', 'G14']) expect(dropTarget(s, false)).toBe(s);
    for (const s of ['G09', 'G12', 'G20', 'G25']) expect(dropTarget(s, false)).toBeNull();
    expect(dropTarget('G13', true)).toBeNull();
  });

  it('G-13 で落とすと画面の番号を付けて渡し、受け先でない G-20 と消した後は渡さない', async () => {
    store.wipeFailed = [];
    const calls = record({
      get_startup_state: () => ({ ...STARTUP, state: 'normal', has_identity: true, consented_version: '1' }),
      crash_reports: () => [],
      notices: () => [],
      tsa_accounts: () => [],
      dropped: () => null,
    });
    const root = document.createElement('div');
    document.body.append(root);
    mounted.push(mount(App, { target: root }) as Record<string, unknown>);
    await tick();
    await tick();
    flushSync();
    (document.querySelector('[data-testid="nav-G13"]') as HTMLButtonElement).click();
    await tick();
    flushSync();
    dispatchDrop(['/home/u/Pictures/a.jpg']);
    await tick();
    expect(argsOf(calls, 'dropped')).toEqual([{ paths: ['/home/u/Pictures/a.jpg'], screen: 'G13' }]);
    // 受け先でない画面では渡さない
    (document.querySelector('[data-testid="nav-G20"]') as HTMLButtonElement).click();
    await tick();
    flushSync();
    dispatchDrop(['/home/u/Pictures/b.jpg']);
    await tick();
    expect(argsOf(calls, 'dropped')).toHaveLength(1);
    // 記録を消して消せなかった物を示している間は渡さない
    (document.querySelector('[data-testid="nav-G13"]') as HTMLButtonElement).click();
    await tick();
    flushSync();
    store.wipeFailed = [['keystore', 'AUT-005']];
    dispatchDrop(['/home/u/Pictures/c.jpg']);
    await tick();
    expect(argsOf(calls, 'dropped')).toHaveLength(1);
    store.wipeFailed = [];
  });
});
