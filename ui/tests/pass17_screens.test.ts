// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 通しの17番目の画面の振る舞い（段1設計 決め31〜34、段2設計 2026-12-10 の 1〜6）。
// grants_screens：G-08 は使える承認書だけを選べ、合わない枚数を示す。G-18 の「更新する」と取り込みの絞り。
// errata_flow：G-12 は出力の場所が無い時だけ既定の場所から選ばせる。long_jobs：G-14 の段と取り消し、G-09 の取り消し。
import { mount, flushSync } from 'svelte';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { Router } from '../src/lib/router.svelte';
import { store } from '../src/lib/store.svelte';
import { screens } from '../src/screens';
import { AppError, setInvoke } from '../src/lib/runtime';
import type { T } from '../src/lib/bindings';
import { fixtureOf } from './fixtures';

type AppState = T.app_client.AppState;
type Call = { cmd: string; args?: Record<string, unknown> };
type Answer = (args?: Record<string, unknown>) => unknown;

const STARTUP = fixtureOf('get_startup_state') as T.app_client.commands.startup.StartupState;
const tick = () => new Promise((r) => setTimeout(r, 30));

beforeEach(() => {
  store.startup = { ...STARTUP, successor_instance: false };
  store.lang = 'ja';
  store.busy = null;
  store.progress = null;
  store.peerEvents = [];
});

afterEach(() => {
  document.body.innerHTML = '';
});

function mountScreen(
  id: keyof typeof screens,
  params: Record<string, unknown> = {},
  state: AppState = 'normal',
) {
  const target = document.createElement('main');
  document.body.append(target);
  const router = new Router(() => state);
  router.current = id;
  router.params = params;
  mount(screens[id], { target, props: { router } });
  flushSync();
  return { target, router };
}

function button(root: ParentNode, text: string): HTMLButtonElement {
  const b = [...root.querySelectorAll('button')].find((x) => x.textContent?.includes(text));
  if (!b) throw new Error(`釦が無い: ${text}`);
  return b;
}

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

const base = (fixtureOf('list_grants') as Record<string, unknown>[])[0]!;
const doc = (id: string, code: string) => ({
  ...base,
  id,
  kind: 'grant',
  counterparty: { handle: 'chie', notice_code: code },
  term: { start: '2026-01-01', end: '2026-12-31' },
});

describe('grants_screens', () => {
  it('G-18：確認済みの相手には作って送り、そうでなければ先に場所を選んで作る', async () => {
    const peer = { id: 'p1', name: 'chie', state: 'confirmed', notice_code: 'NRSD-A', root_cert: '' };
    let calls = record({
      list_grants: () => [],
      peers: () => [peer],
      renewals_due: () => [doc('g1', 'NRSD-A')],
      renew_grant: () => doc('g2', 'NRSD-A'),
      send_document: () => ({}),
    });
    let { target } = mountScreen('G18');
    await tick();
    flushSync();
    button(target, '更新する').click();
    await tick();
    expect(calls.find((c) => c.cmd === 'renew_grant')?.args).toMatchObject({ id: 'g1', outDir: null });
    expect(calls.some((c) => c.cmd === 'send_document')).toBe(true);
    document.body.innerHTML = '';
    calls = record({
      list_grants: () => [],
      peers: () => [],
      renewals_due: () => [doc('g1', 'NRSD-B')],
      pick_folder: () => '/dir',
      renew_grant: () => doc('g2', 'NRSD-B'),
    });
    ({ target } = mountScreen('G18'));
    await tick();
    flushSync();
    button(target, '更新する').click();
    await tick();
    expect(calls.find((c) => c.cmd === 'renew_grant')?.args).toMatchObject({ id: 'g1', outDir: '/dir' });
    expect(calls.some((c) => c.cmd === 'send_document')).toBe(false);
  });

  it('G-18：書類の取り込みは .nrsdgrant で絞る', async () => {
    const calls = record({
      list_grants: () => [],
      peers: () => [],
      renewals_due: () => [],
      pick_files: () => [],
    });
    const { target } = mountScreen('G18');
    await tick();
    flushSync();
    button(target, '取り込む').click();
    await tick();
    expect(calls.find((c) => c.cmd === 'pick_files')?.args).toEqual({ filter: ['nrsdgrant'] });
  });
});

describe('errata_flow', () => {
  it('G-12：出力の場所が無い時だけ既定の場所から選び、選んだ場所でもう一度作る', async () => {
    const detail = fixtureOf('work_detail') as { data: { id: { display: string } } };
    const id = detail.data.id.display;
    let n = 0;
    const calls = record({
      work_detail: () => detail,
      corrections_pending: () => [
        { work_id: id, file: 'texts/common.ja.md', since: 1, fixed: 2, reason: '訂正' },
      ],
      errata: () =>
        n++ === 0
          ? { files: [], untraceable: false, name: '', needs_dest: true, default_dest: '/old' }
          : {
              files: ['00_RIGHTS_JP.txt'],
              untraceable: false,
              name: '00_RIGHTS_ERRATA_2.txt',
              needs_dest: false,
              default_dest: null,
            },
      pick_folder_from: () => '/picked',
    });
    const { target } = mountScreen('G12', { work: id });
    await tick();
    flushSync();
    // 「影響する N 件の訂正版を作る」（まとめて作る。決め136）も「訂正版」を含むので、この作品のボタンを文言の全体で選ぶ
    button(target, '訂正版の同封文書を作る').click();
    await tick();
    const errata = calls.filter((c) => c.cmd === 'errata').map((c) => c.args);
    expect(errata).toEqual([
      { id, dest: null },
      { id, dest: '/picked' },
    ]);
    expect(calls.find((c) => c.cmd === 'pick_folder_from')?.args).toEqual({ start: '/old' });
  });
});

describe('long_jobs', () => {
  it('G-14：登録の間は段と取り消しの釦を出し、CAS-007 は取り消しの知らせ', async () => {
    let release: (v: unknown) => void = () => {};
    const calls = record({
      register_case: () =>
        new Promise((_, reject) => {
          release = () => reject(new AppError('CAS-007'));
        }),
      cancel_register: () => null,
    });
    const { target } = mountScreen('G14');
    await tick();
    flushSync();
    const url = target.querySelector<HTMLInputElement>('#url')!;
    url.value = 'https://x.com/a/status/1';
    url.dispatchEvent(new Event('input', { bubbles: true }));
    flushSync();
    // ページの記録の確かめの窓は済んだ物として飛ばす（G-14 の register）
    sessionStorage.setItem('capture_confirmed', '1');
    button(target, '登録する').click();
    await tick();
    flushSync();
    store.receive({ kind: 'progress', op: 'register', done: 1, total: 5, eta_secs: null } as never);
    flushSync();
    expect(target.textContent).toContain('2/5');
    button(target, '登録を取り消す').click();
    await tick();
    expect(calls.some((c) => c.cmd === 'cancel_register')).toBe(true);
    release(null);
    await tick();
    flushSync();
    expect(target.textContent).toContain('登録を取り消しました');
    expect(target.querySelector('[data-testid="error-view"]')).toBeNull();
  });

  it('G-09：自動配置の間だけ取り消しの釦を出す', async () => {
    const calls = record({ cancel_auto_place: () => null });
    const session = (fixtureOf('create_session') as { id: string }).id;
    const { target } = mountScreen('G09', { session });
    await tick();
    flushSync();
    expect(
      [...target.querySelectorAll('button')].some((b) => b.textContent?.includes('自動の配置を取り消す')),
    ).toBe(false);
    store.busy = 'autoplace';
    flushSync();
    button(target, '自動の配置を取り消す').click();
    await tick();
    expect(calls.some((c) => c.cmd === 'cancel_auto_place')).toBe(true);
  });
});
