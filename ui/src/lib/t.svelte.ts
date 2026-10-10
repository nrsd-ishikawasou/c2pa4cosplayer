// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 画面から呼ぶ文言の関数（store.lang に追従）。
import { store } from './store.svelte';
import { errorParts, translate, LANG_ATTR } from './i18n';

export function t(key: string, args: Record<string, unknown> = {}): string {
  return translate(store.lang, key, args);
}

export function err(number: string) {
  return errorParts(store.lang, number);
}

export function langAttr(): string {
  return LANG_ATTR[store.lang];
}
