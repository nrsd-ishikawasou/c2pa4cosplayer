#!/bin/bash
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0

# 配布物を集める（ci.yml の dist、release.yml・preview.yml の collect。P-10 の段1設計 決め62）。
# 使い方：tools/collect_dist.sh <bundle のフォルダー> <出力のフォルダー> [--app]
#   bundle の2段までの .exe・.dmg・.AppImage を写す。--app の時は <bundle>/macos/*.app も写す（minos の確かめと配布物の試験が読む）。
# CI の記録は認証が無いと読めないので、落ちた命令と訳を注記に出す（tools/fetch_onnxruntime.sh と同じ罠）。
set -euo pipefail
trap 'rc=$?; if [ "${GITHUB_ACTIONS:-}" = true ]; then cmd="${BASH_COMMAND%%$'"'"'\n'"'"'*}"; echo "::error file=tools/collect_dist.sh,line=${LINENO}::${cmd//%/%25} の終了コード ${rc}"; fi' ERR
B="${1:?bundle dir}"; OUT="${2:?out dir}"; APP="${3:-}"
note() { # 訳を注記に（CI の外は標準の誤りの出力に）。注記の字は % を %25 に、改行は呼ぶ側で空白に
  local m="${1//%/%25}"
  if [ "${GITHUB_ACTIONS:-}" = true ]; then echo "::error title=collect_dist::$m"; else echo "$1" >&2; fi
}
mkdir -p "$OUT"
find "$B" -maxdepth 2 \( -name '*.exe' -o -name '*.dmg' -o -name '*.AppImage' \) -exec cp {} "$OUT/" \;
if [ "$APP" = --app ]; then
  # macOS の /bin/bash は 3.2 なので、空の配列を set -u で展開しない（for と [ -d ] で数える）
  found=0
  for a in "$B"/macos/*.app; do
    [ -d "$a" ] || continue
    found=1
    err="$(mktemp)"
    if ! cp -R "$a" "$OUT/" 2>"$err"; then
      note "cp -R $(basename "$a") failed: $(head -c 3000 "$err" | tr '\n' ' ')"
      exit 1
    fi
    rm -f "$err"
  done
  if [ "$found" != 1 ]; then
    note "no .app in $B/macos: $(ls -A "$B/macos" 2>&1 | tr '\n' ' ')"
    exit 1
  fi
fi
ls -la "$OUT"
