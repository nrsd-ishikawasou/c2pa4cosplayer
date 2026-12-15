// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

/** 静けさの長さと上限（ms）。`browser.execute(settlePage, QUIET_MS, CAP_MS)` で渡す（wdio の型は引数を明示して決まる）。 */
export const QUIET_MS = 200;
export const CAP_MS = 2000;

/**
 * 頁の中で動く待ち（`browser.execute` に字で送るので、外の名に触れない。wdio を取り込まないので vitest でも試せる）。
 * DOM の変化（文書の全部の子・属性・字）が `quietMs` 続けて無くなるまで待ち、その後に2コマ待つ。変化が止まらなければ
 * `capMs` で打ち切る。静けさで解けたら真、上限なら偽。後から届く中身（縮小の画像・要手直しの理由）や、行の高さの知らせ
 * （ResizeObserver）が届く前の形を、測りが拾わないため（ui の段1設計 決め213）。
 */
export function settlePage(quietMs = 200, capMs = 2000): Promise<boolean> {
  return new Promise((resolve) => {
    let ended = false;
    const raf =
      typeof requestAnimationFrame === 'function'
        ? (f: () => void) => requestAnimationFrame(() => f())
        : (f: () => void) => setTimeout(f, 16);
    const finish = (settled: boolean) => {
      if (ended) return;
      ended = true;
      mo.disconnect();
      clearTimeout(quiet);
      clearTimeout(cap);
      raf(() => raf(() => resolve(settled)));
    };
    const mo = new MutationObserver(() => {
      clearTimeout(quiet);
      quiet = setTimeout(() => finish(true), quietMs);
    });
    mo.observe(document.documentElement, {
      subtree: true,
      childList: true,
      attributes: true,
      characterData: true,
    });
    let quiet = setTimeout(() => finish(true), quietMs);
    const cap = setTimeout(() => finish(false), capMs);
  });
}
