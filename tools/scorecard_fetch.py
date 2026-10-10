#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""OpenSSF Scorecard の結果を API から取り、公開ページの源 site/src/scorecard.json に書く（第8章 3.3、第11章 8.1）。

  tools/scorecard_fetch.py --repo <owner/name> [-o site/src/scorecard.json]
API：https://api.securityscorecards.dev/projects/github.com/<owner>/<name>（date・score・checks[]{name,score,reason}）。
頁は score・date・checks の3つだけを使う（refbuild の security.rs）。details は落として小さくする。
"""
import argparse
import json
import sys
import urllib.request
from pathlib import Path

API = "https://api.securityscorecards.dev/projects/github.com/"


def shrink(doc):
    return {
        "date": doc.get("date"),
        "score": doc.get("score"),
        "scorecard": {"version": (doc.get("scorecard") or {}).get("version")},
        "checks": [
            {"name": c.get("name"), "score": c.get("score"), "reason": c.get("reason")}
            for c in doc.get("checks", [])
        ],
    }


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--repo", required=True)
    p.add_argument("-o", default="site/src/scorecard.json")
    p.add_argument("--from-file", help="API の代わりに読む JSON（試験用）")
    a = p.parse_args(argv)
    if a.from_file:
        doc = json.loads(Path(a.from_file).read_text(encoding="utf-8"))
    else:
        with urllib.request.urlopen(API + a.repo, timeout=60) as r:
            doc = json.load(r)
    out = shrink(doc)
    Path(a.o).write_text(json.dumps(out, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(f"{a.o}: score {out['score']} ({out['date']}), {len(out['checks'])} checks")
    return 0


if __name__ == "__main__":
    sys.exit(main())
