#!/bin/bash
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0

# ミラーへ写す道具 ossutil 1.x を、版と SHA-256 を固定して取る（pages.yml の TUF の job と運営者の PC。手順書 03）。
# Alibaba の install.sh は /usr/bin に root で書き、版も中身も固定しない（P-10 の段1設計 決め65）。
# SHA-256 は Alibaba の一覧（ossutil-v1.7.19-sha256sum.log）の値で、取った zip を自分で計った値と一致した（2026-12-14）。
# 使い方：tools/fetch_ossutil.sh <置き場>   → <置き場>/ossutil
set -euo pipefail
# GitHub Actions の中では、落ちた命令と行を注記に出す（ログは認証が無いと読めない。tools/fetch_onnxruntime.sh と同じ罠）
trap 'rc=$?; if [ "${GITHUB_ACTIONS:-}" = true ]; then cmd="${BASH_COMMAND%%$'"'"'\n'"'"'*}"; echo "::error file=tools/fetch_ossutil.sh,line=${LINENO}::${cmd//%/%25} の終了コード ${rc}"; fi' ERR
OUT="${1:?dir}"
VER=1.7.19
if [ "$(uname -s)-$(uname -m)" != Linux-x86_64 ]; then
  echo "ossutil は Linux の x86-64 の物だけを固定している（この機械：$(uname -s)-$(uname -m)）" >&2
  exit 2
fi
NAME="ossutil-v$VER-linux-amd64"
SHA=dcc512e4a893e16bbee63bc769339d8e56b21744fd83c8212a9d8baf28767343
TMP="$(mktemp -d)"; trap 'rm -rf "$TMP"' EXIT
curl -fsSL "https://gosspublic.alicdn.com/ossutil/$VER/$NAME.zip" -o "$TMP/$NAME.zip"
echo "$SHA  $TMP/$NAME.zip" | sha256sum -c - >/dev/null
mkdir -p "$OUT"
# 包みから1つの項を取り出す（tools/fetch_onnxruntime.sh と同じく Python で）
python3 - "$TMP/$NAME.zip" "$NAME/ossutil" "$OUT/ossutil" <<'EOF'
import sys
import zipfile

archive, member, out = sys.argv[1:4]
with zipfile.ZipFile(archive) as z:
    data = z.read(member)
with open(out, "wb") as o:
    o.write(data)
EOF
chmod 755 "$OUT/ossutil"
echo "ossutil $VER -> $OUT/ossutil"
