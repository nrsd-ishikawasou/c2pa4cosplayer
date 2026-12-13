#!/bin/bash
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0

# 再現可能ビルドの確かめ（第9章 3.2、第11章 8.1）：2つの環境で作った成果物の署名を外して SHA-256 を比べる。
# 使い方：tools/reproducible_compare.sh <a> <b>
#   .exe：signtool remove /s（Windows でだけ）、.app/.dmg：codesign --remove-signature（macOS でだけ）、それ以外（Linux の実行物・AppImage）：そのまま。
set -euo pipefail
A="${1:?a}"; B="${2:?b}"
strip_sig() {
  local f="$1" out="$2"
  cp "$f" "$out"
  case "$f" in
    *.exe) command -v signtool >/dev/null && signtool remove /s "$out" >/dev/null ;;
    *.app|*.dmg) command -v codesign >/dev/null && codesign --remove-signature "$out" 2>/dev/null || true ;;
  esac
}
W="$(mktemp -d)"; trap 'rm -rf "$W"' EXIT
strip_sig "$A" "$W/a"; strip_sig "$B" "$W/b"
ha="$(sha256sum "$W/a" | cut -d' ' -f1)"; hb="$(sha256sum "$W/b" | cut -d' ' -f1)"
echo "$ha  $A"; echo "$hb  $B"
if [ "$ha" != "$hb" ]; then
  echo "NOT reproducible" >&2
  # ELF（Linux の実行物）なら、違う節と前後の字を出す（CI では注記。P-10 の段1設計 決め43）。ELF でなければ道具は 2 を返すだけ
  python3 "$(dirname "$0")/diff_elf_sections.py" "$W/a" "$W/b" || true
  exit 1
fi
echo "reproducible"
