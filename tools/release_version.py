#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""リリースの版の確定（第9章 6.4、第11章 8.2「版の確定」）。タグ ＝ tauri.conf.json の version ＝ CHANGELOG.md の見出し。

  tools/release_version.py --tag v2026.11.1 [--notes <出力.md>]
--notes を付けると CHANGELOG.md のその版の節（Keep a Changelog。`## [2026.11.1] - 日付` から次の `## ` まで）を書く（リリースの本文と更新の案内の notes の元）。
版の形：年.月.連番（月に 0 を付けない）。先行の版（-preview.N）は第9章 5.1。
"""
import argparse
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
VERSION_RE = re.compile(r"^(20\d\d)\.([1-9]|1[0-2])\.([1-9]\d*)(-preview\.[1-9]\d*)?$")


def check(tag, conf_text, changelog):
    problems = []
    v = tag[1:] if tag.startswith("v") else tag
    if not VERSION_RE.match(v):
        problems.append(f"版の形が違う：{v}（年.月.連番。月に 0 を付けない）")
    conf = json.loads(conf_text)["version"]
    if conf != v:
        problems.append(f"tauri.conf.json の version {conf} がタグ {v} と違う")
    if not re.search(rf"^## \[{re.escape(v)}\] - \d{{4}}-\d\d-\d\d", changelog, re.M):
        problems.append(f"CHANGELOG.md に `## [{v}] - 日付` の見出しが無い")
    return v, problems


def section(v, changelog):
    m = re.search(rf"^## \[{re.escape(v)}\] - \d{{4}}-\d\d-\d\d.*?$(.*?)(?=^## |\Z)", changelog, re.M | re.S)
    return m.group(1).strip() + "\n" if m else ""


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--tag", required=True)
    p.add_argument("--notes")
    p.add_argument("--conf", default=str(ROOT / "dev/src/app-tauri/tauri.conf.json"))
    p.add_argument("--changelog", default=str(ROOT / "CHANGELOG.md"))
    a = p.parse_args(argv)
    changelog = Path(a.changelog).read_text(encoding="utf-8")
    v, problems = check(a.tag, Path(a.conf).read_text(encoding="utf-8"), changelog)
    for x in problems:
        print(x)
    if problems:
        return 1
    if a.notes:
        out = Path(a.notes)
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_text(section(v, changelog), encoding="utf-8")
        print(f"{a.notes}: notes for {v}")
    print(f"version {v} ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
