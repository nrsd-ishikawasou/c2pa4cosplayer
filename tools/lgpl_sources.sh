#!/bin/bash
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0

# AppImage に同梱した OS 由来の共有の部品（LGPL）の対応するソースの包みを集める（第11章 5.1 の例外 ③、第9章 6.1 の 6、6.2）。
# Ubuntu 22.04 のビルドの容器の中で動かす。deb-src を有効にし、同梱した .so を持つパッケージのソースを apt-get source --download-only で取る。
# 使い方：tools/lgpl_sources.sh <appimage_libs.sh の一覧> <出力のフォルダー>   → <出力>/<source>_<version>.{dsc,orig.tar.*,debian.tar.*} と SOURCES.txt
set -euo pipefail
LIST="${1:?libs list}"; OUT="${2:?out dir}"
mkdir -p "$OUT"
if ! grep -q '^deb-src' /etc/apt/sources.list /etc/apt/sources.list.d/*.list 2>/dev/null; then
  sed -n 's/^deb /deb-src /p' /etc/apt/sources.list >> /etc/apt/sources.list
  apt-get update -qq
fi
: > "$OUT/SOURCES.txt"
declare -A seen
while read -r lib; do
  [ -n "$lib" ] || continue
  pkg="$(dpkg -S "$lib" 2>/dev/null | head -1 | cut -d: -f1 || true)"
  [ -n "$pkg" ] || { echo "$lib: not from a package (bundled by the bundler)" >> "$OUT/SOURCES.txt"; continue; }
  src="$(apt-cache showsrc "$pkg" 2>/dev/null | sed -n 's/^Package: //p' | head -1)"
  [ -n "$src" ] || src="$pkg"
  if [ -z "${seen[$src]:-}" ]; then
    seen[$src]=1
    ( cd "$OUT" && apt-get source --download-only -qq "$src" )
    echo "$lib -> $pkg -> source $src" >> "$OUT/SOURCES.txt"
  else
    echo "$lib -> $pkg -> source $src (already)" >> "$OUT/SOURCES.txt"
  fi
done < "$LIST"
echo "lgpl sources: $(ls "$OUT" | wc -l) files in $OUT"
