// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 仮想化の一覧（第10章 3.4）の行の間隔は、描いた行の高さに従う（字の倍率・字間・訳の長さで rowHeight を越える時。
// 第10章 2.5 の最大 2.0倍。ui の段1設計 決め198。e2e の T-L4-11 で G-12 の行の中身が 72 を越えて 110 だった）。
import { createRawSnippet, flushSync, mount, tick, unmount } from 'svelte';
import { afterEach, describe, expect, it } from 'vitest';
import VirtualList from '../src/components/VirtualList.svelte';

const original = globalThis.ResizeObserver;
afterEach(() => {
  globalThis.ResizeObserver = original;
  document.body.innerHTML = '';
});

describe('VirtualList row spacing (決め198)', () => {
  it('描いた行の高さが rowHeight を越えると、行の位置とスペーサーの高さはその高さで並ぶ', async () => {
    const callbacks: ResizeObserverCallback[] = [];
    globalThis.ResizeObserver = class {
      constructor(cb: ResizeObserverCallback) {
        callbacks.push(cb);
      }
      observe() {}
      unobserve() {}
      disconnect() {}
    } as unknown as typeof ResizeObserver;
    const target = document.createElement('div');
    document.body.append(target);
    const row = createRawSnippet((item: () => string) => ({ render: () => `<span>${item()}</span>` }));
    const items = Array.from({ length: 10 }, (_, i) => `item ${i}`);
    const app = mount(VirtualList<string>, { target, props: { items, rowHeight: 50, height: 400, row } });
    flushSync();
    await tick();
    const spacer = target.querySelector<HTMLElement>('.spacer')!;
    for (const el of Array.from(spacer.children) as HTMLElement[])
      Object.defineProperty(el, 'offsetHeight', { configurable: true, value: 80 });
    for (const cb of callbacks) cb([], {} as ResizeObserver);
    flushSync();
    await tick();
    const rows = Array.from(spacer.children) as HTMLElement[];
    expect(rows[1]!.style.top).toBe('80px');
    expect(spacer.style.height).toBe('800px');
    unmount(app);
  });
});

describe('VirtualList columns from the box width (決め208)', () => {
  // 最小の窓（1024×700）で G-09 の格子が箱の中で横に動いた（e2e の T-L4-12：箱の中 177 に 360）。列の数は箱の幅と
  // 1列の最小の幅から決め、最大は columns
  it('箱の幅に入るだけの列で並べ、行の数もそれに合わせる', async () => {
    const callbacks: ResizeObserverCallback[] = [];
    globalThis.ResizeObserver = class {
      constructor(cb: ResizeObserverCallback) {
        callbacks.push(cb);
      }
      observe() {}
      unobserve() {}
      disconnect() {}
    } as unknown as typeof ResizeObserver;
    const target = document.createElement('div');
    document.body.append(target);
    const row = createRawSnippet((item: () => string) => ({ render: () => `<span>${item()}</span>` }));
    const items = Array.from({ length: 12 }, (_, i) => `photo ${i}`);
    const app = mount(VirtualList<string>, {
      target,
      props: { items, rowHeight: 150, height: 560, columns: 4, minColumnWidth: 112, row },
    });
    flushSync();
    await tick();
    const viewport = target.querySelector<HTMLElement>('.viewport')!;
    const spacer = target.querySelector<HTMLElement>('.spacer')!;
    for (const [width, cols] of [
      [177, 1],
      [433, 3],
      [1000, 4],
    ] as const) {
      Object.defineProperty(viewport, 'clientWidth', { configurable: true, value: width });
      for (const cb of callbacks) cb([], {} as ResizeObserver);
      flushSync();
      await tick();
      const first = spacer.children[0] as HTMLElement;
      expect(first.querySelectorAll('[role="listitem"]').length).toBe(cols);
      expect(spacer.style.height).toBe(`${Math.ceil(12 / cols) * 150}px`);
    }
    unmount(app);
  });
});
