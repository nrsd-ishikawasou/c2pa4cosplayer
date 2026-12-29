#!/bin/bash
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0

# README の「3. 入れ方」の macos-1.png（隔離の印の付いた DMG を開いた Finder の窓。手順書 02 の「入れ方の画像」。P-12 の
# 段1設計 決め49・50）を、言語ごと（ja・en・zh-Hans）に OS の screencapture で窓だけ撮る（切り抜かない）。GitHub の
# macOS の runner でだけ流す（画面を撮る許しが bash・runner の agent にある。actions/runner-images の
# configure-tccdb-macos.sh。全体の言語の設定を変えるので手元では流さない）。窓とプロセスは番号（PID）で選ぶ（アプリの名は
# 言語で変わるため）。どの外の命令にも上限の秒を置き、越えたら止まった段の名を注記に出して止める。
# macos-2（Gatekeeper が止めた後の「プライバシーとセキュリティ」の［このまま開く］）は runner では撮れない：runner は
# SIP が切れ、隔離の印の付いた拒まれるアプリが知らせなしに起きる（install-shots の5〜7度目の回の事実。決め50）。macos-2 は
# 本物の Mac で撮る（手順書 02）。
# 使い方：tools/install_shots_macos.sh <DMG> <出力の置き場>（<置き場>/<jp|en|cn>/install/macos-1.png に置く）
set -euo pipefail
if [ $# -ne 2 ]; then
  echo "使い方：tools/install_shots_macos.sh <DMG> <出力の置き場>" >&2
  exit 1
fi
if [ "${GITHUB_ACTIONS:-}" != true ] || [ "$(uname -s)" != Darwin ]; then
  echo "GitHub Actions の macOS の runner でだけ流す（全体の言語の設定を変える）" >&2
  exit 2
fi
DMG="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
OUT=$2
APP_NAME=c2pa4cosplayer.app
W=$(mktemp -d)
cleanup() {
  for m in "$W"/mounted-*; do
    [ -e "$m" ] && hdiutil detach -quiet "$(cat "$m")" 2>/dev/null || true
  done
  defaults delete -g AppleLanguages 2>/dev/null || true
  defaults delete -g AppleLocale 2>/dev/null || true
  rm -rf "$W"
}
trap cleanup EXIT
fail() {
  echo "::error::install_shots_macos: $*"
  exit 1
}
# 命令を上限の秒まで流す（越えたら SIGALRM で止まり 142。macOS に GNU timeout は無いので perl の alarm と exec）
run_for() {
  perl -e 'alarm shift @ARGV; exec @ARGV or die "exec: $!\n"' "$@"
}

# 窓の番号の手伝い（Swift）：持ち主の PID が合う、画面の上の層0の一番前の窓の番号（窓の名は読まない）
cat >"$W/winid.swift" <<'EOF'
import CoreGraphics
import Foundation
let pid = Int(CommandLine.arguments[1]) ?? -1
let opts: CGWindowListOption = [.optionOnScreenOnly, .excludeDesktopElements]
let list = (CGWindowListCopyWindowInfo(opts, kCGNullWindowID) as? [[String: Any]]) ?? []
for w in list {
  guard (w[kCGWindowOwnerPID as String] as? Int) == pid,
        (w[kCGWindowLayer as String] as? Int) == 0,
        let n = w[kCGWindowNumber as String] as? Int else { continue }
  print(n)
  exit(0)
}
exit(1)
EOF
# 組めない時は swiftc の誤りの頭を注記に入れる（記録は認証が無いと読めない）
run_for 300 swiftc -O -o "$W/winid" "$W/winid.swift" 2>"$W/swiftc.log" \
  || fail "窓の番号の手伝いを組めない：$(head -c 1500 "$W/swiftc.log" | tr '\n' ' ')"

# 名の工程の PID（実行の名は言語で変わらない）を上限の秒まで待つ
wait_pid() {
  local i
  for ((i = 0; i < $2; i++)); do
    if pgrep -x "$1" >"$W/pid" 2>/dev/null; then
      head -n 1 "$W/pid"
      return 0
    fi
    sleep 1
  done
  return 1
}
# その PID の窓の番号を上限の秒まで待つ
wait_window() {
  local i
  for ((i = 0; i < $2; i++)); do
    if run_for 10 "$W/winid" "$1" >"$W/id" 2>/dev/null; then
      cat "$W/id"
      return 0
    fi
    sleep 1
  done
  return 1
}
quarantine() {
  xattr -w com.apple.quarantine "0083;$(printf %x "$(date +%s)");Safari;$(uuidgen)" "$1"
}
# 画像の名・画素の幅×高さ・バイト（sips は macOS の道具）
describe() {
  local w h
  w=$(sips -g pixelWidth "$1" | awk '/pixelWidth/{print $2}')
  h=$(sips -g pixelHeight "$1" | awk '/pixelHeight/{print $2}')
  echo "$(basename "$1") ${w}x${h} $(stat -f '%z' "$1")B"
}

# macos-1：言語の設定を置き、隔離の印の付いた DMG を開いた Finder の窓を撮る（言語 置き場の名 AppleLocale）
shoot_dmg() {
  local lang=$1 dest vol pid id m before i
  dest=$OUT/$2/install
  mkdir -p "$dest"
  defaults write -g AppleLanguages -array "$1"
  defaults write -g AppleLocale "$3"
  # Finder に言語を読み直させる（launchd が起こし直す）
  killall Finder 2>/dev/null || true
  sleep 3
  cp "$DMG" "$W/c2pa4cosplayer.dmg"
  quarantine "$W/c2pa4cosplayer.dmg"
  before=$(printf '%s\n' /Volumes/*)
  run_for 60 open "$W/c2pa4cosplayer.dmg" || fail "${lang}: DMG を開けない（open）"
  vol=
  for ((i = 0; i < 90; i++)); do
    for m in /Volumes/*; do
      if ! grep -qxF "$m" <<<"$before" && [ -d "$m/${APP_NAME}" ]; then vol=$m; fi
    done
    [ -n "$vol" ] && break
    sleep 1
  done
  [ -n "$vol" ] || fail "${lang}: DMG が付かない"
  echo "$vol" >"$W/mounted-${lang}"
  pid=$(wait_pid Finder 30) || fail "${lang}: Finder が起きない"
  wait_window "$pid" 60 >/dev/null || fail "${lang}: DMG の Finder の窓が出ない"
  sleep 3
  id=$(wait_window "$pid" 5) || fail "${lang}: DMG の Finder の窓が消えた"
  run_for 30 screencapture -x -l"$id" "$dest/macos-1.png" || fail "${lang}: macos-1.png を撮れない（screencapture）"
  run_for 60 hdiutil detach -quiet "$vol" || true
  rm -f "$W/mounted-${lang}"
  [ -s "$dest/macos-1.png" ] || fail "${lang}: 写しが空：macos-1.png"
  # 撮れた物の大きさ（画素とバイト）と OS の版を注記に出す（注記は認証なしで読め、成果物を取る前に撮れたかが分かる。版は
  # 手順書 02 の「正式に出た版の OS」の記録）
  echo "::notice title=入れ方の画像（${lang}）::macOS $(sw_vers -productVersion)（$(sw_vers -buildVersion)）：$(describe "$dest/macos-1.png")"
}

shoot_dmg ja jp ja_JP
shoot_dmg en en en_US
shoot_dmg zh-Hans cn zh_CN
