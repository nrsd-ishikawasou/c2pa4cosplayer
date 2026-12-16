#!/bin/bash
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0

# CI の runner の上で apt の包みを入れる（ci.yml の test・lint・pixels、perf.yml、pages.yml。P-10 の段1設計 決め81・82）。
# 使い方：tools/apt_get.sh <包み>…
# 包みの並びに apt-get install の選択肢（例 `--no-upgrade`：入っている包みを上げない。24.04 の AppImage の job。P-10 の段1設計
# 決め97）を置くと、そのまま apt-get に渡る。
# CI の記録は認証が無いと読めないので、落ちた回ごとに apt の出力の末尾を注記に出す。2026-12-16 の落ちの訳は、runner の像
# （ubuntu-latest、Ubuntu 26.04）が置く Microsoft の置き場（packages.microsoft.com）の 403 で、試し直しでは通らなかった。
# 入れる包みは Ubuntu の置き場の物なので、update の落ちでは止めず（警告）install に進み、成否は install で決める。install が
# 落ちたら間を置いて update から3回まで試す。root（容器の中）では sudo を使わない。包みの問い（tzdata 等）で止まらないよう、
# DEBIAN_FRONTEND=noninteractive を sudo を越えて渡す（sudo は環境を落とすので env で）。
# 容器の job（ubuntu:22.04。checkout が使う git が無い）は、checkout の前にこの台本だけを API で回の commit から /tmp に取って
# 走らせる（P-10 の段1設計 決め90）。台本は自分の場所の他を読まない。
# --upgrade：配る物を組む容器は、入れる前に包みを置き場の最新に上げる（update の後に dist-upgrade。像が先に入れた包みも上げ、
# 同梱の部品に最新の修正を入れ、その版の源が置き場にあるように。決め91）。
set -uo pipefail
UPGRADE=
if [ "${1:-}" = --upgrade ]; then UPGRADE=1; shift; fi
[ $# -gt 0 ] || { echo "使い方：tools/apt_get.sh [--upgrade] <包み>…" >&2; exit 2; }
SUDO=sudo
[ "$(id -u)" = 0 ] && SUDO=
WAIT="${APT_GET_WAIT:-15}"
OUT="$(mktemp)"
trap 'rm -f "$OUT"' EXIT
note() { # note <warning|error> <文>：訳を注記に（CI の外は標準の誤りの出力に）。% を %25 に、改行を空白に
  local m="${2//%/%25}"
  m="${m//$'\n'/ }"
  if [ "${GITHUB_ACTIONS:-}" = true ]; then echo "::$1 title=apt-get::$m"; else echo "$2" >&2; fi
}
run() { # run <命令…>：出力を写し、末尾を $OUT に残して終了コードを返す
  "$@" >"$OUT" 2>&1
  local rc=$?
  cat "$OUT"
  return "$rc"
}
tail_of() { tail -n 15 "$OUT" | tr '\n' ' ' | head -c 3000; }
aptget() { run $SUDO env DEBIAN_FRONTEND=noninteractive apt-get -o Acquire::Retries=3 "$@"; }
for i in 1 2 3; do
  aptget update
  rc=$?
  [ "$rc" -eq 0 ] || note warning "apt-get update の ${i} 回目が落ちた（終了コード ${rc}。入れる段へ進む）：$(tail_of)"
  step=install
  rc=0
  if [ -n "$UPGRADE" ]; then
    step=dist-upgrade
    aptget -y dist-upgrade
    rc=$?
  fi
  if [ "$rc" -eq 0 ]; then
    step=install
    aptget install -y --no-install-recommends "$@"
    rc=$?
    [ "$rc" -eq 0 ] && exit 0
  fi
  if [ "$i" -lt 3 ]; then
    note warning "apt-get ${step} の ${i} 回目が落ちた（終了コード ${rc}。update からやり直す）：$(tail_of)"
    sleep "$WAIT"
  else
    note error "apt-get ${step} の ${i} 回目が落ちた（終了コード ${rc}）：$(tail_of)"
  fi
done
exit 1
