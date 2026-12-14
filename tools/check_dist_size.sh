#!/bin/bash
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0

# 第9章 2.1 の判定：配布物（.exe・.dmg・.AppImage）は 300MB 以下。超えればリリースを止める。
# 使い方：tools/check_dist_size.sh <dist/<版>> [<上限のバイト。既定 300MB>]
set -euo pipefail
DIR="${1:?dir}"; LIMIT="${2:-$((300 * 1024 * 1024))}"
rc=0
for f in "$DIR"/*.exe "$DIR"/*.dmg "$DIR"/*.AppImage; do
  [ -f "$f" ] || continue
  # POSIX の wc -c（GNU の stat -c は macOS の BSD の stat に無い。P-10 の段1設計 決め57 の DM8）。前の空白は算術で外す
  size=$(($(wc -c < "$f")))
  if [ "$size" -gt "$LIMIT" ]; then
    echo "TOO LARGE  $(basename "$f")  $size > $LIMIT"; rc=1
    if [ "${GITHUB_ACTIONS:-}" = true ]; then
      # 記録は認証が無いと読めないので注記に。.app があれば中の大きい物を大きい順に12まで添える（P-10 の段1設計 決め62）。
      # head を使わず awk で絞る（pipefail の下で sort が SIGPIPE を受けて落ちないように）
      parts=""
      for app in "$DIR"/*.app; do
        [ -d "$app" ] || continue
        parts="$parts $( { du -sk "$app"/Contents/MacOS/* "$app"/Contents/Resources/* 2>/dev/null || true; } | sort -rn | awk -F'\t' 'NR <= 12 { n = $2; sub(/.*\//, "", n); printf "%s=%sKB ", n, $1 }')"
      done
      # 変数のすぐ後ろの日本語の前は波括弧（macOS の bash は 0xEF を名の字に読む。P-9 の段1設計 決め27）
      echo "::error title=dist size::$(basename "$f") ${size} > ${LIMIT}（第9章 2.1）${parts}"
    fi
  else
    echo "ok  $(basename "$f")  $size"
  fi
done
exit $rc
