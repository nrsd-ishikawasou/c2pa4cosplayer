#!/bin/bash
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0

# CI の runner の上で apt の包みを入れる（ci.yml の test・lint・pixels、perf.yml、pages.yml。P-10 の段1設計 決め81）。
# 使い方：tools/apt_get.sh <包み>…
# runner の apt の取得は時に落ちる（2026-12-16 に2つの job で終了コード 100）。CI の記録は認証が無いと読めないので、
# 落ちた回ごとに apt の出力の末尾を注記に出し、update と install を間を置いて3回まで試す。root（容器の中）では sudo を使わない。
set -uo pipefail
[ $# -gt 0 ] || { echo "使い方：tools/apt_get.sh <包み>…" >&2; exit 2; }
SUDO=sudo
[ "$(id -u)" = 0 ] && SUDO=
WAIT="${APT_GET_WAIT:-15}"
note() { # 訳を注記に（CI の外は標準の誤りの出力に）。% を %25 に、改行を空白に
  local m="${1//%/%25}"
  m="${m//$'\n'/ }"
  if [ "${GITHUB_ACTIONS:-}" = true ]; then echo "::error title=apt-get::$m"; else echo "$1" >&2; fi
}
try() { # try <名> <命令…>：3回まで。落ちた回ごとに注記
  local name="$1" out rc i
  shift
  out="$(mktemp)"
  for i in 1 2 3; do
    "$@" >"$out" 2>&1
    rc=$?
    cat "$out"
    if [ "$rc" -eq 0 ]; then
      rm -f "$out"
      return 0
    fi
    note "${name} の ${i} 回目が落ちた（終了コード ${rc}）：$(tail -n 15 "$out" | tr '\n' ' ' | head -c 3000)"
    [ "$i" -lt 3 ] && sleep "$WAIT"
  done
  rm -f "$out"
  return 1
}
try "apt-get update" $SUDO apt-get -o Acquire::Retries=3 update || exit 1
try "apt-get install" $SUDO apt-get -o Acquire::Retries=3 install -y --no-install-recommends "$@" || exit 1
