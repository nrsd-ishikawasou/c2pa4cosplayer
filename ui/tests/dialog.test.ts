// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 確かめの窓（第10章 2.6 の部品の一覧、3.6）は焦点を窓の外へ出さない（WCAG 2.4.3・2.4.11、WAI-ARIA APG のモーダルの窓。
// ui の段1設計 決め192）。窓の中の字を押すと焦点は body へ移り、窓の要素の keydown だけでは、その後の Tab・Esc を受けない。
import { flushSync, mount, tick, unmount } from 'svelte';
import { afterEach, describe, expect, it } from 'vitest';
import ConfirmDialog from '../src/components/ConfirmDialog.svelte';
import { trapFocus } from '../src/lib/a11y';

afterEach(() => {
  document.body.innerHTML = '';
});

// WebKitGTK 2.52.6 の Shift＋Tab は key が Unidentified、code が Tab で届く（実の鍵盤と同じ X の鍵の事件で確かめた。決め192 の DF8）
describe('trapFocus sees the Shift+Tab of WebKitGTK', () => {
  it('先頭で Shift＋Tab（key Unidentified・code Tab）を受けると末尾へ回る', () => {
    const root = document.createElement('div');
    root.innerHTML = '<button id="a">a</button><button id="b">b</button>';
    document.body.append(root);
    const a = root.querySelector<HTMLButtonElement>('#a')!;
    const b = root.querySelector<HTMLButtonElement>('#b')!;
    a.focus();
    const e = new KeyboardEvent('keydown', {
      key: 'Unidentified',
      code: 'Tab',
      shiftKey: true,
      bubbles: true,
      cancelable: true,
    });
    trapFocus(root, e);
    expect(document.activeElement).toBe(b);
    expect(e.defaultPrevented).toBe(true);
  });
});

describe('stacking order of open dialogs (決め196)', () => {
  it('後から開いた窓の幕は、DOM の前に書かれていても先の窓の幕より上（z-index が大きい）', async () => {
    // G-16 の並び：報告書の欄の窓（後から開く）が DOM の先、取り下げの窓（先に開く）が後
    const first = document.createElement('div');
    const second = document.createElement('div');
    document.body.append(first, second);
    const props = (name: string, open: boolean) => ({
      open,
      title: name,
      body: name,
      actions: [{ value: 'export', label: 'Export' }],
      cancelLabel: 'Cancel',
      onchoose: () => undefined,
    });
    const withdraw = mount(ConfirmDialog, { target: second, props: props('withdraw', true) });
    flushSync();
    await tick();
    const fields = mount(ConfirmDialog, { target: first, props: props('fields', true) });
    flushSync();
    await tick();
    // jsdom は部品の CSS を当てないので、幕に直に置く z-index を読む（置いていなければ 0）
    const z = (host: HTMLElement) => Number(host.querySelector<HTMLElement>('.backdrop')!.style.zIndex || 0);
    expect(z(first)).toBeGreaterThan(z(second));
    unmount(fields);
    unmount(withdraw);
  });
});

describe('names of open dialogs (決め197)', () => {
  it('2つの窓が開いていても、名と説明はそれぞれ自分の題と本文を指す', async () => {
    const hosts = [document.createElement('div'), document.createElement('div')];
    document.body.append(...hosts);
    const apps = hosts.map((target, i) =>
      mount(ConfirmDialog, {
        target,
        props: {
          open: true,
          title: `T${i}`,
          body: `B${i}`,
          actions: [{ value: 'ok', label: 'OK' }],
          cancelLabel: 'Cancel',
          onchoose: () => undefined,
        },
      }),
    );
    flushSync();
    await tick();
    for (const host of hosts) {
      const dlg = host.querySelector<HTMLElement>('[role="dialog"]')!;
      for (const attr of ['aria-labelledby', 'aria-describedby']) {
        const ref = document.getElementById(dlg.getAttribute(attr) ?? '');
        expect(ref && dlg.contains(ref), `${attr} of ${dlg.textContent}`).toBe(true);
      }
    }
    for (const a of apps) unmount(a);
  });
});

describe('two open dialogs (決め192 の DF9)', () => {
  it('2つが開いている時は後から開いた窓だけが焦点と Esc を受ける（戻し合いで止まらない）', async () => {
    const chosen: string[] = [];
    const open = (name: string) => {
      const target = document.createElement('div');
      document.body.append(target);
      return mount(ConfirmDialog, {
        target,
        props: {
          open: true,
          title: name,
          body: name,
          actions: [{ value: 'ok', label: 'OK' }],
          cancelLabel: `${name}-cancel`,
          onchoose: () => chosen.push(name),
        },
      });
    };
    const a = open('A');
    flushSync();
    await tick();
    await Promise.resolve();
    const b = open('B');
    flushSync();
    await tick();
    await Promise.resolve();
    const [cancelA, cancelB] = [
      ...document.querySelectorAll<HTMLButtonElement>('[data-testid="dialog-cancel"]'),
    ];
    expect(document.activeElement).toBe(cancelB);
    cancelA!.focus();
    expect(document.activeElement).toBe(cancelB);
    document.body.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }),
    );
    expect(chosen).toEqual(['B']);
    unmount(b);
    unmount(a);
  });
});

describe('confirm dialog keeps the focus inside (決め192)', () => {
  it('戻す・Shift＋Tab・Esc は焦点が窓の外にあっても窓に効く', async () => {
    const outside = document.createElement('button');
    outside.textContent = 'outside';
    document.body.append(outside);
    const target = document.createElement('div');
    document.body.append(target);
    const chosen: (string | null)[] = [];
    const app = mount(ConfirmDialog, {
      target,
      props: {
        open: true,
        title: 'T',
        body: 'B',
        actions: [{ value: 'ok', label: 'OK' }],
        cancelLabel: 'やめる',
        onchoose: (v: string | null) => chosen.push(v),
      },
    });
    flushSync();
    await tick();
    await Promise.resolve();
    const cancel = target.querySelector<HTMLButtonElement>('[data-testid="dialog-cancel"]')!;
    const ok = target.querySelector<HTMLButtonElement>('[data-testid="dialog-ok"]')!;
    expect(document.activeElement).toBe(cancel);
    // 外へ移った焦点は「やめる」へ戻る
    outside.focus();
    expect(document.activeElement).toBe(cancel);
    // 窓の中の字を押した後（焦点は body）の Shift＋Tab は窓の末尾へ
    cancel.blur();
    expect(document.activeElement).toBe(document.body);
    // WebKitGTK の Shift＋Tab の形（key は Unidentified、code は Tab。決め192 の DF8）
    const tab = new KeyboardEvent('keydown', {
      key: 'Unidentified',
      code: 'Tab',
      shiftKey: true,
      bubbles: true,
      cancelable: true,
    });
    document.body.dispatchEvent(tab);
    expect(document.activeElement).toBe(ok);
    expect(tab.defaultPrevented).toBe(true);
    // body での Esc は「やめる」と同じ（1度だけ選ぶ）
    ok.blur();
    document.body.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }),
    );
    expect(chosen).toEqual([null]);
    // 窓の中の Esc も1度だけ
    cancel.focus();
    cancel.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
    expect(chosen).toEqual([null, null]);
    unmount(app);
  });
});

// WebKit は押した要素から祖先へ歩き、tabindex を持つ最初の要素に焦点を移す（EventHandler.cpp）。画面を包む
// <main tabindex="-1"> の中の窓で、焦点を受けない字を押すと main（窓の外）に移っていた。窓の箱で止める（決め251）
describe('clicking text in the dialog keeps the focus on the dialog box (決め251)', () => {
  it('窓の箱は tabindex -1 を持ち、窓の箱からの Shift＋Tab は最後、Tab は最初へ回る', async () => {
    const main = document.createElement('main');
    main.tabIndex = -1;
    document.body.append(main);
    const app = mount(ConfirmDialog, {
      target: main,
      props: {
        open: true,
        title: 'T',
        body: 'B',
        actions: [{ value: 'ok', label: 'OK' }],
        cancelLabel: 'やめる',
        onchoose: () => {},
      },
    });
    flushSync();
    await tick();
    await Promise.resolve();
    const box = main.querySelector<HTMLElement>('[role="dialog"]')!;
    const cancel = main.querySelector<HTMLButtonElement>('[data-testid="dialog-cancel"]')!;
    const ok = main.querySelector<HTMLButtonElement>('[data-testid="dialog-ok"]')!;
    expect(box.getAttribute('tabindex')).toBe('-1');
    // 字を押した時と同じく、焦点は窓の箱（祖先の main より近い）
    box.focus();
    expect(document.activeElement).toBe(box);
    // 窓の箱からの Shift＋Tab（WebKitGTK の形）は窓の最後の押せる物へ、既定（窓の箱の前＝窓の外へ移る）を止める
    const back = new KeyboardEvent('keydown', {
      key: 'Unidentified',
      code: 'Tab',
      shiftKey: true,
      bubbles: true,
      cancelable: true,
    });
    box.dispatchEvent(back);
    expect(document.activeElement).toBe(ok);
    expect(back.defaultPrevented).toBe(true);
    // 窓の箱からの Tab は窓の最初の押せる物へ
    box.focus();
    const fwd = new KeyboardEvent('keydown', { key: 'Tab', bubbles: true, cancelable: true });
    box.dispatchEvent(fwd);
    expect(document.activeElement).toBe(cancel);
    expect(fwd.defaultPrevented).toBe(true);
    unmount(app);
  });
});
