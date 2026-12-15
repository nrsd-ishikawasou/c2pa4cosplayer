// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 状態の知らせの告げ役（WCAG 2.2 の 4.1.3。ui の段1設計 決め199）。W3C の技法 ARIA22・ARIA19 は、知らせを入れる入れ物
// （role=status・role=alert）が知らせの前から在る事を求める。画面の知らせの要素は条件の塊の中で知らせと一緒に作られるので、
// App に常に在る2つの入れ物（App.svelte の告げ役）へ字を写す。画面の要素には役割を付けず `use:announce` を付ける。

export type AnnounceKind = 'status' | 'alert';

/** 告げ役の字（App の目に見えない role=status と role=alert の中身）。 */
export const announcer = $state({ status: '', alert: '' });

/** 字を告げ役へ置く。空白を畳み、空の字は告げない。同じ字が続く時は一度空にしてから置く（読み上げは中身の変化で告げる）。 */
export function say(text: string, kind: AnnounceKind = 'status'): void {
  const t = text.replace(/\s+/g, ' ').trim();
  if (!t) return;
  if (announcer[kind] === t) {
    announcer[kind] = '';
    setTimeout(() => (announcer[kind] = t), 0);
  } else announcer[kind] = t;
}

/** 読み上げで読まれる字（aria-hidden の中を除く）。 */
function spoken(node: HTMLElement): string {
  const shown = node.cloneNode(true) as HTMLElement;
  shown.querySelectorAll('[aria-hidden="true"]').forEach((n) => n.remove());
  return shown.textContent ?? '';
}

/** 知らせの要素に付ける action：出た時と中身が変わった時に、その字を告げ役へ写す。 */
export function announce(node: HTMLElement, kind: AnnounceKind = 'status') {
  let k = kind;
  say(spoken(node), k);
  const mo = new MutationObserver(() => say(spoken(node), k));
  mo.observe(node, { childList: true, subtree: true, characterData: true });
  return {
    update(next: AnnounceKind = 'status') {
      k = next;
    },
    destroy() {
      mo.disconnect();
    },
  };
}
