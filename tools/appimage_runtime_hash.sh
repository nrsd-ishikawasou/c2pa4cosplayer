#!/bin/bash
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0

# DD-9-8：AppImage のビルドで tauri-bundler が取得した実行部（type2-runtime）と linuxdeploy とそのプラグインの SHA-256 を印字する。
# CI はこの出力をリリースの記録（dist/<版>/bundler-tools-sha256.txt）と部品表に載せる。
# 使い方：tools/appimage_runtime_hash.sh [--appimage <AppImage>]… [<tauri のキャッシュ。既定 ~/.cache/tauri>]
#   --appimage：実行部は tauri のキャッシュに無い（linuxdeploy-plugin-appimage が組む時に入れる）ので、組んだ AppImage の始めの ELF
#   （大きさは section の表の終わり e_shoff＋e_shnum×e_shentsize。実行部の --appimage-offset と同じ）の SHA-256 と、中の上流の版の字
#   （type2-runtime の commit）を `<ハッシュ>  type2-runtime@<commit>` で印字する。実行はしない（P-9 の段1設計 決め41）。
set -euo pipefail
runtime_line() {
  local f=$1 shoff ent num size ver
  # ELF64・little endian だけを受ける（od の数の読みは x86 の手元と同じ並び）
  [ "$(head -c 6 "$f" | od -An -tx1 | tr -d ' \n')" = 7f454c460201 ] || { echo "not an ELF64 LE AppImage: $f" >&2; return 2; }
  shoff=$(od -An -t u8 -j 40 -N 8 "$f" | tr -d ' ')
  read -r ent num < <(od -An -t u2 -j 58 -N 4 "$f")
  size=$((shoff + ent * num))
  ver=$(head -c "$size" "$f" | grep -aoE 'type2-runtime/commit/[0-9a-f]+' | head -n 1 | sed 's#.*/##' || true)
  printf '%s  type2-runtime@%s\n' "$(head -c "$size" "$f" | sha256sum | cut -d' ' -f1)" "${ver:-unknown}"
}
apps=()
while [ "${1:-}" = --appimage ]; do
  apps+=("${2:?--appimage にファイルを渡す}")
  shift 2
done
for a in ${apps[@]+"${apps[@]}"}; do
  runtime_line "$a" || exit 2
done
CACHE="${1:-${XDG_CACHE_HOME:-$HOME/.cache}/tauri}"
[ -d "$CACHE" ] || { echo "no tauri cache: ${CACHE}（AppImage をまだ組んでいない）" >&2; exit 2; }
found=0
while IFS= read -r -d '' f; do
  sha256sum "$f" | sed "s#  $CACHE/#  #"
  found=1
done < <(find "$CACHE" -type f \( -iname 'linuxdeploy*' -o -iname '*runtime*' -o -iname 'AppRun*' \) -print0 | sort -z)
[ "$found" = 1 ] || { echo "no linuxdeploy/runtime files under $CACHE" >&2; exit 2; }
