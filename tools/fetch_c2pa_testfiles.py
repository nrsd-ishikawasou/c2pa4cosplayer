#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""C2PA の公開の試験ファイル（試験の設計書 04 の D-2）を固定の commit から取り、SHA-256 を確かめて置く。

一覧は tools/c2pa_testfiles.txt（1行 = <SHA-256>  <置き場の中の道>）。中身は CC-BY-SA-4.0 なので Git に入れない。
置いた所を NRSD_C2PA_SAMPLES に渡し、D-2 を使う `#[ignore]` の試験を `--ignored` で流す（P-10 の段1設計 決め104）。
同じハッシュの物が既にあれば取らない。ハッシュが合わなければ名を出して終了コード1。
使い方：python3 tools/fetch_c2pa_testfiles.py <置き場>
"""
import hashlib
import os
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LIST = ROOT / "tools" / "c2pa_testfiles.txt"
# c2pa-org/public-testfiles の固定の commit（2025-12-05。2026-12-17 に最新を確かめた）
COMMIT = "22beccc075707475b038d8789d0136c009e43143"
BASE = f"https://raw.githubusercontent.com/c2pa-org/public-testfiles/{COMMIT}/"
# 外への頼みに作り手の名を載せない（一般の名）
USER_AGENT = "c2pa-testfiles-fetch/1"


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def entries(text):
    """一覧の行（注と空の行を除く）を (SHA-256, 道) の並びに。形の外れは ValueError。"""
    out = []
    for n, line in enumerate(text.splitlines(), 1):
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        parts = line.split("  ", 1)
        if len(parts) != 2:
            raise ValueError(f"{n}行：<SHA-256>  <道> の形でない")
        digest, path = parts
        if len(digest) != 64 or any(c not in "0123456789abcdef" for c in digest):
            raise ValueError(f"{n}行：SHA-256 が64桁の16進でない")
        if not (path.startswith("legacy/") or path.startswith("2.2/")) or ".." in path:
            raise ValueError(f"{n}行：置き場の中の道でない：{path}")
        out.append((digest, path))
    return out


def fetch_bytes(url, tries=3, wait=10):
    """取る。網の一時の落ちと HTTP の一時の答え（429・5xx。RFC 6585・RFC 9110）は間を置いて3度まで試す。ほかの HTTP の
    答え（404 等）はそのまま投げる（P-10 の段1設計 決め111）。"""
    req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    for i in range(tries):
        try:
            with urllib.request.urlopen(req, timeout=60) as r:
                return r.read()
        except urllib.error.HTTPError as e:
            if not (e.code == 429 or 500 <= e.code <= 599) or i == tries - 1:
                raise
            time.sleep(wait)
        except (urllib.error.URLError, TimeoutError, ConnectionError):
            if i == tries - 1:
                raise
            time.sleep(wait)


def report(msg):
    """落ちた訳を標準の誤りの出力に書き、CI では注記にも出す（記録を読まずに訳が分かる）。"""
    print(msg, file=sys.stderr)
    if os.environ.get("GITHUB_ACTIONS") == "true":
        print(f"::error title=C2PA の試験ファイル::{msg.replace('%', '%25')}")


def place(dest, items, fetch=None):
    """一覧の物を dest に置く。戻りは合わなかった道の並び（空なら全部そろった）。"""
    fetch = fetch or fetch_bytes
    dest.mkdir(parents=True, exist_ok=True)
    bad = []
    for digest, path in items:
        target = dest / Path(path).name
        if target.is_file() and sha256(target.read_bytes()) == digest:
            continue
        data = fetch(BASE + path)
        if sha256(data) != digest:
            bad.append(path)
            continue
        tmp = target.with_suffix(target.suffix + ".part")
        tmp.write_bytes(data)
        tmp.replace(target)
    return bad


def main(argv=None):
    argv = sys.argv[1:] if argv is None else argv
    if len(argv) != 1:
        print("使い方：fetch_c2pa_testfiles.py <置き場>", file=sys.stderr)
        return 2
    try:
        bad = place(Path(argv[0]), entries(LIST.read_text(encoding="utf-8")))
    except urllib.error.HTTPError as e:
        report(f"取れない：HTTP {e.code} {e.url}")
        return 1
    except (urllib.error.URLError, TimeoutError, ConnectionError) as e:
        report(f"取れない（網）：{str(e).splitlines()[0] if str(e) else type(e).__name__}")
        return 1
    for path in bad:
        report(f"SHA-256 が一覧と合わない：{path}")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
