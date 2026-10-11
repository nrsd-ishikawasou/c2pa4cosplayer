// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

import { join, resolve } from 'node:path';

/** 組んだ殻の binary（`C2PA4COSPLAYER_E2E_BIN` で差し替え）。 */
export function binPath(): string {
  const root = resolve(import.meta.dirname, '..', '..', '..');
  return (
    process.env.C2PA4COSPLAYER_E2E_BIN ??
    join(
      root,
      'dev',
      'src',
      'app-tauri',
      'target',
      'release',
      process.platform === 'win32' ? 'c2pa4cosplayer.exe' : 'c2pa4cosplayer',
    )
  );
}
