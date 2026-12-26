#!/bin/bash
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0

# workflow の確かめ（P-10 の段1設計 決め114 (d)）：actionlint で式・文脈・action の入力を、shellcheck で run の台本を当てる
# （shellcheck は warning 以上。既定の枝でしか動かない release・preview・pages 等の誤りを、動く前に毎回捕まえる）。
# 使い方：tools/actionlint.sh   （リポジトリの根で。shellcheck は PATH に要る：CI は tools/apt_get.sh shellcheck）
#   actionlint は rhysd/actionlint の公開のリリースの実行物を、版と tar の SHA-256 を固定して取る。誤りは CI の注記に出す。
set -euo pipefail
V=1.7.7
SHA=023070a287cd8cccd71515fedc843f1985bf96c436b7effaecce67290e7e0757
D="${RUNNER_TEMP:-${TMPDIR:-/tmp}}/actionlint-$V"
if [ ! -x "$D/actionlint" ]; then
  mkdir -p "$D"
  curl -sSfL --retry 3 -o "$D/actionlint.tar.gz" "https://github.com/rhysd/actionlint/releases/download/v${V}/actionlint_${V}_linux_amd64.tar.gz"
  echo "$SHA  $D/actionlint.tar.gz" | sha256sum -c - > /dev/null
  tar xzf "$D/actionlint.tar.gz" -C "$D" actionlint
fi
if ! command -v shellcheck > /dev/null; then
  echo "::error title=actionlint::shellcheck が無い（tools/apt_get.sh shellcheck）"
  exit 1
fi
export SHELLCHECK_OPTS="${SHELLCHECK_OPTS:---severity=warning}"
"$D/actionlint" -format '{{range $err := .}}::error file={{$err.Filepath}},line={{$err.Line}},col={{$err.Column}}::{{$err.Message}}\n{{end}}' .github/workflows/*.yml
