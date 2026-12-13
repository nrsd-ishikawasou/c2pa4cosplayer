#!/bin/bash

# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0

# ONNX ランタイムの共有ライブラリを公式リリースから取り、REUSE.toml の素材の目録（nrsd- の鍵）のハッシュで確かめて assets/runtime/<target>/ に置く。
# 使い方：tools/fetch_onnxruntime.sh [<target triple>]（省略時は rustc の host）。Python 3.11 以上か、3.10 と tomli。
set -euo pipefail
# GitHub Actions の中では、落ちた命令と行を注記に出す（ログは認証が無いと読めない。P-10 の段1設計 決め32）
trap 'rc=$?; if [ "${GITHUB_ACTIONS:-}" = true ]; then cmd="${BASH_COMMAND%%$'"'"'\n'"'"'*}"; echo "::error file=tools/fetch_onnxruntime.sh,line=${LINENO}::${cmd//%/%25} の終了コード ${rc}"; fi' ERR
cd "$(dirname "$0")/.."
TARGET="${1:-$(rustc -vV | sed -n 's/^host: //p')}"
# Windows の Python は標準出力の改行を CRLF にするので \r を除いて読む
read -r URL ASHA MEMBER PATH_REL LSHA < <(python3 - "$TARGET" <<'EOF' | tr -d '\r'
import sys
try:
    import tomllib
except ImportError:  # Python 3.10（Ubuntu 22.04 の容器）は tomli（同じ API。P-10 の段1設計 決め29）
    import tomli as tomllib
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
# 包みから1つの項を取り出す。Git for Windows の bash には unzip が無いので Python で（P-10 の段1設計 決め34）
python3 - "$ARCHIVE" "$MEMBER" "assets/$PATH_REL" <<'EOF'
import sys
import tarfile
import zipfile

archive, member, out = sys.argv[1:4]
if archive.endswith(".zip"):
    with zipfile.ZipFile(archive) as z:
        data = z.read(member)
else:
    with tarfile.open(archive, "r:gz") as t:
        f = t.extractfile(member)
        if f is None:
            sys.exit(f"{member} is not a regular file in {archive}")
        data = f.read()
with open(out, "wb") as o:
    o.write(data)
EOF
chmod +x "assets/$PATH_REL"
echo "$LSHA  assets/$PATH_REL" | sha256sum -c -
