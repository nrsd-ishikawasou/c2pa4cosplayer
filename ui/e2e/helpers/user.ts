// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

import { SHOTS } from './shotsflag.ts';

/**
 * 仕様の上限の50字のハンドルネーム（第2章 2.3。空白の無い長い字が最小の窓と2.0倍で欄を横に押し広げないかを測りに当てる。
 * ui の段1設計 決め210）。流れ1 の上限を超える確かめはいつもこれに1字足して行う。
 */
export const LONG_HANDLE = 'e2e_cosplayer_' + 'a'.repeat(36);
/**
 * 試験の利用者（流れ1で入れ、後の流れは合言葉で開ける）。ふだんは上限の50字。Flathub の screenshot の写しの流しは見本の名
 * （手順書 02 の「Flathub の screenshot」の 2。P-9 の段1設計 決め52）。
 */
export const HANDLE = SHOTS ? 'Sample Photographer' : LONG_HANDLE;
/** 告知先アカウント。写しの流しは例の域名（RFC 2606。主な投稿先でない告知先は画面が注を1つ出すだけ）。 */
export const ACCOUNT = SHOTS ? 'https://example.com/sample-photographer' : 'https://x.com/e2e_cosplayer';
export const PASSPHRASE = 'e2e-passphrase-0123456789';
