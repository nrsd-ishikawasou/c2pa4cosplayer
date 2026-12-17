// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 長い処理の途中の閉じる（第1章 10.5。app-client の段1設計 決め173 (D)、ui の決め245）。殻が閉じるを止めて
// `close_blocked` を送り、画面（App.svelte）が確かめる。「止めて閉じる」は中心に選んだ印を立ててから窓を閉じる（殻は
// 確かめずに閉じる時の流れへ。流れが処理を止めて待つ）。
import { commands } from '$lib/bindings';

export async function closeAfterStopping(): Promise<void> {
  await commands.confirm_close();
  const { getCurrentWindow } = await import('@tauri-apps/api/window');
  await getCurrentWindow().close();
}

/** 確かめの本文に差し込む処理の名の鍵（画面の `store.busy`。無い・知らない時は「処理」）。 */
export function busyOpKey(busy: string | null): string {
  const known = ['export', 'backup', 'restore', 'autoplace', 'register'];
  return `dialog.close_busy.op.${busy && known.includes(busy) ? busy : 'other'}`;
}
