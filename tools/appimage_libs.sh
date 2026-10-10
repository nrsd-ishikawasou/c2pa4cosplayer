#!/bin/bash
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0

# AppImage に同梱した共有の部品（.so）の一覧を印字する（第9章 6.2、第11章 5.1 の例外。LGPL の表記と対応するソースのため）。
# 使い方：tools/appimage_libs.sh <x.AppImage>   → 1行1つ、ファイル名（例 libwebkit2gtk-4.1.so.0）
set -euo pipefail
APP="${1:?AppImage}"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
cp "$APP" "$WORK/app.AppImage"; chmod +x "$WORK/app.AppImage"
( cd "$WORK" && ./app.AppImage --appimage-extract >/dev/null 2>&1 )
find "$WORK/squashfs-root/usr/lib" -name '*.so*' -type f -printf '%f\n' | sort -u
