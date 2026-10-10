#!/bin/bash
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0

# 香港のミラーへ写し、取り直して SHA-256 を照らす（第8章 3.6「写し方」、第9章 6.1 の6）。
# 使い方：tools/mirror_sync.sh <release|update|reference|tuf> <元のフォルダー>
#   release   配布物・.sig・SBOM・LGPL のソースの包み（site/ の外の dist/<版>/ を release/<版>/ へ）
#   update    ミラー用の更新の案内（site/update/mirror/ を update/ へ）
#   reference 参照情報の包み（site/reference/ を reference/ へ。全版を置く）
#   tuf       TUF のメタデータ（site/tuf/ を tuf/ へ。CI の tuf-online が呼ぶ。接頭辞だけ書ける鍵）
# 環境：OSS_BUCKET（bucket の名前）、OSS_ENDPOINT（例 oss-cn-hongkong.aliyuncs.com）、認証は ossutil の設定ファイル（-e/-i/-k は書かない）。
#       MIRROR_DRY_RUN=<フォルダー> なら、そのフォルダーを bucket の代わりに使う（試験）。
set -euo pipefail
KIND="${1:?kind}"; SRC="${2:?src}"
case "$KIND" in
  release) PREFIX="release/$(basename "$SRC")" ;;
  update) PREFIX="update" ;;
  reference) PREFIX="reference" ;;
  tuf) PREFIX="tuf" ;;
  *) echo "kind は release|update|reference|tuf" >&2; exit 2 ;;
esac
[ -d "$SRC" ] || { echo "no such dir: $SRC" >&2; exit 2; }

TMP="$(mktemp -d)"; trap 'rm -rf "$TMP"' EXIT
if [ -n "${MIRROR_DRY_RUN:-}" ]; then
  mkdir -p "$MIRROR_DRY_RUN/$PREFIX"
  cp -r "$SRC"/. "$MIRROR_DRY_RUN/$PREFIX/"
  mkdir -p "$TMP/back"
  cp -r "$MIRROR_DRY_RUN/$PREFIX"/. "$TMP/back/"
else
  : "${OSS_BUCKET:?OSS_BUCKET}"
  # -u：新しい物だけ、-f：確認なし。古い版の配布物の削除は手順書（runbooks/03）の段で行う。
  ossutil cp -r -u -f "$SRC/" "oss://$OSS_BUCKET/$PREFIX/"
  mkdir -p "$TMP/back"
  ossutil cp -r -f "oss://$OSS_BUCKET/$PREFIX/" "$TMP/back/"
fi
# 取り直した物を元と照らす（第8章 3.6「写した後、ミラーから取り直して SHA-256 を GitHub のものと照らす」）
( cd "$SRC" && find . -type f -print0 | sort -z | xargs -0 sha256sum ) > "$TMP/src.sums"
( cd "$TMP/back" && sha256sum -c --quiet "$TMP/src.sums" )
echo "mirror ok: $PREFIX ($(wc -l < "$TMP/src.sums") files)"
