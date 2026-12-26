#!/bin/bash
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0

# 四半期の追従（第7章 2.2、第12章 8、第11章 5.4）の機械でできる部分をまとめて回す。結果は読んで runbooks/07 の段へ。
# 使い方：tools/quarterly.sh [<公開リポジトリの写し>]（省略時はこのリポジトリ）
set -uo pipefail
ROOT="${1:-$(cd "$(dirname "$0")/.." && pwd)}"
# 段は落ちても続ける形（set -e なし）なので、写しの場所に入れなければここで止める（今いる場所を確かめない。P-12 の段1設計 決め42）
cd "$ROOT" || { echo "写しの場所に入れない：$ROOT" >&2; exit 1; }
echo "== 1. 窓口と出典の URL（第7章 2.2）"
python3 tools/check_windows.py --platforms reference/src/platforms.yaml || true
echo "== 2. IANA の RDAP の一覧の差分（第8章 3.4。--accept で原稿に置く）"
nrsd-operator iana || true
echo "== 3. 部品の更新（第11章 5.4。月1回。cargo-outdated と npm outdated が要る）"
( cd dev/src && cargo outdated --root-deps-only 2>/dev/null ) || echo "cargo outdated が無い（cargo install cargo-outdated）"
( cd ui && npm outdated ) || true
( cd extension && npm outdated ) || true
echo "== 4. 暗号の部品（第9章 6.3 の①）"
python3 tools/crypto_components.py || true
echo "== 5. 手で行う物：総務省の指定の追加（報道資料）、法務調査の出典の改正（第12章 8）、各国の祝日の翌年分（第7章 6.3）、投稿先・販売の場の規約の改定（L-17・L-18）"
