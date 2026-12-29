#!/bin/bash
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0

# README の「3. 入れ方」の macos-1.png・macos-2.png（手順書 02 の「入れ方の画像」。P-12 の段1設計 決め49）を、言語ごと
# （ja・en・zh-Hans）に撮る。GitHub の macOS の runner でだけ流す（画面を撮る許し・補助の許し・System Events を操る許しが
# bash・osascript・runner の agent にある。actions/runner-images の configure-tccdb-macos.sh。全体の言語の設定と
# /Applications を変えるので手元では流さない）。
# macos-1 は隔離の印の付いた DMG を開いた Finder の窓、macos-2 は隔離の印の付いたアプリを開いて Gatekeeper の知らせを閉じた
# 後の「プライバシーとセキュリティ」の［このまま開く］のある所。どちらも OS の screencapture で窓だけを撮る（切り抜かない）。
# 窓とプロセスは番号（PID）で選び（アプリの名は言語で変わるため）、ボタンは補助の API（AX）で押す・探す。どの外の命令にも
# 上限の秒を置き、越えたら止まった段の名を注記に出して止める（前の回はどこかで待ち続け、job の時間切れで消えた）。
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
OPENPID=""
cleanup() {
  [ -n "$OPENPID" ] && kill "$OPENPID" 2>/dev/null || true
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
# 命令を上限の秒まで流す（越えたら SIGALRM で止まり 142。macOS に GNU timeout は無いので perl の alarm と exec）
run_for() {
  perl -e 'alarm shift @ARGV; exec @ARGV or die "exec: $!\n"' "$@"
}

# 画面の手伝い（Swift）：winid <pid> は持ち主の PID が合う画面の上の層0の一番前の窓の番号（窓の名は読まない）、
# press-default <pid> はその工程の窓の既定のボタンを押す、find <pid> <字> は字が合うボタンを探して見える所へ送る
cat >"$W/macui.swift" <<'EOF'
import ApplicationServices
import CoreGraphics
import Foundation

func attr(_ e: AXUIElement, _ name: String) -> CFTypeRef? {
  var v: CFTypeRef?
  return AXUIElementCopyAttributeValue(e, name as CFString, &v) == .success ? v : nil
}
func elements(_ v: CFTypeRef?) -> [AXUIElement] { (v as? [AXUIElement]) ?? [] }
func text(_ e: AXUIElement, _ name: String) -> String? { attr(e, name) as? String }

let a = CommandLine.arguments
guard a.count >= 3, let pid = Int32(a[2]) else { exit(2) }
switch a[1] {
case "owners":
  // 画面の上の層0の窓の持ち主の名の並び（止まった時の注記の事実。pid は使わない）
  let list = (CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID)
    as? [[String: Any]]) ?? []
  let names = list.filter { ($0[kCGWindowLayer as String] as? Int) == 0 }
    .compactMap { $0[kCGWindowOwnerName as String] as? String }
  print(names.joined(separator: ","))
  exit(0)
case "winid":
  let opts: CGWindowListOption = [.optionOnScreenOnly, .excludeDesktopElements]
  let list = (CGWindowListCopyWindowInfo(opts, kCGNullWindowID) as? [[String: Any]]) ?? []
  for w in list {
    guard (w[kCGWindowOwnerPID as String] as? Int) == Int(pid),
          (w[kCGWindowLayer as String] as? Int) == 0,
          let n = w[kCGWindowNumber as String] as? Int else { continue }
    print(n)
    exit(0)
  }
  exit(1)
case "press-default":
  let app = AXUIElementCreateApplication(pid)
  for w in elements(attr(app, kAXWindowsAttribute)) {
    if let b = attr(w, kAXDefaultButtonAttribute) {
      let button = b as! AXUIElement
      exit(AXUIElementPerformAction(button, kAXPressAction as CFString) == .success ? 0 : 1)
    }
  }
  exit(1)
case "find":
  guard a.count >= 4 else { exit(2) }
  let want = a[3]
  let app = AXUIElementCreateApplication(pid)
  var stack = elements(attr(app, kAXWindowsAttribute)).map { ($0, 0) }
  var seen = 0
  while let top = stack.popLast(), seen < 50000 {
    let (e, depth) = top
    seen += 1
    if text(e, kAXRoleAttribute) == kAXButtonRole,
       text(e, kAXTitleAttribute) == want || text(e, kAXDescriptionAttribute) == want {
      _ = AXUIElementPerformAction(e, "AXScrollToVisible" as CFString)
      exit(0)
    }
    if depth < 60 {
      stack.append(contentsOf: elements(attr(e, kAXChildrenAttribute)).map { ($0, depth + 1) })
    }
  }
  exit(1)
default:
  exit(2)
}
EOF
# 組めない時は swiftc の誤りの頭を注記に入れる（記録は認証が無いと読めない）
run_for 300 swiftc -O -o "$W/macui" "$W/macui.swift" 2>"$W/swiftc.log" \
  || fail "画面の手伝いを組めない：$(head -c 1500 "$W/swiftc.log" | tr '\n' ' ')"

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
    if run_for 10 "$W/macui" winid "$1" >"$W/id" 2>/dev/null; then
      cat "$W/id"
      return 0
    fi
    sleep 1
  done
  return 1
}
# 窓だけを撮る（上限30秒）
capture() {
  run_for 30 screencapture -x -l"$1" "$2" || fail "${lang}: ${2##*/} を撮れない（screencapture）"
}
quarantine() {
  xattr -w com.apple.quarantine "0083;$(printf %x "$(date +%s)");Safari;$(uuidgen)" "$1"
}
# Gatekeeper を既定（入）にする。runner で切ってあれば、利用者の Mac の既定と画面が違い、隔離の印の付いたアプリが知らせ
# なしに開く（手順書 02 の「入れ方の画像」の 1「既定のまま」）
ensure_gatekeeper() {
  if ! spctl --status 2>/dev/null | grep -q "assessments enabled"; then
    sudo -n spctl --global-enable 2>/dev/null || sudo -n spctl --master-enable 2>/dev/null || true
  fi
  spctl --status 2>/dev/null | grep -q "assessments enabled" \
    || fail "Gatekeeper を既定（入）にできない：$(spctl --status 2>&1 | head -n 1)"
}
# Gatekeeper の知らせが出ない時の事実（状態、アプリの照らし、隔離の印、アプリが起きたか、画面の窓の持ち主）
alert_facts() {
  local assess q running owners
  assess=$(spctl -a -t exec -vv "/Applications/${APP_NAME}" 2>&1 | tr '\n' ' ' | head -c 300)
  q=$(xattr -p com.apple.quarantine "/Applications/${APP_NAME}" 2>&1 | head -c 120)
  running=no
  pgrep -x c2pa4cosplayer >/dev/null 2>&1 && running=yes
  owners=$(run_for 10 "$W/macui" owners 0 2>/dev/null | head -c 400)
  # SIP と起動の引数（VM で AMFI の照らしを緩めると Gatekeeper が止めない）
  echo "spctl: $(spctl --status 2>&1 | head -n 1)、照らし: ${assess}、隔離の印: ${q}、アプリが起きた: ${running}、窓: ${owners}、$(csrutil status 2>&1 | head -n 1 | head -c 120)、boot-args: $(nvram boot-args 2>&1 | head -c 200)"
}
# 画像の名・画素の幅×高さ・バイト（sips は macOS の道具）
describe() {
  local w h
  w=$(sips -g pixelWidth "$1" | awk '/pixelWidth/{print $2}')
  h=$(sips -g pixelHeight "$1" | awk '/pixelHeight/{print $2}')
  echo "$(basename "$1") ${w}x${h} $(stat -f '%z' "$1")B"
}

# 全体の言語の設定を置き、Finder・知らせの役・System Settings に読み直させる（言語 AppleLocale）
set_lang() {
  lang=$1
  osascript -e 'quit app id "com.apple.systempreferences"' >/dev/null 2>&1 || true
  defaults write -g AppleLanguages -array "$1"
  defaults write -g AppleLocale "$2"
  # Finder は launchd が起こし直し、知らせの役は次に要る時に起きる
  killall Finder 2>/dev/null || true
  killall CoreServicesUIAgent 2>/dev/null || true
  sleep 3
}

# macos-1：隔離の印の付いた DMG を開いた Finder の窓（言語 置き場の名 AppleLocale）。初めの1度はアプリの写しを取っておく
shoot_dmg() {
  local dest vol pid id m before i
  set_lang "$1" "$3"
  dest=$OUT/$2/install
  mkdir -p "$dest"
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
  capture "$id" "$dest/macos-1.png"
  [ -d "$W/app/${APP_NAME}" ] || { mkdir -p "$W/app" && ditto "$vol/${APP_NAME}" "$W/app/${APP_NAME}"; }
  run_for 60 hdiutil detach -quiet "$vol" || true
  rm -f "$W/mounted-${lang}"
  [ -s "$dest/macos-1.png" ] || fail "${lang}: 写しが空：macos-1.png"
  # 撮れた物の大きさ（画素とバイト）と OS の版を注記に出す（注記は認証なしで読め、成果物を取る前に撮れたかが分かる。版は
  # 手順書 02 の「正式に出た版の OS」の記録）
  echo "::notice title=入れ方の画像（${lang}・DMG）::macOS $(sw_vers -productVersion)（$(sw_vers -buildVersion)）：$(describe "$dest/macos-1.png")"
}

# macos-2：隔離の印の付いたアプリを開き、Gatekeeper の知らせを閉じた後の「プライバシーとセキュリティ」（言語 置き場の名
# ［このまま開く］の字 AppleLocale）。開くのは Finder から（利用者がダブルクリックした時と同じ道）。開く操作は知らせが
# 閉じられるまで返らない事があるので、裏で流す。runner では Gatekeeper が止めずにアプリが起きた（5・6度目の回の注記の
# 事実：照らしは rejected、隔離の印あり。agent からの open でも Finder からでも）ので、出なければ事実を出して止める
shoot_settings() {
  local label=$3 dest pid id i
  set_lang "$1" "$4"
  dest=$OUT/$2/install
  pkill -x c2pa4cosplayer 2>/dev/null || true
  rm -rf "/Applications/${APP_NAME}"
  ditto "$W/app/${APP_NAME}" "/Applications/${APP_NAME}"
  quarantine "/Applications/${APP_NAME}"
  osascript -e "tell application \"Finder\" to open (POSIX file \"/Applications/${APP_NAME}\" as alias)" >/dev/null 2>&1 &
  OPENPID=$!
  pid=$(wait_pid CoreServicesUIAgent 60) || fail "${lang}: Gatekeeper の知らせの役が起きない（$(alert_facts)）"
  wait_window "$pid" 60 >/dev/null || fail "${lang}: Gatekeeper の知らせが出ない（$(alert_facts)）"
  sleep 2
  # 既定のボタン（［完了］）を補助の API で押して閉じる
  for ((i = 0; i < 10; i++)); do
    run_for 20 "$W/macui" press-default "$pid" && break
    sleep 2
  done
  [ "$i" -lt 10 ] || fail "${lang}: Gatekeeper の知らせの既定のボタンを押せない"
  kill "$OPENPID" 2>/dev/null || true
  OPENPID=""
  run_for 60 open "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension" \
    || fail "${lang}: 「プライバシーとセキュリティ」を開けない（open）"
  pid=$(wait_pid "System Settings" 60) || fail "${lang}: System Settings が起きない"
  wait_window "$pid" 60 >/dev/null || fail "${lang}: System Settings の窓が出ない"
  # ［このまま開く］のボタンを探し、見える所へ送る（ボタンは Gatekeeper が止めた後に出る）
  for ((i = 0; i < 30; i++)); do
    run_for 30 "$W/macui" find "$pid" "$label" && break
    sleep 2
  done
  [ "$i" -lt 30 ] || fail "${lang}: ［${label}］のボタンが見つからない"
  sleep 2
  id=$(wait_window "$pid" 10) || fail "${lang}: System Settings の窓が消えた"
  capture "$id" "$dest/macos-2.png"
  osascript -e 'quit app id "com.apple.systempreferences"' >/dev/null 2>&1 || true
  pkill -x c2pa4cosplayer 2>/dev/null || true
  rm -rf "/Applications/${APP_NAME}"
  [ -s "$dest/macos-2.png" ] || fail "${lang}: 写しが空：macos-2.png"
  echo "::notice title=入れ方の画像（${lang}・設定）::$(describe "$dest/macos-2.png")"
}

lang=
ensure_gatekeeper
# DMG の窓（macos-1）を3言語で先に撮る（Gatekeeper に依らない）。その後に「プライバシーとセキュリティ」（macos-2）
shoot_dmg ja jp ja_JP
shoot_dmg en en en_US
shoot_dmg zh-Hans cn zh_CN
shoot_settings ja jp "このまま開く" ja_JP
shoot_settings en en "Open Anyway" en_US
shoot_settings zh-Hans cn "仍要打开" zh_CN
