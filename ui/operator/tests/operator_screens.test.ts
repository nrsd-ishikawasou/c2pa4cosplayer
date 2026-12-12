// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 運営者ツールの画面の振る舞い（app-operator の段2設計 2026-12-10 の項8・11）：命令を正しい引数で呼ぶ、PIN・合言葉の欄を送る前に
// 空にする、結果（違いと予算の警告）と失敗の番号を示す。
import { mount, flushSync } from 'svelte';
import { afterEach, describe, expect, it } from 'vitest';
import App from '../src/App.svelte';
import { setInvoke } from '../src/lib/runtime';

type Call = { cmd: string; args?: Record<string, unknown> };
type Answer = (args?: Record<string, unknown>) => unknown;

const tick = () => new Promise((r) => setTimeout(r, 30));

afterEach(() => {
  document.body.innerHTML = '';
});

function record(answers: Record<string, Answer>): Call[] {
  const calls: Call[] = [];
  setInvoke(async (cmd, args) => {
    calls.push({ cmd, args });
    const f = answers[cmd];
    if (!f) return null as never;
    return (await f(args)) as never;
  });
  return calls;
}

function mountApp(initial: 'm01' | 'm02' | 'settings'): HTMLElement {
  const target = document.createElement('main');
  document.body.append(target);
  mount(App, { target, props: { initial } });
  flushSync();
  return target;
}

function byId<E extends HTMLElement>(root: ParentNode, id: string): E {
  const el = root.querySelector<E>(`[data-testid="${id}"]`);
  if (!el) throw new Error(`無い: ${id}`);
  return el;
}

function type(el: HTMLInputElement, v: string): void {
  el.value = v;
  el.dispatchEvent(new Event('input', { bubbles: true }));
  flushSync();
}

function change(el: HTMLInputElement, v: string): void {
  el.value = v;
  el.dispatchEvent(new Event('change', { bubbles: true }));
  flushSync();
}

describe('M-01 参照情報', () => {
  it('Markdown の原稿の前書きを項目の欄で直すと、edit_front を並びのとおりに呼んでから本文を書く（app-operator の決め28）', async () => {
    const calls = record({
      source_files: () => [{ path: 'texts/common.ja.md', kind: 'markdown' }],
      read_text: () => ({
        front: '---\nversion: 1\nreviewed_by:\n---\n',
        body: '本文\n',
        fields: [
          ['version', '1'],
          ['reviewed_by', ''],
        ],
      }),
      edit_front: () => null,
      edit_text: () => null,
    });
    const root = mountApp('m01');
    await tick();
    flushSync();
    byId<HTMLButtonElement>(root, 'op-file').click();
    await tick();
    flushSync();
    type(byId<HTMLInputElement>(root, 'op-front-version'), '2');
    type(byId<HTMLInputElement>(root, 'op-front-new-key'), 'summary');
    byId<HTMLButtonElement>(root, 'op-front-add').click();
    flushSync();
    type(byId<HTMLInputElement>(root, 'op-front-summary'), '変更の要旨');
    byId<HTMLButtonElement>(root, 'op-save-text').click();
    await tick();
    flushSync();
    expect(calls.find((c) => c.cmd === 'edit_front')?.args).toEqual({
      path: 'texts/common.ja.md',
      fields: [
        ['version', '2'],
        ['reviewed_by', ''],
        ['summary', '変更の要旨'],
      ],
    });
    const at = (cmd: string) => calls.findIndex((c) => c.cmd === cmd);
    expect(at('edit_front')).toBeLessThan(at('edit_text'));
  });

  it('表の欄を直すと、行の id・欄・言語で edit_table を呼ぶ', async () => {
    const calls = record({
      source_files: () => [
        { path: 'platforms.yaml', kind: 'table' },
        { path: 'texts/common.ja.md', kind: 'markdown' },
      ],
      read_table: () => ({
        value: { rows: [{ id: 'x', profile_limit: 160, name: { ja: 'X', zh: 'X', en: 'X' } }] },
      }),
    });
    const root = mountApp('m01');
    await tick();
    flushSync();
    byId<HTMLButtonElement>(root, 'op-file').click();
    await tick();
    flushSync();
    expect(calls.find((c) => c.cmd === 'read_table')?.args).toEqual({ path: 'platforms.yaml' });
    change(byId<HTMLInputElement>(root, 'op-cell-x-profile_limit'), '200');
    await tick();
    change(byId<HTMLInputElement>(root, 'op-cell-x-name-zh'), '甲');
    await tick();
    const edits = calls.filter((c) => c.cmd === 'edit_table').map((c) => c.args);
    expect(edits).toEqual([
      { path: 'platforms.yaml', row: 'x', field: 'profile_limit', lang: null, value: '200' },
      { path: 'platforms.yaml', row: 'x', field: 'name', lang: 'zh', value: '甲' },
    ]);
  });

  it('包みの作成は PIN の欄を空にしてから呼び、前の版との違いと予算の警告を示す', async () => {
    const calls = record({
      source_files: () => [],
      build: () => ({
        version: 3,
        previous: 2,
        added: ['a.json'],
        removed: [],
        changed: ['b.json'],
        warnings: [{ path: 'platforms.json', used: 900, budget: 1000 }],
      }),
    });
    const root = mountApp('m01');
    await tick();
    const secret = byId<HTMLInputElement>(root, 'op-secret');
    type(secret, '1234');
    byId<HTMLButtonElement>(root, 'op-build').click();
    flushSync();
    expect(secret.value).toBe('');
    await tick();
    flushSync();
    expect(calls.find((c) => c.cmd === 'build')?.args).toEqual({
      secret: '1234',
      softKey: null,
      issuedAt: null,
    });
    expect(byId(root, 'op-built').textContent).toContain('3');
    expect(byId(root, 'op-built').textContent).toContain('b.json');
    expect(byId(root, 'op-budget').textContent).toContain('platforms.json');
  });

  it('失敗は番号と文で示す', async () => {
    record({
      source_files: () => [],
      build: () => Promise.reject({ number: 'UPD-006', args: [] }),
    });
    const root = mountApp('m01');
    await tick();
    byId<HTMLButtonElement>(root, 'op-build').click();
    await tick();
    flushSync();
    const f = byId(root, 'failure').textContent ?? '';
    expect(f).toContain('UPD-006');
    expect(f).toContain('合言葉');
  });
});

describe('M-02 リリースの電子署名', () => {
  it('更新の電子署名と USB の操作を正しい引数で呼び、合言葉の欄を空にする', async () => {
    const calls = record({
      sign_update: () => 'sig',
      usb_export: () => '/usb/manifest-sha256.txt',
      usb_verify: () => ['release/a.AppImage'],
      usb_clear: () => null,
    });
    const root = mountApp('m02');
    const pw = byId<HTMLInputElement>(root, 'op-password');
    type(pw, 'pw');
    type(byId<HTMLInputElement>(root, 'op-artifact'), '/d/a.AppImage');
    type(byId<HTMLInputElement>(root, 'op-version'), '2026.12.1');
    byId<HTMLButtonElement>(root, 'op-sign-update').click();
    flushSync();
    expect(pw.value).toBe('');
    await tick();
    expect(calls.find((c) => c.cmd === 'sign_update')?.args).toEqual({
      password: 'pw',
      artifact: '/d/a.AppImage',
      version: '2026.12.1',
    });
    type(byId<HTMLInputElement>(root, 'op-usb-src'), '/out');
    type(byId<HTMLInputElement>(root, 'op-usb-dest'), '/usb');
    byId<HTMLButtonElement>(root, 'op-usb-export').click();
    await tick();
    flushSync();
    byId<HTMLButtonElement>(root, 'op-usb-verify').click();
    await tick();
    flushSync();
    expect(byId(root, 'op-result').textContent).toContain('release/a.AppImage');
    byId<HTMLButtonElement>(root, 'op-usb-clear').click();
    await tick();
    expect(calls.filter((c) => c.cmd.startsWith('usb_')).map((c) => [c.cmd, c.args])).toEqual([
      ['usb_export', { src: '/out', dest: '/usb' }],
      ['usb_verify', { dir: '/usb' }],
      ['usb_clear', { dir: '/usb' }],
    ]);
  });
});

describe('設定', () => {
  it('保存は直した設定で set_config を呼ぶ', async () => {
    const calls = record({
      get_config: () => ({
        clone: '/a',
        token: 'primary',
        token_serial: [null, null],
        update_key: null,
        offline_key: null,
        online_key: null,
      }),
    });
    const root = mountApp('settings');
    await tick();
    flushSync();
    type(byId<HTMLInputElement>(root, 'op-clone'), '/b');
    byId<HTMLButtonElement>(root, 'op-save-config').click();
    await tick();
    const c = calls.find((x) => x.cmd === 'set_config')?.args?.config as Record<string, unknown>;
    expect(c.clone).toBe('/b');
    expect(c.token).toBe('primary');
  });

  it('鍵のファイルは置き換えの指定を確かめの窓の後に渡し、合言葉の欄を空にする', async () => {
    const calls = record({ get_config: () => null, keygen: () => 'untrusted comment: pub' });
    (globalThis as unknown as { confirm: () => boolean }).confirm = () => true;
    const root = mountApp('settings');
    await tick();
    type(byId<HTMLInputElement>(root, 'op-key-out'), '/k/update.key');
    const pw = byId<HTMLInputElement>(root, 'op-key-password');
    type(pw, 'secret');
    const force = byId<HTMLInputElement>(root, 'op-force');
    force.checked = true;
    force.dispatchEvent(new Event('change', { bubbles: true }));
    flushSync();
    byId<HTMLButtonElement>(root, 'op-keygen').click();
    flushSync();
    expect(pw.value).toBe('');
    await tick();
    flushSync();
    expect(calls.find((c) => c.cmd === 'keygen')?.args).toEqual({
      out: '/k/update.key',
      password: 'secret',
      comment: 'nrsd key',
      force: true,
    });
    expect(byId(root, 'op-public-key').textContent).toContain('pub');
  });
});
