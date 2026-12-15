// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

/**
 * 試験の利用者（流れ1で入れ、後の流れは合言葉で開ける）。ハンドルネームは仕様の上限の50字（第2章 2.3。空白の無い長い字が
 * 最小の窓と2.0倍で欄を横に押し広げないかを測りに当てる。ui の段1設計 決め210）。
 */
export const HANDLE = 'e2e_cosplayer_' + 'a'.repeat(36);
export const PASSPHRASE = 'e2e-passphrase-0123456789';
