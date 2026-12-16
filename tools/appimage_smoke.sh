#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
#
# T-L5-03 の 24.04（P-10 の段1設計 決め88）：組んだ AppImage を FUSE で付ける本物の道で起こし、主の窓の画面の読み終わりの
# 記録（`main page loaded`。app-client の段1設計 決め146）を待つ。家と XDG の場所は一時の場所に切り離す。
# 読み終えたら、起こしてからの秒と、記録の elapsed_ms（殻の setup の始めから）を注記に出す（第1章 14.1 の起動の目安の記録。
# 10秒を超えれば警告。目安なので落とさない。P-10 の段1設計 決め93）。
# 使い方：tools/appimage_smoke.sh <AppImage>
#   APPIMAGE_SMOKE_RUNNER  起こす前に付ける命令（既定は dbus-run-session と xvfb-run。試験は空にして直に起こす）
#   APPIMAGE_SMOKE_TIMEOUT 待つ秒（既定 120）
set -u
app=${1:?AppImage を渡す}
timeout=${APPIMAGE_SMOKE_TIMEOUT:-120}
# 既定の値は引用符ごと値に残す（`${VAR-…}` の既定の語は引用符が外れ、server の引数が分かれて xvfb-run が「0」を起こした。
# f5dba5e5 の回。P-10 の段1設計 決め94）
if [ -n "${APPIMAGE_SMOKE_RUNNER+set}" ]; then
  runner=$APPIMAGE_SMOKE_RUNNER
else
  runner='dbus-run-session -- xvfb-run -a -s "-screen 0 1400x900x24"'
fi
home=$(mktemp -d)
out="$home/out.log"
export HOME="$home" XDG_DATA_HOME="$home/.local/share" XDG_CONFIG_HOME="$home/.config" XDG_CACHE_HOME="$home/.cache" XDG_STATE_HOME="$home/.local/state"
logs="$XDG_DATA_HOME/jp.nrsd.c2pa4cosplayer/logs"
# 成果物は実行の許しを保たない（actions/upload-artifact の Permission Loss）
chmod +x "$app"
start=$(date +%s%N)
# setsid を後ろの仕事そのものにし（$! が新しい組の頭）、起こし方は組の中で exec する。eval の子にすると setsid の組が
# $! と別になり、止める時に xvfb-run・Xvfb・本体が残った（決め94）
if [ -n "$runner" ]; then
  setsid bash -c "exec $runner \"\$0\"" "$app" >"$out" 2>&1 &
else
  setsid "$app" >"$out" 2>&1 &
fi
pid=$!
found=
for _ in $(seq 1 $((timeout * 5))); do
  if grep -rqs "main page loaded" "$logs" 2>/dev/null; then
    found=1
    break
  fi
  kill -0 "$pid" 2>/dev/null || break
  sleep 0.2
done
tenths=$((($(date +%s%N) - start) / 100000000))
# 起こした工程の組を止める（setsid で組の頭は pid）
kill -TERM -- "-$pid" 2>/dev/null
sleep 1
kill -KILL -- "-$pid" 2>/dev/null
if [ -n "$found" ]; then
  echo "appimage smoke ok: $(basename "$app")"
  ms=$(grep -rhs "main page loaded" "$logs" | grep -o '"elapsed_ms":[0-9]*' | head -n 1 | cut -d: -f2)
  took="$((tenths / 10)).$((tenths % 10))"
  echo "::notice title=appimage-smoke::$(basename "$app") の画面の読み終わり：起こしてから ${took} 秒（殻の setup から ${ms:-?} ms。第1章 14.1 の起動の目安は10秒）"
  if [ "$tenths" -gt 100 ]; then
    echo "::warning title=appimage-smoke::起動が第1章 14.1 の目安（10秒）を超えた：起こしてから ${took} 秒（外れた時の設計の扱いは 14.1 の文）"
  fi
  rm -rf "$home"
  exit 0
fi
# 落ちた訳（読めない共有の部品、FUSE の案内等）を注記に（4,000 バイトに収める。GitHub の注記は 4,096 バイトで切れる）
tail_text=$(tail -c 3500 "$out" 2>/dev/null | tr '\n' ' ' | tr -d '\r')
echo "::error title=appimage-smoke::$(basename "$app") は ${timeout} 秒の内に画面を読み終えなかった。本体の出力の末尾：${tail_text}"
rm -rf "$home"
exit 1
