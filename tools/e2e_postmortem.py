#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""端から端の試験（L4）が落ちた時、試験の場所を調べて出す（P-10 の段1設計 決め45・47）。

  tools/e2e_postmortem.py [<一時の置き場>]    省略は tempfile.gettempdir()。終了コードは常に 0
ui/e2e/wdio.conf.ts の isolateHome が一時の置き場に作る `c2pa4cosplayer-e2e-*` ごとに、3つを出す：
殻の記録（`app.log` と切り替えた古い物）の WARN・ERROR の行、記録の末尾（どちらも同じ行は回数つきで1つ）、置き場の要約と一覧（CPU の名、
WebView2 の置き場 `EBWebView` と `cache` の下は数だけ、`DevToolsActivePort` の道）。
GitHub Actions の中（`GITHUB_ACTIONS=true`）では、それぞれを 4,000バイトに収めた `::error` の注記にする
（ログは認証が無いと読めない。注記の文は 4,096バイトで切れる）。
"""
import json
import os
import platform
import re
import sys
import tempfile
from pathlib import Path

from known_red import escape, fit, utf8_stdout

PREFIX = "c2pa4cosplayer-e2e-"
APP_ID = "jp.nrsd.c2pa4cosplayer"
# WebView2 の実行部（Evergreen）の版の鍵（EdgeUpdate の Clients）。HKLM（WOW6432Node）と HKCU（決め49）
WEBVIEW2_KEY = r"SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
WEBVIEW2_KEY_USER = r"Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
WEBVIEW = "EBWebView"
PORT_FILE = "DevToolsActivePort"
LISTED = 60
MAX_HOMES = 3
ROTATED = re.compile(r"^app\.log\.(\d+)$")


def group_key(parts):
    """数だけを出す置き場（`EBWebView` の中、`cache` の下の次の名の中）なら、その置き場の道。"""
    if WEBVIEW in parts:
        return "/".join(parts[: parts.index(WEBVIEW) + 1])
    lower = [p.lower() for p in parts]
    if "cache" in lower[:-1]:
        i = lower.index("cache")
        return "/".join(parts[: min(i + 2, len(parts) - 1)])
    return None


def app_dirs():
    """試験の場所の外の殻の置き場（決め49）：Windows の殻は Known Folder の LOCALAPPDATA に書く（環境変数では替わらず、
    wdio は CI の機械のこの置き場を使う。ui の段1設計 決め165）。この道具の工程の LOCALAPPDATA（runner の本物の値）が有る時だけ、その下を見る（Linux の殻は XDG の道で
    試験の場所に書くので見ない。開発機の本物の記録を読まない）。"""
    base = os.environ.get("LOCALAPPDATA")
    d = Path(base) / APP_ID if base else None
    return [d] if d is not None and d.is_dir() else []


def webview2_version():
    """Windows の WebView2 の実行部の版（レジストリ）。Windows でなければ、または鍵が無ければ None。"""
    try:
        import winreg
    except ImportError:
        return None
    for hive, key in ((winreg.HKEY_LOCAL_MACHINE, WEBVIEW2_KEY), (winreg.HKEY_CURRENT_USER, WEBVIEW2_KEY_USER)):
        try:
            with winreg.OpenKey(hive, key) as k:
                return winreg.QueryValueEx(k, "pv")[0]
        except OSError:
            continue
    return "none"


def summarize(lines):
    """同じ水準・target・文の JSON の行を1つにまとめ、回数を前に付ける（最後に出た行を残し、最後に出た順。決め51）。
    水準と文（`level`・`fields`）の無い行は、字が同じ行だけまとめる（決め53 の SM4）。"""
    last, count = {}, {}
    for i, line in enumerate(lines):
        try:
            j = json.loads(line)
            key = (j["level"], j.get("target"), json.dumps(j["fields"], sort_keys=True, ensure_ascii=False))
        except (ValueError, KeyError, TypeError):
            key = ("line", line)
        last[key] = (i, line)
        count[key] = count.get(key, 0) + 1
    out = []
    for key, (_, line) in sorted(last.items(), key=lambda kv: kv[1][0]):
        out.append(f"×{count[key]} {line}" if count[key] > 1 else line)
    return out


def log_lines(files):
    """切り替えた古い記録（番号の大きい方が古い）から今の `app.log` までの行。"""
    rotated = sorted((p for p in files if ROTATED.match(p.name)), key=lambda p: -int(ROTATED.match(p.name).group(1)))
    current = [p for p in files if p.name == "app.log"]
    lines = []
    for p in [*rotated, *current]:
        lines += p.read_text(encoding="utf-8", errors="replace").splitlines()
    return lines


def notes_for(home):
    """1つの試験の場所 → [(題, 文)] の3つ。"""
    files = sorted(p for p in home.rglob("*") if p.is_file())
    rel = [p.relative_to(home).as_posix() for p in files]
    groups, listed = {}, []
    for r in rel:
        key = group_key(r.split("/"))
        if key:
            groups[key] = groups.get(key, 0) + 1
        else:
            listed.append(r)
    summary = [f"cpu: {platform.processor() or platform.machine()}", f"files: {len(rel)}"]
    wv = webview2_version()
    if wv is not None:
        summary.append(f"webview2 runtime: {wv}")
    summary += [f"{k}: {n} files" for k, n in sorted(groups.items())]
    if not any(WEBVIEW in k for k in groups):
        summary.append(f"no {WEBVIEW} folder (WebView2 did not start)")
    ports = [r for r in rel if r.split("/")[-1] == PORT_FILE]
    summary += [f"{PORT_FILE}: {p}" for p in ports] or [f"no {PORT_FILE} file"]
    summary += listed[:LISTED]
    if len(listed) > LISTED:
        summary.append(f"… {len(listed) - LISTED} more")
    lines = log_lines(files)
    if lines:
        errors = summarize([x for x in lines if '"level":"WARN"' in x or '"level":"ERROR"' in x]) or ["no WARN or ERROR line in app.log"]
        # 同じ行を回数つきで1つにまとめて（繰り返しに一度きりの行が埋もれない。決め53）全部を渡し、fit が先頭の数行
        # （起動の行）と入るだけの新しい方の行を残す
        tail = summarize(lines)
    else:
        errors = tail = ["no app.log (the shell did not reach the start of logging, or never started)"]
    name = f"E2E POSTMORTEM {home.name}"
    return [(f"{name} errors", "\n".join(errors)), (f"{name} log", "\n".join(tail)), (f"{name} files", "\n".join(summary))]


def main(argv=None):
    utf8_stdout()
    argv = argv if argv is not None else sys.argv[1:]
    tmp = Path(argv[0] if argv else tempfile.gettempdir())
    homes = sorted(p for p in tmp.glob(PREFIX + "*") if p.is_dir())[:MAX_HOMES - 1] + app_dirs()
    github = os.environ.get("GITHUB_ACTIONS") == "true"
    if not homes:
        text = f"no {PREFIX}* folder in {tmp}, and no {APP_ID} folder"
        print(f"::error title=E2E POSTMORTEM::{escape(text)}" if github else text)
        return 0
    for home in homes:
        for title, text in notes_for(home):
            if github:
                print(f"::error title={escape(title, prop=True)}::{escape(fit(text))}")
            else:
                print(f"== {title}\n{text}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
