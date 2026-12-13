#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""要件の追跡（計画 WP-11。ISO/IEC/IEEE 29119-3 8.2.7）。

概要設計書の要件150件（試験設計書 02 の表の R-番号）それぞれについて「何で満たすか」を機械で確かめ、
dev/generated/requirements.json に書く。満たし方は3種：
  試験の番号 T-…（試験設計書 03 の表にあり、コードか workflow にその番号が書いてある）、
  文書（第13章 1〜3 の論証）、
  NRSD の行為（tools/runbooks/10_NRSD_が置く物.md の表、または手順書 02 の L6 の記録の欄）。
満たし方が1つも無い要件、03 に無い T-番号、コードに無い T-番号は赤（tools/tests/test_requirements.py）。

  tools/trace_requirements.py [--write]
"""
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DOC02 = ROOT / "docs/jp/test/02_試験設計書_要件と試験の対応.md"
DOC03 = ROOT / "docs/jp/test/03_試験設計書_試験の仕様.md"
OUT = ROOT / "dev/generated/requirements.json"
TID = re.compile(r"T-(?:L[0-6]|P|A|U|O)-\d{2}")
# T-番号を書く場所（git grep の対象）。手順書 02 の記録の欄（L6）と workflow（L5 の job）を含む
CODE_PATHS = ["dev/src", "ui/tests", "ui/e2e", "tools/tests", "tools/runbooks", ".github/workflows"]


def table_rows(text, first_col_prefix):
    rows = []
    for line in text.splitlines():
        if line.startswith("|" + first_col_prefix):
            cells = [c.strip() for c in line.strip().strip("|").split("|")]
            rows.append(cells)
    return rows


def requirements():
    """02 の表：R-番号 → (文, 節, 満たし方の欄)。"""
    out = {}
    for cells in table_rows(DOC02.read_text(encoding="utf-8"), "R-"):
        if len(cells) >= 4:
            out[cells[0]] = {"text": cells[1], "section": cells[2], "how": cells[3]}
    return out


def test_ids_in_doc03():
    return {cells[0] for cells in table_rows(DOC03.read_text(encoding="utf-8"), "T-")}


def test_ids_in_code():
    """コード・試験・workflow・手順書に書かれた T-番号 → ファイルの一覧。"""
    # --null：道を逃がさずに NUL で区切る（CI の取り出しの git は core.quotePath が既定の真で、日本語の道を
    # 引用符と8進で逃がす。P-10 の段1設計 決め44）
    r = subprocess.run(
        ["git", "grep", "--null", "--untracked", "-o", "-E", r"T-(L[0-6]|P|A|U|O)-[0-9]{2}", "--", *CODE_PATHS],
        cwd=ROOT,
        capture_output=True,
        text=True,
        encoding="utf-8",
    )
    found = {}
    for line in r.stdout.splitlines():
        path, _, tid = line.partition("\0")
        found.setdefault(tid, set()).add(path)
    return {k: sorted(v) for k, v in found.items()}


def classify(how):
    """満たし方の欄 → 種類：test（T-番号）、document（第13章の論証）、nrsd（NRSD・専門家・担当開発者の行為）、l0（ブロックの単体の試験）。"""
    kinds = []
    tids = TID.findall(how)
    if tids:
        kinds.append("test")
    if "文書" in how:
        kinds.append("document")
    if any(w in how for w in ("NRSD", "専門家", "担当開発者", "試行")):
        kinds.append("nrsd")
    if "L0" in how:
        kinds.append("l0")
    return kinds, tids


def trace():
    reqs = requirements()
    doc03 = test_ids_in_doc03()
    code = test_ids_in_code()
    rows = []
    problems = []
    for rid, r in reqs.items():
        kinds, tids = classify(r["how"])
        for t in tids:
            if t not in doc03:
                problems.append(f"{rid}: {t} は試験設計書 03 に無い")
            elif t not in code:
                problems.append(f"{rid}: {t} がコード・workflow・手順書のどこにも書かれていない")
        if not kinds:
            problems.append(f"{rid}: 満たし方が無い（{r['how'] or '空'}）")
        rows.append({"id": rid, "section": r["section"], "kinds": kinds, "tests": tids, "where": {t: code.get(t, []) for t in tids}})
    # 03 にあってコードに無い T-番号（要件に結ばれていなくても）
    for t in sorted(doc03):
        if t not in code:
            problems.append(f"{t}（03）がコード・workflow・手順書に無い")
    return {"schema": "nrsd.generated.requirements/1", "count": len(rows), "requirements": rows, "problems": problems}


def main(argv=None):
    argv = argv if argv is not None else sys.argv[1:]
    out = trace()
    if "--write" in argv:
        OUT.parent.mkdir(parents=True, exist_ok=True)
        OUT.write_text(json.dumps(out, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    for p in out["problems"]:
        print(f"PROBLEM: {p}")
    print(f"requirements: {out['count']}, problems: {len(out['problems'])}")
    return 1 if out["problems"] else 0


if __name__ == "__main__":
    sys.exit(main())
