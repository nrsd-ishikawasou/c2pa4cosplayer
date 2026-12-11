// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 更新の入れ替え（第9章 DD-9-5「入れ替えは閉じる時か利用者が押した時」）。窓を閉じると殻（app-tauri）の on_close が
// 入れ替える。画面の上端（App.svelte）と G-21 の先頭の更新の欄の2か所が使う（ui の段1設計 決め103 (c)）。
export async function restartForUpdate(): Promise<void> {
  const { getCurrentWindow } = await import('@tauri-apps/api/window');
  await getCurrentWindow().close();
}
