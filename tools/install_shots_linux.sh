#!/bin/bash
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0

# README の「3. 入れ方」の linux-1.png（手順書 02 の「入れ方の画像」。P-12 の段1設計 決め47）を撮る。
# Ubuntu の既定の端末（Ptyxis）を、Xvfb の別の画面・dbus-run-session の別の席・空の設定の置き場で開き、README の命令を
# 打って窓だけを撮る。机の画面と利用者の設定に触れない。題とプロンプトは見本の利用者（利用者の名・機械の名を写さない）。
# 端末の窓には訳された字が無いので、1枚を3言語の docs/<lang>/install/linux-1.png に置く。
# 使い方：tools/install_shots_linux.sh <出力の png>
set -euo pipefail
if [ $# -ne 1 ]; then
  echo "使い方：tools/install_shots_linux.sh <出力の png>" >&2
  exit 1
fi
OUT=$(realpath -m "$1")
for t in Xvfb ptyxis xdotool xwininfo import dbus-run-session; do
  if ! command -v "$t" >/dev/null 2>&1; then
    echo "道具が無い：${t}（Ubuntu の包み：xvfb、ptyxis、xdotool、x11-utils、imagemagick、dbus）" >&2
    exit 1
  fi
done
# GTK は WAYLAND_DISPLAY を DISPLAY より先に使うので外す（机の画面に窓を出さない）
unset WAYLAND_DISPLAY
export GDK_BACKEND=x11
W=$(mktemp -d)
XPID=""
cleanup() {
  if [ -n "$XPID" ]; then
    kill -TERM "$XPID" 2>/dev/null || true
    wait "$XPID" 2>/dev/null || true
  fi
  rm -rf "$W"
}
trap cleanup EXIT
mkdir -p "$W/home" "$W/config" "$W/data" "$W/cache"
# 見本の利用者のプロンプトと題（Ubuntu の既定の題の形 <名>@<機械>: <場所>）
cat >"$W/home/.bashrc" <<'EOF'
PS1='$ '
PROMPT_COMMAND='printf "\033]0;%s\007" "user@ubuntu: ~"'
EOF
printf '. ~/.bashrc\n' >"$W/home/.bash_profile"
# README の命令が当たる配布物の名（中身は要らない。命令は glob で打つので名は写らない）
: >"$W/home/c2pa4cosplayer_2027.1.1_amd64.AppImage"
n=90
while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done
Xvfb ":$n" -screen 0 1280x800x24 -noreset -nolisten tcp >"$W/xvfb.log" 2>&1 &
XPID=$!
for _ in $(seq 1 50); do
  [ -e "/tmp/.X11-unix/X$n" ] && break
  sleep 0.1
done
export DISPLAY=":$n"
env HOME="$W/home" XDG_CONFIG_HOME="$W/config" XDG_DATA_HOME="$W/data" XDG_CACHE_HOME="$W/cache" \
  SHELL=/bin/bash LANG=C.UTF-8 OUT="$OUT" \
  dbus-run-session -- bash -c '
    set -u
    ptyxis --new-window --working-directory="$HOME" >"$HOME/../ptyxis.log" 2>&1 &
    id=""
    for _ in $(seq 1 100); do
      id=$(xdotool search --onlyvisible --class ptyxis 2>/dev/null | head -n 1 || true)
      [ -n "$id" ] && break
      sleep 0.2
    done
    if [ -z "$id" ]; then
      echo "Ptyxis の窓が出ない（$HOME/../ptyxis.log）" >&2
      exit 1
    fi
    sleep 3
    xdotool windowfocus --sync "$id"
    xdotool type --delay 40 "chmod +x c2pa4cosplayer*.AppImage"
    xdotool key Return
    sleep 0.8
    xdotool type --delay 40 "./c2pa4cosplayer*.AppImage"
    sleep 1.5
    import -window "$id" "$OUT"
    echo "linux-1: $OUT ($(xwininfo -id "$id" | grep -E "Width|Height" | tr -s " " | tr "\n" " "))"
    pkill -TERM -P $$ 2>/dev/null || true
  '
