#!/bin/bash

# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0

# ONNX ランタイムの共有ライブラリを公式リリースから取り、REUSE.toml の素材の目録（nrsd- の鍵）のハッシュで確かめて assets/runtime/<target>/ に置く。
# 使い方：tools/fetch_onnxruntime.sh [<target triple>]（省略時は rustc の host）。Python 3.11 以上（tomllib）。
set -euo pipefail
cd "$(dirname "$0")/.."
TARGET="${1:-$(rustc -vV | sed -n 's/^host: //p')}"
read -r URL ASHA MEMBER PATH_REL LSHA < <(python3 - "$TARGET" <<'EOF'
import sys, tomllib
r = tomllib.load(open("REUSE.toml", "rb"))
for a in r["annotations"]:
    if a.get("nrsd-kind") == "runtime" and a.get("nrsd-target") == sys.argv[1]:
        p = a["path"][0] if isinstance(a["path"], list) else a["path"]
        print(a["nrsd-source"], a["nrsd-archive-sha256"], a["nrsd-archive-member"], p.removeprefix("assets/"), a["nrsd-sha256"])
        break
else:
    sys.exit(f"no runtime entry for {sys.argv[1]}")
EOF
)
TMP="$(mktemp -d)"; trap 'rm -rf "$TMP"' EXIT
ARCHIVE="$TMP/$(basename "$URL")"
echo "fetch $URL"
curl -sSL -o "$ARCHIVE" "$URL"
echo "$ASHA  $ARCHIVE" | sha256sum -c - >/dev/null
mkdir -p "assets/$(dirname "$PATH_REL")"
case "$ARCHIVE" in
  *.zip) unzip -p "$ARCHIVE" "$MEMBER" > "assets/$PATH_REL" ;;
  *) tar xzOf "$ARCHIVE" "$MEMBER" > "assets/$PATH_REL" ;;
esac
chmod +x "assets/$PATH_REL"
echo "$LSHA  assets/$PATH_REL" | sha256sum -c -
