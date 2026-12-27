#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""TUF の役割の期限を見る（第9章 4.3、第1章 18.1。P-10 の段1設計 決め74）。

  python3 tools/tuf_expiry.py --tuf site/tuf [--days 30]

root・targets・reference・release の各役割の最新の版（`N.<役割>.json` の N の最大）の `signed.expires` を読み、
残りが days 日を切った役割ごとに `::error` の注記を出して 1 を返す。snapshot・timestamp は `tuf-online` が3日ごとに
署名し直すので見ない。役割のファイルが1つも無い間（初回の tuf-init の前）は 0。
"""

import argparse
import datetime as dt
import json
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from known_red import utf8_stdout  # noqa: E402

ROLES =("root", "targets", "reference", "release")
NAME = re.compile(r"^(\d+)\.(" + "|".join(ROLES) + r")\.json$")


def parse_time(s):
    return dt.datetime.fromisoformat(s.replace("Z", "+00:00"))


def latest_roles(tuf):
    """役割ごとに (版, 道)。版の最大の物。"""
    best = {}
    for p in sorted(Path(tuf).glob("*.json")) if Path(tuf).is_dir() else []:
        m = NAME.match(p.name)
        if not m:
            continue
        n, role = int(m.group(1)), m.group(2)
        if role not in best or n > best[role][0]:
            best[role] = (n, p)
    return best


def main(argv=None):
    utf8_stdout()
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--tuf", required=True)
    ap.add_argument("--days", type=int, default=30)
    ap.add_argument("--now", help="今の時刻（RFC 3339。試験用）")
    a = ap.parse_args(argv)
    now = parse_time(a.now) if a.now else dt.datetime.now(dt.timezone.utc)
    roles = latest_roles(a.tuf)
    if not roles:
        print(f"{a.tuf} に役割のファイルが無い（tuf-init の前）")
        return 0
    bad = 0
    for role in ROLES:
        if role not in roles:
            continue
        n, p = roles[role]
        try:
            expires = parse_time(json.loads(p.read_text(encoding="utf-8"))["signed"]["expires"])
        except (ValueError, KeyError, TypeError) as e:
            print(f"::error title=TUF の期限::{p.name} を読めない（{e}）")
            bad += 1
            continue
        left = (expires - now).total_seconds() / 86400
        if left < a.days:
            print(
                f"::error title=TUF の期限::{role}（版 {n}）の期限 {expires.isoformat()}。残り {int(left)} 日"
                f"（{a.days} 日を切った。手順書 00 の5か月ごとの署名し直し）"
            )
            bad += 1
        else:
            print(f"{role}（版 {n}）の期限 {expires.isoformat()}。残り {int(left)} 日")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
