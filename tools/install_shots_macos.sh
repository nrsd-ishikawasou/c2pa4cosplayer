#!/bin/bash
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0

# README の「3. 入れ方」の macos-1.png・macos-2.png（手順書 02 の「入れ方の画像」。P-12 の段1設計 決め49）を、言語ごと
# （ja・en・zh-Hans）に撮る。GitHub の macOS の runner でだけ流す（画面を撮る許しと補助の許しが bash・osascript・runner に
# ある。actions/runner-images の configure-tccdb-macos.sh。全体の言語の設定と /Applications を変えるので手元では流さない）。
# macos-1 は隔離の印の付いた DMG を開いた Finder の窓、macos-2 は隔離の印の付いたアプリを開いて Gatekeeper の知らせを閉じた
# 後の「プライバシーとセキュリティ」の［このまま開く］のある所。どちらも OS の screencapture で窓だけを撮る（切り抜かない）。
# 窓とプロセスは番号（PID）で選ぶ（アプリの名は言語で変わるため）。
# 使い方：tools/install_shots_macos.sh <DMG> <出力の置き場>（<置き場>/<jp|en|cn>/install/macos-<n>.png に置く）
set -euo pipefail
if [ $# -ne 2 ]; then
  echo "使い方：tools/install_shots_macos.sh <DMG> <出力の置き場>" >&2
  exit 1
fi
if [ "${GITHUB_ACTIONS:-}" != true ] || [ "$(uname -s)" != Darwin ]; then
  echo "GitHub Actions の macOS の runner でだけ流す（全体の言語の設定と /Applications を変える）" >&2
  exit 2
fi
DMG="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
OUT=$2
APP_NAME=c2pa4cosplayer.app
W=$(mktemp -d)
cleanup() {
  osascript -e 'quit app id "com.apple.systempreferences"' >/dev/null 2>&1 || true
  for m in "$W"/mounted-*; do
    [ -e "$m" ] && hdiutil detach -quiet "$(cat "$m")" 2>/dev/null || true
  done
  rm -rf "/Applications/${APP_NAME}"
  defaults delete -g AppleLanguages 2>/dev/null || true
  defaults delete -g AppleLocale 2>/dev/null || true
  rm -rf "$W"
}
trap cleanup EXIT
fail() {
  echo "::error::install_shots_macos: $*"
  exit 1
}

# 窓の番号の手伝い：持ち主の PID が合う、画面の上の層0の一番前の窓の番号（窓の名は読まない）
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
swiftc -O -o "$W/winid" "$W/winid.swift"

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
    if "$W/winid" "$1" >"$W/id" 2>/dev/null; then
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

# 言語 置き場の名 ［このまま開く］の字 AppleLocale
shoot() {
  local lang=$1 dir=$2 label=$3 locale=$4 dest vol pid id m before
  dest=$OUT/$dir/install
  mkdir -p "$dest"
  osascript -e 'quit app id "com.apple.systempreferences"' >/dev/null 2>&1 || true
  defaults write -g AppleLanguages -array "$lang"
  defaults write -g AppleLocale "$locale"
  # 言語を読み直させる（Finder は launchd が起こし直し、知らせの役は次に要る時に起きる）
  killall Finder 2>/dev/null || true
  killall CoreServicesUIAgent 2>/dev/null || true
  sleep 3

  # macos-1：隔離の印の付いた DMG を開いた Finder の窓
  cp "$DMG" "$W/c2pa4cosplayer.dmg"
  quarantine "$W/c2pa4cosplayer.dmg"
  before=$(printf '%s\n' /Volumes/*)
  open "$W/c2pa4cosplayer.dmg"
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
  id=$(wait_window "$pid" 60) || fail "${lang}: DMG の Finder の窓が出ない"
  sleep 3
  id=$(wait_window "$pid" 5) || fail "${lang}: DMG の Finder の窓が消えた"
  screencapture -x -l"$id" "$dest/macos-1.png"

  # macos-2：隔離の印の付いたアプリを開き、Gatekeeper の知らせを閉じた後の「プライバシーとセキュリティ」
  rm -rf "/Applications/${APP_NAME}"
  ditto "$vol/${APP_NAME}" "/Applications/${APP_NAME}"
  quarantine "/Applications/${APP_NAME}"
  open "/Applications/${APP_NAME}" 2>/dev/null || true
  pid=$(wait_pid CoreServicesUIAgent 60) || fail "${lang}: Gatekeeper の知らせの役が起きない"
  wait_window "$pid" 60 >/dev/null || fail "${lang}: Gatekeeper の知らせが出ない"
  sleep 2
  # 既定のボタン（［完了］）を押して閉じる。補助の許しで System Events から押す
  osascript - "$pid" <<'EOF' || fail "${lang}: Gatekeeper の知らせを閉じられない"
on run argv
  set p to (item 1 of argv) as integer
  tell application "System Events"
    tell (first process whose unix id is p)
      set frontmost to true
      try
        click (value of attribute "AXDefaultButton" of window 1)
      on error
        key code 36
      end try
    end tell
  end tell
end run
EOF
  hdiutil detach -quiet "$vol" || true
  rm -f "$W/mounted-${lang}"
  open "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension"
  pid=$(wait_pid "System Settings" 60) || fail "${lang}: System Settings が起きない"
  wait_window "$pid" 60 >/dev/null || fail "${lang}: System Settings の窓が出ない"
  # ［このまま開く］のボタンを探し、見える所へ送る（ボタンは Gatekeeper が止めた後に出る）
  osascript - "$pid" "$label" <<'EOF' || fail "${lang}: ［${label}］のボタンが見つからない"
on run argv
  set p to (item 1 of argv) as integer
  set want to item 2 of argv
  tell application "System Events"
    tell (first process whose unix id is p)
      repeat 30 times
        try
          set b to first button of (entire contents of window 1) whose name is want
          try
            perform action "AXScrollToVisible" of b
          end try
          return
        end try
        delay 2
      end repeat
    end tell
  end tell
  error "not found"
end run
EOF
  sleep 2
  id=$(wait_window "$pid" 10) || fail "${lang}: System Settings の窓が消えた"
  screencapture -x -l"$id" "$dest/macos-2.png"
  osascript -e 'quit app id "com.apple.systempreferences"' >/dev/null 2>&1 || true
  rm -rf "/Applications/${APP_NAME}"
  for m in "$dest"/macos-1.png "$dest"/macos-2.png; do
    [ -s "$m" ] || fail "${lang}: 写しが空：$m"
  done
  # 撮れた物の大きさ（画素とバイト）を注記に出す（注記は認証なしで読め、成果物を取る前に撮れたかが分かる）
  echo "::notice title=入れ方の画像（${lang}）::$(describe "$dest/macos-1.png")、$(describe "$dest/macos-2.png")"
}

# 画像の名・画素の幅×高さ・バイト（sips は macOS の道具）
describe() {
  local w h
  w=$(sips -g pixelWidth "$1" | awk '/pixelWidth/{print $2}')
  h=$(sips -g pixelHeight "$1" | awk '/pixelHeight/{print $2}')
  echo "$(basename "$1") ${w}x${h} $(stat -f '%z' "$1")B"
}

shoot ja jp "このまま開く" ja_JP
shoot en en "Open Anyway" en_US
shoot zh-Hans cn "仍要打开" zh_CN
