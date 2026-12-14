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
  # ELF（Linux の実行物）なら、違いが全部、道具の欠けとして宣言した関数の中（tools/known_repro_diff.txt の、rust-toolchain.toml の
  # 版の行）かを見る。宣言の内だけなら通し（CI では warning の注記）、ほかの違いは節と前後の字を error の注記に出して止める
  # （P-10 の段1設計 決め43・70）。ELF でなければ道具は 2 を返し、止める
  HERE="$(cd "$(dirname "$0")" && pwd)"
  RUSTC="$(sed -n 's/^channel *= *"\(.*\)"/\1/p' "$HERE/../dev/src/rust-toolchain.toml")"
  rc=0
  python3 "$HERE/diff_elf_sections.py" --known "$HERE/known_repro_diff.txt" --rustc "$RUSTC" "$W/a" "$W/b" || rc=$?
  if [ "$rc" = 0 ]; then
    echo "reproducible except the toolchain differences declared for rustc $RUSTC in tools/known_repro_diff.txt"
    exit 0
  fi
  echo "NOT reproducible" >&2
  exit 1
fi
echo "reproducible"
