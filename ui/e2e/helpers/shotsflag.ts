// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// Flathub の screenshot の写しの流しの印（P-9 の段1設計 決め52）。wdio の設定・手元の代理・利用者の値からも読むので、
// 何も取り込まない。環境変数 `E2E_SHOTS_DIR`（写しの置き場）が在る時だけ写しの流し。
export const SHOTS_DIR = process.env.E2E_SHOTS_DIR ?? '';
export const SHOTS = SHOTS_DIR !== '';
