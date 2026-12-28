#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""画面の無い GNOME Shell の焦点の窓を、題の帯・影・丸い角ごと PNG に写す（Flathub の screenshot。P-9 の段1設計 決め52）。

GNOME Shell 50.1 の写しの口（org.gnome.Shell.Screenshot）は、許しの名（js/ui/screenshot.js の ScreenshotService の並び）を
持つ者だけに答える。tools/flathub_shots.sh が立てた私的な session bus（`--bus` の番地）の上で、その名の1つを持ってから
ScreenshotWindow（枠を含める、指を描かない、光らせない）を呼ぶ。机の席の bus には繋がない。
使い方：python3 tools/gnome_shot.py --bus <D-Bus の番地> [--screen] <出力の png>
"""
import argparse
import sys
import time

import gi

gi.require_version("Gio", "2.0")
from gi.repository import Gio, GLib  # noqa: E402

ALLOWED_NAME = "org.gnome.SettingsDaemon.MediaKeys"


def pump(ctx, seconds, until=lambda: False):
    end = time.time() + seconds
    while time.time() < end and not until():
        ctx.iteration(False)
        time.sleep(0.05)


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("--bus", required=True, help="GNOME Shell の私的な session bus の番地")
    ap.add_argument("--screen", action="store_true", help="窓でなく仮の画面の全体を写す（確かめ用）")
    ap.add_argument("out")
    a = ap.parse_args(argv)
    if not a.bus:
        print("--bus が空（GNOME Shell の私的な session bus の番地）", file=sys.stderr)
        return 1
    flags = Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION
    bus = Gio.DBusConnection.new_for_address_sync(a.bus, flags, None, None)
    owned = {"ok": None}
    Gio.bus_own_name_on_connection(bus, ALLOWED_NAME, Gio.BusNameOwnerFlags.NONE,
                                   lambda *_: owned.update(ok=True), lambda *_: owned.update(ok=False))
    ctx = GLib.MainContext.default()
    pump(ctx, 10, lambda: owned["ok"] is not None)
    if not owned["ok"]:
        print(f"許しの名 {ALLOWED_NAME} を持てない", file=sys.stderr)
        return 1
    # GNOME Shell の名の見張り（Gio.DBus.watch_name）が持ち主を知るまで回す
    pump(ctx, 1.5)
    if a.screen:
        method, args = "Screenshot", GLib.Variant("(bbs)", (False, False, a.out))
    else:
        method, args = "ScreenshotWindow", GLib.Variant("(bbbs)", (True, False, False, a.out))
    try:
        res = bus.call_sync("org.gnome.Shell.Screenshot", "/org/gnome/Shell/Screenshot", "org.gnome.Shell.Screenshot",
                            method, args, GLib.VariantType("(bs)"), Gio.DBusCallFlags.NONE, 20000, None)
    except GLib.Error as e:
        print(f"{method} が落ちた：{e.message}", file=sys.stderr)
        return 1
    ok, path = res.unpack()
    if not ok:
        print(f"{method} が写せなかった（焦点の窓が無い等）", file=sys.stderr)
        return 1
    print(f"{method}: {path}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
