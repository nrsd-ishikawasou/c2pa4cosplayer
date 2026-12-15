// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// e2e の測りは、落ち着いた画面を測る（ui の段1設計 決め213）。後から届く中身（縮小の画像・要手直しの理由）で配置が
// 動いている間の形を拾わないよう、DOM の変化が 200ms 止まるまで待つ（上限 2,000ms）。e2e の T-L4-11 で、行の高さの
// 知らせが届く前の G-09 の一覧を測った（Windows、中国語）。
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { settlePage } from '../e2e/helpers/settle';

beforeEach(() => vi.useFakeTimers());
afterEach(() => {
  vi.useRealTimers();
  document.body.innerHTML = '';
});

/** 解けたかと、解けた値。 */
function track(p: Promise<boolean>): { done: boolean; value: boolean | null } {
  const state = { done: false, value: null as boolean | null };
  void p.then((v) => {
    state.done = true;
    state.value = v;
  });
  return state;
}

/** ms ごとに DOM を変え、止める関数を返す。 */
function churn(ms: number): () => void {
  const el = document.createElement('div');
  document.body.append(el);
  let n = 0;
  const id = setInterval(() => {
    n += 1;
    el.textContent = String(n);
  }, ms);
  return () => clearInterval(id);
}

describe('settlePage (決め213)', () => {
  it('変化が無ければ静けさの 200ms の後に真で解ける', async () => {
    const s = track(settlePage());
    await vi.advanceTimersByTimeAsync(150);
    expect(s.done).toBe(false);
    await vi.advanceTimersByTimeAsync(100);
    expect(s).toEqual({ done: true, value: true });
  });

  it('変化が続く間は解けず、止まってから 200ms の後に解ける', async () => {
    const stop = churn(100);
    const s = track(settlePage());
    await vi.advanceTimersByTimeAsync(1000);
    expect(s.done).toBe(false);
    stop();
    await vi.advanceTimersByTimeAsync(300);
    expect(s).toEqual({ done: true, value: true });
  });

  it('変化が止まらなければ上限の 2,000ms で偽で解ける', async () => {
    const stop = churn(50);
    const s = track(settlePage());
    await vi.advanceTimersByTimeAsync(1900);
    expect(s.done).toBe(false);
    await vi.advanceTimersByTimeAsync(200);
    expect(s).toEqual({ done: true, value: false });
    stop();
  });
});
