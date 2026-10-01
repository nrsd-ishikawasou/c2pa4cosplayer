#!/bin/bash
# ONNX ランタイムの共有ライブラリを公式リリースから取り、assets/manifest.json のハッシュで確かめて assets/runtime/<target>/ に置く。
# 使い方：tools/fetch_onnxruntime.sh [<target triple>]（省略時は rustc の host）
set -euo pipefail
cd "$(dirname "$0")/.."
TARGET="${1:-$(rustc -vV | sed -n 's/^host: //p')}"
read -r URL ASHA MEMBER PATH_REL LSHA < <(python3 - "$TARGET" <<'EOF'
import json, sys
m = json.load(open("assets/manifest.json", encoding="utf-8"))
for it in m["items"]:
    if it.get("kind") == "runtime" and it.get("target") == sys.argv[1]:
        print(it["source"], it["archive_sha256"], it["archive_member"], it["path"], it["sha256"])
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
