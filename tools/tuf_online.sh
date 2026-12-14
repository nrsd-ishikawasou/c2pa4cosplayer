#!/bin/bash
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0

# CI の `tuf-online` 環境が呼ぶ：snapshot・timestamp を署名し直し（第9章 4.3）、site/tuf/ を公開ページとミラーへ（第8章 3.6、第11章 8.3）。
# 使い方：tools/tuf_online.sh <公開リポジトリの写し>
# 環境：NRSD_ONLINE_KEY_PASSWORD（online の鍵の合言葉。CI の secret）、OSS_BUCKET・ossutil の設定（tuf/ の接頭辞だけ書ける鍵）。
#       公開ページへの配置は CI の後段（P-10）が site/ を置く。
set -euo pipefail
CLONE="${1:?clone}"
args=(config --clone "$CLONE")
# CI の機械には online の鍵のファイルが無いので、環境 tuf-online の秘密（鍵のファイルの base64）から一時のフォルダーに戻し、
# そこを設定の置き場にして渡す（運営者の PC の設定には触れない。P-12 の段1設計 決め13）。秘密が無ければ今の設定の鍵を使う
if [ -n "${NRSD_ONLINE_KEY_B64:-}" ]; then
  H="$(mktemp -d)"
  trap 'rm -rf "$H"' EXIT
  export NRSD_OPERATOR_HOME="$H"
  printf '%s' "$NRSD_ONLINE_KEY_B64" | base64 --decode > "$H/online.key"
  args+=(--online-key "$H/online.key")
fi
nrsd-operator --password-env NRSD_ONLINE_KEY_PASSWORD "${args[@]}" >/dev/null
nrsd-operator --password-env NRSD_ONLINE_KEY_PASSWORD tuf-online
"$(dirname "$0")/mirror_sync.sh" tuf "$CLONE/site/tuf"
echo "tuf-online ok"
