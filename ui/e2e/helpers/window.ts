// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

/**
 * 窓の中の大きさを最小の窓にそろえる論理（T-L4-12。ui の段1設計 決め253）。wdio を取り込まないので vitest でも試せる
 * （settle.ts と同じ形）。WebKitWebDriver の窓の矩形を置く命令は、窓の大きさが変わり終わるのを待たずに答える（WebKit 2.52
 * の WebAutomationSession::setWindowFrameOfBrowsingContext）ので、置いた直後の頁の中の大きさは前の値であり得る。置いた後は
 * 中の大きさが落ち着くまで待ってから比べ、違えばその値から窓の枠の差を足して置き直す。
 */

export interface Size {
  w: number;
  h: number;
}
/** 窓を置く運び手（e2e は WebDriver の口を渡し、試験は偽を渡す）。 */
export interface WindowDriver {
  setOuter(w: number, h: number): Promise<void>;
  inner(): Promise<Size>;
  sleep(ms: number): Promise<void>;
  now(): number;
}
/** そろったか、最後に読んだ中の大きさ（`WxH`）、握った誤りの字。 */
export interface FitResult {
  ok: boolean;
  view: string;
  error?: string;
}

/** 読む間合い、変わらない時に待つ長さ、1回の待ちの上限、置き直しの回数（ms と回）。 */
export const POLL_MS = 50;
export const NO_CHANGE_MS = 1000;
export const WAIT_CAP_MS = 5000;
export const TRIES = 3;

const same = (a: Size, b: Size) => a.w === b.w && a.h === b.h;
const text = (s: Size) => `${s.w}x${s.h}`;

/**
 * 置いた後、中の大きさが落ち着くまで待つ：続けて2度同じに読め、かつ置く前（`before`）と違う（変わった）か、置いてから
 * `NO_CHANGE_MS` を過ぎた（変わらない）時に返す。前の値も続けて同じに読めるので、変わった事を条件に入れる。
 * `WAIT_CAP_MS` を過ぎたら最後の読みを返す。
 */
export async function settleInner(d: WindowDriver, before: Size): Promise<Size> {
  const start = d.now();
  let last = await d.inner();
  for (;;) {
    await d.sleep(POLL_MS);
    const now = await d.inner();
    const waited = d.now() - start;
    if (same(now, last) && (!same(now, before) || waited >= NO_CHANGE_MS)) return now;
    if (waited >= WAIT_CAP_MS) return now;
    last = now;
  }
}

/**
 * 窓の中を `want` にそろえる。外に `want` を置いて落ち着いた中と比べ、違えば「前に置いた外＋（want − 中）」を置き直す
 * （`TRIES` 回まで）。置いても中が置く前と同じなら、運び手が窓を変えないので置き直さずに止める。
 */
export async function fitInner(d: WindowDriver, want: Size): Promise<FitResult> {
  let view = '?';
  try {
    let before = await d.inner();
    view = text(before);
    let outer = { ...want };
    for (let i = 0; i < TRIES; i++) {
      await d.setOuter(outer.w, outer.h);
      const now = await settleInner(d, before);
      view = text(now);
      if (same(now, want)) return { ok: true, view };
      if (same(now, before)) return { ok: false, view };
      outer = { w: outer.w + want.w - now.w, h: outer.h + want.h - now.h };
      before = now;
    }
    return { ok: false, view };
  } catch (e) {
    return { ok: false, view, error: String(e) };
  }
}
