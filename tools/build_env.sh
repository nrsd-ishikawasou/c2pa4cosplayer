#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0

# ビルドの環境の記録（第9章 3.2 の再現可能ビルドの「ビルドの環境を記録」。P-9 の段1設計 決め43）。release の build の段で
# 配布物と一緒に `dist/<版>/build-env-<OS>.txt` に書き、SHA256SUMS に入る。第三者が同じ環境を作って照らすため（Debian の
# .buildinfo と同じ考え）：commit、SOURCE_DATE_EPOCH・RUSTFLAGS、道具の版、OS。Linux は容器で dist-upgrade してから組むので
# （P-10 の段1設計 決め91）、入っている包みの名と版の全部（同梱する共有の部品の版を決める）。
# 使い方：tools/build_env.sh > dist/<版>/build-env-<OS>.txt
set -u

section() { printf '\n## %s\n' "$1"; }
# 在る命令だけを流す（無い時は「無い」と書く。記録は止めない）
try() {
  if command -v "$1" >/dev/null 2>&1; then "$@" 2>&1; else echo "($1: not found)"; fi
}

echo "# build environment (c2pa4cosplayer)"
echo "commit: ${GITHUB_SHA:-$(git rev-parse HEAD 2>/dev/null || echo unknown)}"
echo "ref: ${GITHUB_REF_NAME:-}"
echo "SOURCE_DATE_EPOCH: ${SOURCE_DATE_EPOCH:-}"
echo "RUSTFLAGS: ${RUSTFLAGS:-}"
echo "runner image: ${ImageOS:-} ${ImageVersion:-}"

section "tools"
# rustc・cargo は組む所（dev/src。rust-toolchain.toml が版を決める）で問う
( cd "$(dirname "$0")/../dev/src" 2>/dev/null || true; try rustc -vV; try cargo -V )
try node -v
echo "npm $(try npm -v)"
try cargo tauri --version
try cargo auditable --version
try cargo cyclonedx --version
try python3 --version

section "os"
case "$(uname -s)" in
  Linux)
    cat /etc/os-release 2>/dev/null
    uname -r
    if command -v dpkg-query >/dev/null 2>&1; then
      section "dpkg (installed packages)"
      dpkg-query -W -f='${binary:Package} ${Version}\n' | LC_ALL=C sort
    fi
    ;;
  Darwin)
    try sw_vers
    try xcodebuild -version
    echo "sdk: $(try xcrun --show-sdk-version)"
    uname -r
    ;;
  MINGW* | MSYS* | CYGWIN*)
    try cmd //c ver
    echo "uname: $(uname -a)"
    ;;
  *)
    uname -a
    ;;
esac
