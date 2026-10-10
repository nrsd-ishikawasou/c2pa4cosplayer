#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""四半期の追従（第7章 2.2）：reference/src/platforms.yaml の窓口（windows）と出典（sources）の URL に届くかを表にする。

使い方：tools/check_windows.py [--platforms reference/src/platforms.yaml] [--offline] [--timeout 20]
到達は HEAD、405・403 等なら GET で試す。状態・転送先・所要を1行ずつ出し、届かない行を末尾にまとめる。
URL が変わっていれば表を直し、`nrsd-operator build` で参照情報の版を上げる（runbooks/07）。
"""
import argparse
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

UA = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Safari/537.36"


def load_rows(path):
    import yaml  # PyYAML（運営者の機械。無ければ pip install pyyaml）

    text = Path(path).read_text(encoding="utf-8")
    return yaml.safe_load(text)["rows"]


def urls_of(rows):
    """(platform id, 種類, URL) の一覧。mailto は除く。"""
    out = []
    for r in rows:
        for kind in ("copyright", "copyright_jp", "portrait"):
            w = (r.get("windows") or {}).get(kind)
            if w and w.get("url") and not w["url"].startswith("mailto:"):
                out.append((r["id"], kind, w["url"]))
        for s in r.get("sources", []):
            if s.startswith("http"):
                out.append((r["id"], "source", s))
    return out


def probe(url, timeout=20):
    """(状態, 最終の URL, 所要秒)。例外は状態を文字列に。"""
    for method in ("HEAD", "GET"):
        req = urllib.request.Request(url, method=method, headers={"User-Agent": UA, "Accept-Language": "ja,en;q=0.8,zh;q=0.7"})
        t0 = time.monotonic()
        try:
            with urllib.request.urlopen(req, timeout=timeout) as res:
                return (res.status, res.geturl(), round(time.monotonic() - t0, 2))
        except urllib.error.HTTPError as e:
            if method == "HEAD" and e.code in (403, 405, 400, 501):
                continue
            return (e.code, e.geturl() or url, round(time.monotonic() - t0, 2))
        except Exception as e:  # noqa: BLE001
            return (str(e.__class__.__name__), url, round(time.monotonic() - t0, 2))
    return ("?", url, 0.0)


def report(entries, prober):
    lines = ["| id | 種類 | 状態 | 所要 | URL | 最終の URL |", "|---|---|---|---|---|---|"]
    bad = []
    for pid, kind, url in entries:
        status, final, sec = prober(url)
        ok = isinstance(status, int) and 200 <= status < 400
        lines.append(f"| {pid} | {kind} | {status} | {sec} | {url} | {'' if final == url else final} |")
        if not ok:
            bad.append((pid, kind, url, status))
    if bad:
        lines.append("")
        lines.append(f"届かない・要確認 {len(bad)} 件：")
        for pid, kind, url, status in bad:
            lines.append(f"- {pid} {kind} {url} → {status}")
    return "\n".join(lines) + "\n", bad


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    root = Path(__file__).resolve().parent.parent
    p.add_argument("--platforms", default=str(root / "reference/src/platforms.yaml"))
    p.add_argument("--offline", action="store_true", help="取らずに一覧だけ")
    p.add_argument("--timeout", type=int, default=20)
    a = p.parse_args(argv)
    entries = urls_of(load_rows(a.platforms))
    if a.offline:
        for pid, kind, url in entries:
            print(f"{pid}\t{kind}\t{url}")
        return 0
    text, bad = report(entries, lambda u: probe(u, a.timeout))
    print(text)
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
