#!/bin/bash
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0

# Flathub の screenshot 4枚（dev/flatpak/screenshots/1〜4.png。手順書 02 の「Flathub の screenshot」。P-9 の段1設計 決め52）を
# 撮る。机の画面に出さない：system bus と GNOME Shell の session bus を私的な dbus-daemon（servicedir を持たない）にし、
# 短い実行時の置き場で画面の無い GNOME Shell（Wayland）を立て、その上で e2e の流れ 01〜04 を英語・見本の値（The Met の
# CC0 の写真、Sample Photographer、例の域名）で流す。流れが決めた4つの所で tools/gnome_shot.py が窓を題の帯・影・丸い角ごと写す。
# 使い方：tools/flathub_shots.sh <組んだ殻の実行物> [出力の置き場（既定 dev/flatpak/screenshots）]
set -euo pipefail
if [ $# -lt 1 ] || [ $# -gt 2 ]; then
  echo "使い方：tools/flathub_shots.sh <組んだ殻の実行物> [出力の置き場]" >&2
  exit 1
fi
ROOT=$(cd "$(dirname "$0")/.." && pwd)
APP=$(realpath "$1")
OUT=$(realpath -m "${2:-$ROOT/dev/flatpak/screenshots}")
[ -x "$APP" ] || { echo "殻の実行物が無い：${APP}" >&2; exit 1; }
for t in gnome-shell dbus-daemon gdbus python3 npx tauri-driver WebKitWebDriver; do
  command -v "$t" >/dev/null 2>&1 || { echo "道具が無い：${t}" >&2; exit 1; }
done
W=$(mktemp -d)
# Wayland の socket の道は108バイトまでなので、実行時の置き場は短い道に
RUN=$(mktemp -d /tmp/fs.XXXXXX)
chmod 700 "$RUN"
SHELLPID="" SYSPID="" BUSPID="" KEEP=""
cleanup() {
  for p in "$SHELLPID" "$BUSPID" "$SYSPID"; do
    [ -n "$p" ] && kill -TERM "$p" 2>/dev/null || true
  done
  sleep 1
  rm -rf "$RUN"
  # 落ちた時は記録（e2e.log・shell.log）を読めるよう作業の場所を残す
  if [ -n "$KEEP" ]; then echo "作業の場所（記録）：${W}" >&2; else rm -rf "$W"; fi
}
trap cleanup EXIT

# 写真：The Met の CC0 の写真（ハッシュで照らす）の11枚。10枚は流れ3 の写真、1枚は転載の頁の写真と画面の画像
python3 -I - "$ROOT" "$W/kit" <<'EOF'
import shutil
import sys
from pathlib import Path

root, kit = Path(sys.argv[1]), Path(sys.argv[2])
sys.path.insert(0, str(root / "tools"))
import trial_kit  # noqa: E402

items = trial_kit.entries((root / "tools" / "trial_photos.txt").read_text(encoding="utf-8"))[:11]
bad = trial_kit.place_photos(kit, items)
if bad:
    sys.exit(f"The Met の写真の SHA-256 が合わない：{bad}")
photos = kit / "photos"
page = photos / "repost-photo.jpg"
shutil.move(photos / f"met-{items[10][1]}.jpg", page)
trial_kit.screenshot_png(page, photos / "repost-screen.png")
EOF
python3 "$ROOT/tools/fetch_c2pa_testfiles.py" "$W/c2pa" >/dev/null

# 私的な bus（servicedir を持たないので、鍵保管などのデーモンは起きない。ui/e2e/wdio.conf.ts の startPrivateBus と同じ形）
cat >"$W/bus.conf" <<'EOF'
<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:tmpdir=/tmp</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
EOF
start_bus() {
  dbus-daemon --config-file="$W/bus.conf" --fork --print-address=1 --print-pid=1 | paste -s -d " "
}
read -r SYSBUS SYSPID < <(start_bus)
read -r SHELLBUS BUSPID < <(start_bus)

# 画面の無い GNOME Shell（GDM・logind に届かないよう system bus も私的。P-9 の段1設計 決め52）
mkdir -p "$W/shell"
env -u DISPLAY -u WAYLAND_DISPLAY HOME="$W/shell" XDG_CONFIG_HOME="$W/shell/config" XDG_DATA_HOME="$W/shell/data" \
  XDG_CACHE_HOME="$W/shell/cache" XDG_RUNTIME_DIR="$RUN" DBUS_SESSION_BUS_ADDRESS="$SHELLBUS" \
  DBUS_SYSTEM_BUS_ADDRESS="$SYSBUS" NO_AT_BRIDGE=1 LANG=C.UTF-8 \
  gnome-shell --headless --wayland --no-x11 --virtual-monitor 1920x1080 --wayland-display wayland-shots \
  >"$W/shell.log" 2>&1 &
SHELLPID=$!
ready=""
for _ in $(seq 1 100); do
  if gdbus call --address "$SHELLBUS" --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus \
    --method org.freedesktop.DBus.NameHasOwner org.gnome.Shell.Screenshot 2>/dev/null | grep -q true; then
    ready=1
    break
  fi
  sleep 0.3
done
if [ -z "$ready" ]; then
  echo "GNOME Shell の写しの口が出ない：" >&2
  tail -n 20 "$W/shell.log" >&2
  exit 1
fi

# e2e の流れ 01〜04 を写しの流しで（ui/e2e/helpers/shots.ts）
mkdir -p "$W/shots"
st=0
(cd "$ROOT/ui" && env -u DISPLAY E2E_SHOTS_DIR="$W/shots" E2E_SHOTS_PHOTOS="$W/kit/photos" E2E_SHOTS_BUS="$SHELLBUS" \
  WAYLAND_DISPLAY="$RUN/wayland-shots" DBUS_SYSTEM_BUS_ADDRESS="$SYSBUS" NO_AT_BRIDGE=1 E2E_LANG=en \
  C2PA4COSPLAYER_E2E_BIN="$APP" NRSD_C2PA_SAMPLES="$W/c2pa" \
  npx wdio run e2e/wdio.conf.ts --spec ./e2e/specs/01_first_run.e2e.ts --spec ./e2e/specs/02_editor.e2e.ts \
  --spec ./e2e/specs/03_export.e2e.ts --spec ./e2e/specs/04_register.e2e.ts) >"$W/e2e.log" 2>&1 || st=$?
missing=""
for n in 1 2 3 4; do [ -s "$W/shots/$n.png" ] || missing="$missing $n.png"; done
if [ "$st" -ne 0 ] || [ -n "$missing" ]; then
  KEEP=1
  echo "写しの流しが落ちた（終了コード ${st}、無い写し：${missing:-無し}）。e2e の記録の末尾：" >&2
  grep -E "✖|Error|failing|passing" "$W/e2e.log" | tail -n 20 >&2 || tail -n 30 "$W/e2e.log" >&2
  exit 1
fi
mkdir -p "$OUT"
for n in 1 2 3 4; do cp "$W/shots/$n.png" "$OUT/$n.png"; done
python3 -I - "$OUT" <<'EOF'
import sys
from pathlib import Path

from PIL import Image

for n in range(1, 5):
    p = Path(sys.argv[1]) / f"{n}.png"
    with Image.open(p) as im:
        print(f"{p}: {im.size[0]}x{im.size[1]} {im.mode}")
EOF
# 写した時の窓の中の大きさと送りの高さ（helpers/shots.ts の SHOT の行。作業の場所は消すので、ここに出す）
grep -o 'SHOT [0-9].*' "$W/e2e.log" || true
