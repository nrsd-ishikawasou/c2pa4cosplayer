// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 公開ページ（第8章 3.1 の恒久の URL。core-rights の BASE_URL と同じ根）の URL を画面で1か所に（ui の決め116）。
import type { Lang } from './lang';

/** 公開ページの根。 */
export const PUBLIC_SITE = 'https://c2pa4cosplayer.nrsd.jp/';

/** 画面の言語の公開ページの入口（`site/<ja|zh|en>/`。「入手」の節が README とリリースへ結ぶ）。 */
export function siteTop(lang: Lang): string {
  return `${PUBLIC_SITE}${lang}/`;
}
