#!/bin/bash
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0

# DMG を公証して staple する（第9章 3.1。release.yml・preview.yml の macOS の job。P-10 の段1設計 決め71）。
# 使い方：tools/notarize_dmg.sh <DMG>
#   tauri-bundler 2.9.4 は .app を公証して staple し、DMG は署名だけする。資格の渡し方と結果の読み方は、bundler が .app で
#   使う形（tauri-macos-sign 2.3.4 の lib.rs の notarytool submit・log）に合わせ、staple と validate の終了コードも見る。
# 資格：環境の APPLE_API_KEY（鍵の番号）・APPLE_API_ISSUER（発行者）・APPLE_API_KEY_PATH（.p8 の道。workflow の前の段が置く）。
# CI の記録は認証が無いと読めないので、落ちた命令と訳を注記に出す（tools/collect_dist.sh と同じ罠）。macOS の /bin/bash は 3.2。
set -euo pipefail
trap 'rc=$?; if [ "${GITHUB_ACTIONS:-}" = true ]; then cmd="${BASH_COMMAND%%$'"'"'\n'"'"'*}"; echo "::error file=tools/notarize_dmg.sh,line=${LINENO}::${cmd//%/%25} の終了コード ${rc}"; fi' ERR
DMG="${1:?DMG}"
NAME="${DMG##*/}"
note() { # 訳を注記に（CI の外は標準の誤りの出力に）。注記の字は % を %25 に、改行は呼ぶ側で空白に
  local m="${1//%/%25}"
  if [ "${GITHUB_ACTIONS:-}" = true ]; then echo "::error title=notarize DMG::$m"; else echo "$1" >&2; fi
}
if [ -z "${APPLE_API_KEY:-}" ] || [ -z "${APPLE_API_ISSUER:-}" ] || [ -z "${APPLE_API_KEY_PATH:-}" ]; then
  note "${NAME}: 資格が空（APPLE_API_KEY・APPLE_API_ISSUER・APPLE_API_KEY_PATH。環境 release の秘密と .p8 の段）"
  exit 1
fi
AUTH=(--key-id "$APPLE_API_KEY" --key "$APPLE_API_KEY_PATH" --issuer "$APPLE_API_ISSUER")
field() { # 提出の答えの JSON の欄（無ければ空）
  python3 -c 'import json, sys; print(json.load(sys.stdin).get(sys.argv[1]) or "")' "$1" 2>/dev/null || true
}
OUT=$(xcrun notarytool submit "$DMG" --output-format json --wait "${AUTH[@]}") || true
STATUS=$(printf '%s' "$OUT" | field status)
if [ "$STATUS" != Accepted ]; then
  ID=$(printf '%s' "$OUT" | field id)
  if [ -n "$ID" ]; then xcrun notarytool log "$ID" "${AUTH[@]}" || true; fi
  note "${NAME}: 公証が受け付けられない（状態 ${STATUS:-不明}）: $(printf '%s' "$OUT" | tr '\n' ' ')"
  exit 1
fi
if ! xcrun stapler staple -v "$DMG"; then note "${NAME}: staple が通らない"; exit 1; fi
if ! xcrun stapler validate "$DMG"; then note "${NAME}: staple の確かめが通らない"; exit 1; fi
echo "notarized and stapled: ${NAME}"
