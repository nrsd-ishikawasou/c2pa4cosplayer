#!/bin/bash
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0

# AppImage に同梱した OS 由来の共有の部品（LGPL）の対応するソースの包みを集める（第11章 5.1 の例外 ③、第9章 6.1 の 6、6.2）。
# Ubuntu 22.04 のビルドの容器の中で動かす。deb-src を有効にし、同梱した .so を持つパッケージのソースを apt-get source --download-only で取る。
# 源は組むのに使った版（入れてある包みの源の名と版。dpkg-query の ${source:Package}・${source:Version}）を名指しで取り
# （`源=版`。版を付けないと置き場の最新になる）、取れなければ止める（違う版の源を黙って置かない。P-10 の段1設計 決め91）。
# 使い方：tools/lgpl_sources.sh [--check] <appimage_libs.sh の一覧> <出力のフォルダー>   → <出力>/<source>_<version>.{dsc,orig.tar.*,debian.tar.*} と SOURCES.txt
#   --check：源を落とさず、その版が置き場にあるかだけを見る（apt-get source --print-uris。CI の dist）
#   源の置き場の一覧は LGPL_SOURCES_LIST（既定 /etc/apt/sources.list。試験が系の一覧を書かないため）
set -euo pipefail
MODE=--download-only
if [ "${1:-}" = --check ]; then MODE=--print-uris; shift; fi
LIST="${1:?libs list}"; OUT="${2:?out dir}"
SOURCES_LIST="${LGPL_SOURCES_LIST:-/etc/apt/sources.list}"
fail() { # 止めた訳を標準の誤りの出力に。CI では注記にも（記録は認証が無いと読めない）
  echo "$1" >&2
  if [ "${GITHUB_ACTIONS:-}" = true ]; then echo "::error title=lgpl-sources::$1"; fi
  exit 1
}
mkdir -p "$OUT"
if ! grep -qs '^deb-src' "$SOURCES_LIST" "$(dirname "$SOURCES_LIST")"/sources.list.d/*.list; then
  sed -n 's/^deb /deb-src /p' "$SOURCES_LIST" >> "$SOURCES_LIST"
  # 置き場の同期の途中（「File has unexpected size … Mirror sync in progress?」。2026-12-17 に security.ubuntu.com で出た）等の
  # 一時の落ちは、間を置いて3回まで取り直す。落ち続けたら apt の文を出して止める（目録が無いまま「置き場に無い」と言わない）
  upd_log="$(mktemp)"
  trap 'rm -f "$upd_log"' EXIT
  for i in 1 2 3; do
    apt-get -o Acquire::Retries=3 update -qq >"$upd_log" 2>&1 && break
    [ "$i" -lt 3 ] || fail "apt-get update (deb-src) failed 3 times: $(grep '^E:' "$upd_log" | head -n 2 | tr '\n' ' ' | head -c 1500)"
    sleep "${LGPL_WAIT:-30}"
  done
fi
: > "$OUT/SOURCES.txt"
declare -A seen
while read -r lib; do
  [ -n "$lib" ] || continue
  pkg="$(dpkg -S "$lib" 2>/dev/null | head -1 | cut -d: -f1 || true)"
  [ -n "$pkg" ] || { echo "$lib: not from a package (bundled by the bundler)" >> "$OUT/SOURCES.txt"; continue; }
  read -r src ver < <(dpkg-query -W -f='${source:Package} ${source:Version}\n' "$pkg")
  [ -n "$src" ] && [ -n "$ver" ] || fail "$lib -> $pkg: no source name or version"
  if [ -z "${seen[$src]:-}" ]; then
    seen[$src]=1
    ( cd "$OUT" && apt-get -o Acquire::Retries=3 source "$MODE" -qq "$src=$ver" ) || fail "$lib -> $pkg -> source $src $ver: not in the archive"
    echo "$lib -> $pkg -> source $src $ver" >> "$OUT/SOURCES.txt"
  else
    echo "$lib -> $pkg -> source $src $ver (already)" >> "$OUT/SOURCES.txt"
  fi
done < "$LIST"
echo "lgpl sources: $(ls "$OUT" | wc -l) files in $OUT"
