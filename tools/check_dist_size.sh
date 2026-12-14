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
  else
    echo "ok  $(basename "$f")  $size"
  fi
done
exit $rc
