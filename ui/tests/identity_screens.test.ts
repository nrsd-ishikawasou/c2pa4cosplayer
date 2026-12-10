// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 身元と端末の画面の振る舞い（段1設計 決め26〜30、段2設計 2026-12-10 の 1〜9）。
// 命令の包み：AUT-016 は OS のパスワードの窓を経てやり直す。G-01：別の端末とつなぐ道。G-20：この端末の QR の釦は無い。
// G-13：署名者が自分の時の示し方。G-19：変更の履歴の欄の名と作り直しの行。帯：差し込みは名で受ける。
import { mount, unmount, flushSync } from 'svelte';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { Router } from '../src/lib/router.svelte';
import { store } from '../src/lib/store.svelte';
import { screens } from '../src/screens';
import OsPasswordDialog from '../src/components/OsPasswordDialog.svelte';
import { commands } from '../src/lib/bindings';
import { AppError, setInvoke, setPasswordPrompt } from '../src/lib/runtime';
import type { T } from '../src/lib/bindings';

type AppState = T.app_client.AppState;
import { fixtureOf, useFixtures } from './fixtures';

const STARTUP = fixtureOf('get_startup_state') as T.app_client.commands.startup.StartupState;
const tick = () => new Promise((r) => setTimeout(r, 30));

beforeEach(() => {
  store.startup = { ...STARTUP, successor_instance: false };
  store.lang = 'ja';
  store.peerEvents = [];
  store.banners = [];
});

afterEach(() => {
  setPasswordPrompt(null);
  document.body.innerHTML = '';
});

function mountScreen(id: keyof typeof screens, state: AppState = 'normal') {
  const target = document.createElement('main');
  document.body.append(target);
  const router = new Router(() => state);
  router.current = id;
  const app = mount(screens[id], { target, props: { router } });
  flushSync();
  return { target, app, router };
}

function type(input: HTMLInputElement, value: string) {
  input.value = value;
  input.dispatchEvent(new Event('input', { bubbles: true }));
  flushSync();
}

function button(root: ParentNode, text: string): HTMLButtonElement {
  const b = [...root.querySelectorAll('button')].find((x) => x.textContent?.includes(text));
  if (!b) throw new Error(`釦が無い: ${text}`);
  return b;
}

describe('runtime：AUT-016 のやり直し', () => {
  function failOnce(calls: string[]) {
    setInvoke(async (cmd) => {
      calls.push(cmd);
      if (cmd === 'notices' && calls.filter((c) => c === 'notices').length === 1)
        throw new AppError('AUT-016');
      return [] as never;
    });
  }
  it('口が真ならやり直し、偽なら AUT-016 を投げる', async () => {
    const calls: string[] = [];
    failOnce(calls);
    setPasswordPrompt(async () => true);
    await expect(commands.notices()).resolves.toEqual([]);
    expect(calls).toEqual(['notices', 'notices']);
    const calls2: string[] = [];
    failOnce(calls2);
    setPasswordPrompt(async () => false);
    await expect(commands.notices()).rejects.toMatchObject({ number: 'AUT-016' });
    expect(calls2).toEqual(['notices']);
  });
  it('口が無い時と verify_os_password はやり直さない', async () => {
    const calls: string[] = [];
    failOnce(calls);
    await expect(commands.notices()).rejects.toMatchObject({ number: 'AUT-016' });
    let asked = 0;
    setPasswordPrompt(async () => {
      asked += 1;
      return true;
    });
    setInvoke(async () => {
      throw new AppError('AUT-016');
    });
    await expect(commands.verify_os_password('x')).rejects.toMatchObject({ number: 'AUT-016' });
    expect(asked).toBe(0);
  });
});

describe('OS のパスワードの窓', () => {
  it('誤りは窓の中に示し、通れば閉じて欄を空にする', async () => {
    let attempt = 0;
    useFixtures({
      notices: () => {
        attempt += 1;
        if (attempt === 1) throw new AppError('AUT-016');
        return [];
      },
      verify_os_password: (a) => {
        if (a?.password !== 'correct') throw new AppError('AUT-003');
        return null;
      },
    });
    const target = document.createElement('div');
    document.body.append(target);
    mount(OsPasswordDialog, { target });
    flushSync();
    const pending = commands.notices();
    await tick();
    flushSync();
    const field = target.querySelector<HTMLInputElement>('#os-password')!;
    expect(field).not.toBeNull();
    type(field, 'wrong');
    target.querySelector<HTMLButtonElement>('[data-testid="dialog-verify"]')!.click();
    await tick();
    flushSync();
    expect(target.textContent).toContain('通らなかった');
    expect(target.querySelector<HTMLInputElement>('#os-password')!.value).toBe('');
    type(target.querySelector<HTMLInputElement>('#os-password')!, 'correct');
    target.querySelector<HTMLButtonElement>('[data-testid="dialog-verify"]')!.click();
    await expect(pending).resolves.toEqual([]);
    await tick();
    flushSync();
    expect(target.querySelector('#os-password')).toBeNull();
  });
});

describe('G-01 別の端末とつなぐ', () => {
  it('合言葉のファイルが無い時は合言葉が先、QR の後に linked で G-02 へ', async () => {
    const calls: string[] = [];
    useFixtures({
      keystore_status: () => 'file_unset',
      set_keystore_passphrase: (a) => {
        calls.push(`set:${String(a?.passphrase)}`);
        return { accepted: true, crack_time_secs: 1e12, warnings: [] };
      },
      get_startup_state: () => ({ ...STARTUP, has_identity: true, state: 'before_first_run' }),
    });
    const { target, router } = mountScreen('G01', 'before_first_run');
    button(target, '別の端末とつなぐ').click();
    await tick();
    flushSync();
    expect(target.querySelector('[data-testid="g01-link-qr"]')).toBeNull();
    type(target.querySelector<HTMLInputElement>('#g01-pp1')!, 'violet tractor sings at midnight 47');
    type(target.querySelector<HTMLInputElement>('#g01-pp2')!, 'violet tractor sings at midnight 47');
    button(target, '次へ').click();
    await tick();
    flushSync();
    expect(calls).toEqual(['set:violet tractor sings at midnight 47']);
    expect(target.querySelector('[data-testid="g01-link-qr"]')).not.toBeNull();
    expect(target.textContent).toContain('つながるのを待っています');
    store.receive({ kind: 'peer_event', peer: 'linked', detail: {} });
    flushSync();
    await tick();
    expect(router.current).toBe('G02');
    expect(store.startup?.has_identity).toBe(true);
  });
  it('身元のある端末の誤り（SYN-008）を示す', async () => {
    useFixtures({
      keystore_status: () => 'os',
      device_link_qr: () => {
        throw new AppError('SYN-008');
      },
    });
    const { target } = mountScreen('G01', 'before_first_run');
    button(target, '別の端末とつなぐ').click();
    await tick();
    flushSync();
    expect(target.querySelector('[data-testid="g01-link-qr"]')).toBeNull();
    expect(target.textContent).toContain('SYN-008');
  });
});

describe('G-20', () => {
  it('この端末の QR を見せる釦は無い（新しい端末の G-01 が出す）', async () => {
    useFixtures();
    const { target } = mountScreen('G20');
    await tick();
    flushSync();
    expect(target.textContent).not.toContain('この端末の QR を見せる');
    expect(target.textContent).toContain('相手の端末の QR の中身、または合い言葉');
  });
});

describe('G-13 署名者が自分の時', () => {
  const base = fixtureOf('inspect_image') as T.core_sign.inspector.Inspection;
  // 前の画面を外してから組む（残った画面が `store.dropped` を先に受けてしまう）
  let mounted: ReturnType<typeof mountScreen> | null = null;
  async function inspectWith(over: Partial<T.core_sign.inspector.Inspection>) {
    if (mounted) unmount(mounted.app);
    document.body.innerHTML = '';
    useFixtures({ inspect_image: () => ({ ...base, ...over }) });
    store.dropped = { screen: 'G13', paths: ['/home/u/Pictures/a.jpg'] };
    mounted = mountScreen('G13');
    await tick();
    flushSync();
    return mounted.target;
  }
  it('今のルート・以前のルート・以前の署名用の証明書', async () => {
    let t = await inspectWith({ own_root: ['', ''], own_cert: null });
    expect(t.querySelector('[data-testid="g13-own"]')!.textContent).toContain('今の告知コード');
    t = await inspectWith({
      own_root: ['2026-01-01T00:00:00Z', '2026-06-01T00:00:00Z'],
      own_cert: { from: '2026-01-01T00:00:00Z', to: '2026-03-01T00:00:00Z', current: false },
    });
    expect(t.querySelector('[data-testid="g13-own"]')!.textContent).toContain('以前の告知コード');
    expect(t.querySelector('[data-testid="g13-own"]')!.textContent).toContain('2026');
    const cert = t.querySelector('[data-testid="g13-own-cert"]')!.textContent!;
    expect(cert).toContain('以前の署名用の証明書');
    expect(cert).toContain(base.signer!.accounts[0]!);
    t = await inspectWith({ own_root: null, own_cert: null });
    expect(t.querySelector('[data-testid="g13-own"]')).toBeNull();
    unmount(mounted!.app);
    mounted = null;
  });
});

describe('G-19 変更の履歴', () => {
  it('欄の名は文言、作り直しの行は新しい告知コードと理由（証明書の中身を出さない）', async () => {
    useFixtures({
      identity_history: () => [
        {
          change: {
            at: '2026-01-01T00:00:00Z',
            field: 'root',
            before: 'MIIB'.repeat(40),
            after: { cert: 'MIIC'.repeat(40), reason: 'suspected_leak', at: '2026-01-01', transition: 't' },
            cert_serial: 'aa',
          },
          new_notice_code: 'NRSD-11111-22222-33333-44444',
        },
        {
          change: {
            at: '2026-01-02T00:00:00Z',
            field: 'epoch',
            before: '0123456789abcdef0123',
            after: 'fedcba9876543210fedc',
            cert_serial: 'bb',
          },
          new_notice_code: null,
        },
      ],
    });
    const { target } = mountScreen('G19');
    await tick();
    flushSync();
    const rows = [...target.querySelectorAll('[data-testid="g19-history-row"]')].map(
      (r) => r.textContent ?? '',
    );
    expect(rows[0]).toContain('鍵の作り直し');
    expect(rows[0]).toContain('NRSD-11111-22222-33333-44444');
    expect(rows[0]).toContain('漏れの疑い');
    expect(rows[0]).not.toContain('[object Object]');
    expect(rows[0]).not.toContain('MIIB');
    expect(rows[1]).toContain('証明書の期限の延長');
    expect(rows[1]).toContain('0123456789ab → fedcba987654');
  });
});

describe('帯の差し込み', () => {
  it('名 → 値の表をそのまま文言に渡す', () => {
    store.receive({
      kind: 'notice',
      key: 'notice.grant_renewals',
      number: null,
      args: { n: { Number: 2 } },
    } as never);
    expect(store.banners.at(-1)?.args).toEqual({ n: 2 });
  });
});
