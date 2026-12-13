#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""端から端の試験（L4）が落ちた時、試験の場所を調べて出す（P-10 の段1設計 決め45）。

  tools/e2e_postmortem.py [<一時の置き場>]    省略は tempfile.gettempdir()。終了コードは常に 0
ui/e2e/wdio.conf.ts の isolateHome が一時の置き場に作る `c2pa4cosplayer-e2e-*` ごとに、CPU の名、物の一覧
（WebView2 の置き場 `EBWebView` の中は数だけ）、`DevToolsActivePort` の道、殻の記録 `app.log` の末尾を出す。
GitHub Actions の中（`GITHUB_ACTIONS=true`）では置き場ごとに `::error` の注記にする（ログは認証が無いと読めない）。
"""
import os
import platform
import sys
import tempfile
from pathlib import Path

from known_red import escape

PREFIX = "c2pa4cosplayer-e2e-"
WEBVIEW = "EBWebView"
PORT_FILE = "DevToolsActivePort"
TAIL = 30
LISTED = 60
MAX_NOTES = 10


def report(home):
    """1つの試験の場所 → 調べた事の文。"""
    files = sorted(p for p in home.rglob("*") if p.is_file())
    rel = [p.relative_to(home).as_posix() for p in files]
    webview, listed = {}, []
    for r in rel:
        parts = r.split("/")
        if WEBVIEW in parts:
            key = "/".join(parts[: parts.index(WEBVIEW) + 1])
            webview[key] = webview.get(key, 0) + 1
        else:
            listed.append(r)
    lines = [f"cpu: {platform.processor() or platform.machine()}", f"files: {len(rel)}"]
    lines += [f"{k}: {n} files" for k, n in sorted(webview.items())] or [f"no {WEBVIEW} folder (WebView2 did not start)"]
    ports = [r for r in rel if r.split("/")[-1] == PORT_FILE]
    lines += [f"{PORT_FILE}: {p}" for p in ports] or [f"no {PORT_FILE} file"]
    lines += listed[:LISTED]
    if len(listed) > LISTED:
        lines.append(f"… {len(listed) - LISTED} more")
    logs = [p for p in files if p.name == "app.log" or p.name.startswith("app.log.")]
    for log in logs:
        tail = log.read_text(encoding="utf-8", errors="replace").splitlines()[-TAIL:]
        lines += [f"== {log.relative_to(home).as_posix()} (last {len(tail)} lines)", *tail]
    if not logs:
        lines.append("no app.log (the shell did not reach the start of logging, or never started)")
    return "\n".join(lines)


def main(argv=None):
    argv = argv if argv is not None else sys.argv[1:]
    tmp = Path(argv[0] if argv else tempfile.gettempdir())
    homes = sorted(p for p in tmp.glob(PREFIX + "*") if p.is_dir())
    github = os.environ.get("GITHUB_ACTIONS") == "true"
    if not homes:
        text = f"no {PREFIX}* folder in {tmp}"
        print(f"::error title=E2E POSTMORTEM::{escape(text)}" if github else text)
        return 0
    for home in homes[:MAX_NOTES]:
        text = report(home)
        if github:
            print(f"::error title={escape('E2E POSTMORTEM ' + home.name, prop=True)}::{escape(text)}")
        else:
            print(f"== {home}\n{text}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
