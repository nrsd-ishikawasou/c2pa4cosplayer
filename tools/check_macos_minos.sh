#!/bin/bash
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0

# macOS：同梱の動的ライブラリ（ONNX ランタイム等）の minos がアプリの下限（LSMinimumSystemVersion。第11章 3.1 の 13.3）以下であることを確かめる（第11章 8.2）。
# 使い方：tools/check_macos_minos.sh <x.app> <下限（例 13.3）>
set -euo pipefail
APP="${1:?app}"; MIN="${2:?min}"
rc=0; n=0
ver_le() { [ "$(printf '%s\n%s\n' "$1" "$2" | sort -V | head -1)" = "$1" ]; }
while IFS= read -r -d '' f; do
  n=$((n+1))
  minos="$(otool -l "$f" 2>/dev/null | awk '/LC_BUILD_VERSION/{b=1} b&&/minos/{print $2; exit}')"
  [ -n "$minos" ] || minos="$(otool -l "$f" 2>/dev/null | awk '/LC_VERSION_MIN_MACOSX/{b=1} b&&/version/{print $2; exit}')"
  [ -n "$minos" ] || { echo "? $f (no minos)"; continue; }
  if ver_le "$minos" "$MIN"; then echo "ok $minos $f"; else echo "TOO NEW $minos > $MIN $f" >&2; rc=1; fi
done < <(find "$APP" \( -name '*.dylib' -o -perm -u+x -type f \) -print0)
echo "minos: $n files checked against $MIN"
exit $rc
