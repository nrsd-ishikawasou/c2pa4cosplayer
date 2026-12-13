// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 窓へのドラッグ＆ドロップの受け先（第10章 8。ui の段1設計 決め156）。

/** 落とした写真・フォルダーを受ける画面（G-07・G-08 は書き出しの流れ、G-13 は確かめる、G-06 は控えから戻す、G-14 は
 *  転載画像・画面の画像の欄）。 */
export const DROP_TARGETS: readonly string[] = ['G06', 'G07', 'G08', 'G13', 'G14'];

/** 落とした物を渡す画面の番号。受け先でない画面と、記録を消して消せなかった物を示している間は null。 */
export function dropTarget(current: string, wipeFailed: boolean): string | null {
  if (wipeFailed || !DROP_TARGETS.includes(current)) return null;
  return current;
}
