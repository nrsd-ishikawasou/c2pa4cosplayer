#!/bin/bash
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0

# `cargo tauri build --runner <this>`：cargo の代わりに `cargo auditable` を通し、実行物に依存の一覧を埋め込む（DD-11-12。第11章 6）。
# Tauri の CLI は <runner> build … と呼ぶ。
set -euo pipefail
exec cargo auditable "$@"
