#!/bin/bash
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0

# DD-9-8：AppImage のビルドで tauri-bundler が取得した実行部（type2-runtime）と linuxdeploy とそのプラグインの SHA-256 を印字する。
# CI はこの出力をリリースの記録（dist/<版>/bundler-tools-sha256.txt）と部品表に載せる。
# 使い方：tools/appimage_runtime_hash.sh [<tauri のキャッシュ。既定 ~/.cache/tauri>]
set -euo pipefail
CACHE="${1:-${XDG_CACHE_HOME:-$HOME/.cache}/tauri}"
[ -d "$CACHE" ] || { echo "no tauri cache: ${CACHE}（AppImage をまだ組んでいない）" >&2; exit 2; }
found=0
while IFS= read -r -d '' f; do
  sha256sum "$f" | sed "s#  $CACHE/#  #"
  found=1
done < <(find "$CACHE" -type f \( -iname 'linuxdeploy*' -o -iname '*runtime*' -o -iname 'AppRun*' \) -print0 | sort -z)
[ "$found" = 1 ] || { echo "no linuxdeploy/runtime files under $CACHE" >&2; exit 2; }
