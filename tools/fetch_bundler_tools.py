#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""tauri-bundler が配布物を組む時に網から取る道具を、試し直す口（http_get）で先に取って同じ置き場に置く（P-10 の段1設計
決め120）。bundler の取り方は1度の GET で試し直さず、GitHub の一時の 503 で組みが落ちた（2026-12-29 の ci の回
52336715808 の dist (linux)）。bundler は在る物を取らないので、先に置けば組む時に網に出ない。

URL・名・SHA-1 は tauri-bundler 2.9.4（tauri-cli 2.11.5 の lock の版）の源と同じ：AppImage は
src/bundle/linux/appimage/linuxdeploy.rs 223〜262行、NSIS は src/bundle/windows/nsis/mod.rs 38〜44・82〜146行。置き場は
`bundle.useLocalToolsDir` の無い時の `dirs::cache_dir()/tauri`（linuxdeploy.rs 46〜51行、nsis/mod.rs 82〜85行。殻の
設定に useLocalToolsDir は無い）。tauri-cli を上げる時はこの版の字と源を当て直す（試験が workflow の tauri-cli の版と照らす）。
使い方：python3 tools/fetch_bundler_tools.py <appimage|nsis> [--dir <置き場>]
"""
import argparse
import hashlib
import io
import os
import sys
import urllib.error
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import http_get  # noqa: E402
from known_red import utf8_stdout  # noqa: E402

TAURI_CLI = "2.11.5"
TAURI_BUNDLER = "2.9.4"
# 外への頼みに作り手の名を載せない（一般の名）
USER_AGENT = "bundler-tools-fetch/1"
REL = "https://github.com/tauri-apps/binary-releases/releases/download"
RAW = "https://raw.githubusercontent.com/tauri-apps"
# （置き場の中の名、URL、取れなければ止めるか）。最後の1つは bundler も取れなければ前からの物で続ける
APPIMAGE = [
    ("AppRun-x86_64", f"{REL}/apprun-old/AppRun-x86_64", True),
    ("linuxdeploy-x86_64.AppImage", f"{REL}/linuxdeploy/linuxdeploy-x86_64.AppImage", True),
    ("linuxdeploy-plugin-gtk.sh", f"{RAW}/linuxdeploy-plugin-gtk/master/linuxdeploy-plugin-gtk.sh", True),
    (
        "linuxdeploy-plugin-gstreamer.sh",
        f"{RAW}/linuxdeploy-plugin-gstreamer/master/linuxdeploy-plugin-gstreamer.sh",
        True,
    ),
    (
        "linuxdeploy-plugin-appimage.AppImage",
        "https://github.com/linuxdeploy/linuxdeploy-plugin-appimage/releases/download/continuous/"
        "linuxdeploy-plugin-appimage-x86_64.AppImage",
        False,
    ),
]
NSIS_URL = f"{REL}/nsis-3.11/nsis-3.11.zip"
NSIS_SHA1 = "ef7ff767e5cbd9edd22add3a32c9b8f4500bb10d"
NSIS_UTILS_URL = (
    "https://github.com/tauri-apps/nsis-tauri-utils/releases/download/nsis_tauri_utils-v0.5.3/nsis_tauri_utils.dll"
)
NSIS_UTILS_SHA1 = "75197fee3c6a814fe035788d1c34ead39349b860"


def default_dir():
    """bundler と同じ置き場：dirs 6 の cache_dir（Windows は %LOCALAPPDATA%、ほかは絶対の $XDG_CACHE_HOME か ~/.cache）の tauri。"""
    if sys.platform == "win32":
        base = os.environ.get("LOCALAPPDATA") or str(Path.home() / "AppData" / "Local")
    else:
        xdg = os.environ.get("XDG_CACHE_HOME", "")
        base = xdg if os.path.isabs(xdg) else str(Path.home() / ".cache")
    return Path(base) / "tauri"


def fetch(url):
    """取る。網の一時の落ちと 429・5xx は間を置いて3度まで（P-10 の段1設計 決め115 の共通の口）。"""
    return http_get.get(url, user_agent=USER_AGENT)


def report(msg, level="error"):
    """訳を標準の誤りの出力に書き、CI では注記にも出す（記録を読まずに訳が分かる）。"""
    print(msg, file=sys.stderr)
    if os.environ.get("GITHUB_ACTIONS") == "true":
        print(f"::{level} title=組む道具::{msg.replace('%', '%25')}")


def write(path, data, mode):
    tmp = path.with_name(path.name + ".part")
    tmp.write_bytes(data)
    os.chmod(tmp, mode)
    tmp.replace(path)


def sha1(data):
    # bundler が照らす算法（nsis/mod.rs の HashAlgorithm::Sha1）
    return hashlib.sha1(data).hexdigest()


def appimage(dest, get=None, warn=None):
    """AppImage の5つを置く。戻りは取った物の名。止める物が取れなければ http_get.ERRORS をそのまま投げる。"""
    get = get or fetch
    warn = warn or (lambda m: report(m, "warning"))
    dest.mkdir(parents=True, exist_ok=True)
    got = []
    for name, url, must in APPIMAGE:
        target = dest / name
        if target.exists():
            continue
        try:
            data = get(url)
        except http_get.ERRORS as e:
            if must:
                raise
            warn(f"取れない（bundler は前からの物で続ける）：{name}：{http_get.reason(e)}")
            continue
        write(target, data, 0o755)
        got.append(name)
    return got


def nsis(dest, get=None):
    """NSIS の道具の置き場（`NSIS`）を bundler と同じ形に作る。在れば何もしない。SHA-1 が合わなければ ValueError。"""
    get = get or fetch
    root = dest / "NSIS"
    if root.exists():
        return []
    dest.mkdir(parents=True, exist_ok=True)
    data = get(NSIS_URL)
    if sha1(data) != NSIS_SHA1:
        raise ValueError(f"SHA-1 が合わない：{NSIS_URL}")
    zipfile.ZipFile(io.BytesIO(data)).extractall(dest)
    (dest / "nsis-3.11").replace(root)
    dll = get(NSIS_UTILS_URL)
    if sha1(dll) != NSIS_UTILS_SHA1:
        raise ValueError(f"SHA-1 が合わない：{NSIS_UTILS_URL}")
    target = root / "Plugins" / "x86-unicode" / "additional" / "nsis_tauri_utils.dll"
    target.parent.mkdir(parents=True, exist_ok=True)
    write(target, dll, 0o644)
    return ["NSIS"]


def main(argv=None):
    # Windows の runner の Python はパイプへ cp1252 で書き、日本語の注記で落ちる（P-10 の段1設計 決め117）
    utf8_stdout()
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("kind", choices=["appimage", "nsis"])
    p.add_argument("--dir", type=Path, default=None, help="置き場（既定は bundler と同じ cache の tauri）")
    a = p.parse_args(argv)
    dest = a.dir or default_dir()
    try:
        got = appimage(dest) if a.kind == "appimage" else nsis(dest)
    except http_get.ERRORS as e:
        where = f" {e.url}" if isinstance(e, urllib.error.HTTPError) else ""
        report(f"取れない：{http_get.reason(e)}{where}")
        return 1
    except ValueError as e:
        report(str(e))
        return 1
    print(f"{a.kind}: {dest}: " + (", ".join(got) if got else "在る物だけ（取らなかった）"))
    return 0


if __name__ == "__main__":
    sys.exit(main())
