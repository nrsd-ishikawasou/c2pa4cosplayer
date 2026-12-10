// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 表示の配慮（第10章 7「G-20『設定』に『表示の配慮』の切り替え（告知先アカウントと事件の URL を伏せる）」。
// ui の段1設計 決め47、段2設計 項2）。伏せるのは表示だけで、開く・写す操作は元の値を使う。入力の欄は伏せない。

import { store } from './store.svelte';

/** 設定の「表示の配慮」が入りか。 */
export function privacyOn(): boolean {
  return store.setting<boolean>('device.display.privacy_mask') === true;
}

/** 入りなら URL のホストに `/…` を付けた字句（パス・ハンドルを伏せる）。読めない URL は `…`。 */
export function maskUrl(url: string, on: boolean = privacyOn()): string {
  if (!on) return url;
  try {
    return `${new URL(url).host}/…`;
  } catch {
    return '…';
  }
}

/** 文の中の各 URL を伏せた字句に替える（ひな形の表示。写しは元の文）。 */
export function maskIn(text: string, urls: readonly string[], on: boolean = privacyOn()): string {
  if (!on) return text;
  let out = text;
  for (const u of urls) if (u) out = out.split(u).join(maskUrl(u, true));
  return out;
}
