#!/bin/bash
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0

# PDF/A・PDF/UA の検証（第1章 10.11、第11章 8.1）。core-render の試験が NRSD_PDF_OUT に書いた PDF を veraPDF（Docker 像 verapdf/cli）で確かめる。
# ファイル名の形：<種類>-<a2u|a3u>-<言語>.pdf。a3u は PDF/A-3u と PDF/UA-1、a2u は PDF/A-2u と PDF/UA-1。
# 使い方：tools/verapdf_check.sh <PDF のフォルダー>   環境 VERAPDF_IMAGE（既定は下の版の札と digest）
# 像は版の札と digest で固定する（`latest` は検証の規則の更新で、こちらが何も変えずに判定が変わり得る。上げる時は札と digest を
# 一緒に替える。v1.30.4 は 2026-12-03 の物。P-10 の段1設計 決め95）
set -euo pipefail
DIR="$(cd "${1:?dir}" && pwd)"
IMG="${VERAPDF_IMAGE:-verapdf/cli:v1.30.4@sha256:33c75662a7e35b4984b1debb67b6be92aaa7831137d3b78f555f67662f8e2733}"
rc=0; n=0
for f in "$DIR"/*.pdf; do
  [ -e "$f" ] || { echo "no PDF in $DIR" >&2; exit 2; }
  n=$((n+1)); name="$(basename "$f")"
  case "$name" in *-a3u-*) flavour=3u ;; *-a2u-*) flavour=2u ;; *) echo "$name: unknown flavour in the name" >&2; rc=1; continue ;; esac
  for fl in "$flavour" ua1; do
    if docker run --rm -v "$DIR:/data:ro" "$IMG" --flavour "$fl" --format text "/data/$name" | grep -q "PASS"; then
      echo "PASS $fl $name"
    else
      echo "FAIL $fl $name" >&2; rc=1
    fi
  done
done
echo "verapdf: $n files"
exit $rc
