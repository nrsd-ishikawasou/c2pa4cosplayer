#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""リリースの版の確定（第9章 6.4、第11章 8.2「版の確定」）。タグ ＝ tauri.conf.json の version ＝ CHANGELOG.md の見出し。
正式版は適合報告（site/src の OpenACR の2つ。第10章 2.7「版ごとに更新」）も見る：未評価の印（not-evaluated）が無く、
product.version ＝ 版（P-6 の段1設計 決め24）。設計どおりの赤の一覧（tools/known_red.txt）が空である事も（P-12 の段1設計 決め28）。
Flatpak の metainfo の一番上の release ＝ 版（日は CHANGELOG と同じ）、screenshot の URL の版も同じ事も（P-12 の段1設計 決め29）。

  tools/release_version.py --tag v2026.11.1 [--notes <出力.md>]
--notes を付けると CHANGELOG.md のその版の節（Keep a Changelog。`## [2026.11.1] - 日付` から次の `## ` まで）を書く（リリースの本文と更新の案内の notes の元）。
版の形：年.月.連番（月に 0 を付けない）。先行の版（-preview.N）は第9章 5.1。
"""
import argparse
import json
import re
import sys
import xml.etree.ElementTree as ET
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


REPORTS = ("site/src/openacr.yaml", "site/src/openacr-wcag22.yaml")
LEVEL_RE = re.compile(r"\blevel:\s*([a-z-]+)")
NUM_RE = re.compile(r"^\s*- num:", re.M)
PRODUCT_RE = re.compile(r"^product:[ \t]*\n((?:[ \t]+.*(?:\n|$))+)", re.M)
PRODUCT_VERSION_RE = re.compile(r"^[ \t]+version:[ \t]*\"?([^\"\s#]+)\"?", re.M)


def check_report(v, texts):
    """適合報告の2つ（名前 → 字句）。プレビュー版は受け入れの試験の前なので見ない。release の Python（setup-python）に
    PyYAML は無いので字句で読み、注の行（#）を除く。読めた level の数が達成基準（- num:）の数と違えば読めないとする。"""
    if "-preview." in v:
        return []
    problems = []
    for name, text in texts.items():
        body = "\n".join(line for line in text.splitlines() if not line.lstrip().startswith("#"))
        levels = LEVEL_RE.findall(body)
        nums = NUM_RE.findall(body)
        if not nums or len(levels) != len(nums):
            problems.append(f"{name}：判定が読めない（level {len(levels)} 件、達成基準 {len(nums)} 件）")
            continue
        n = levels.count("not-evaluated")
        if n:
            problems.append(f"{name}：未評価の印が {n} 件ある（受け入れの試験で全件を判定してから出す。手順書 02 の1）")
        block = PRODUCT_RE.search(body)
        pv = PRODUCT_VERSION_RE.search(block.group(1)) if block else None
        if not pv or pv.group(1) != v:
            problems.append(f"{name}：product.version {pv.group(1) if pv else '（無い）'} が版 {v} と違う")
    return problems


def check_known_red(v, text):
    """設計どおりの赤の一覧（tools/known_red.txt）。正式版は項が無い時だけ（NRSD が置く物がそろった。P-12 の段1設計 決め28）。
    一覧に無い赤は CI を赤にするので、一覧が空なら タグの commit に設計どおりの赤は無い。プレビュー版は見ない。"""
    if "-preview." in v:
        return []
    items = [line.split("#", 1)[0].strip() for line in text.splitlines() if line.strip() and not line.lstrip().startswith("#")]
    if not items:
        return []
    return [f"tools/known_red.txt に設計どおりの赤が {len(items)} 件ある（NRSD が置く物。手順書 10）：" + "、".join(items)]


METAINFO = "dev/flatpak/jp.nrsd.c2pa4cosplayer.metainfo.xml"


def check_metainfo(v, text, changelog):
    """Flatpak の metainfo（Flathub の頁の版と screenshot）。正式版だけ見る（プレビュー版は Flathub に出さない。第9章 5.1）。
    release は新しい順で、一番上がこの版、日は CHANGELOG の見出しの日。0.1.0 の仮の行は初めての正式版で消す（手順書 02 の1）。"""
    if "-preview." in v:
        return []
    problems = []
    root = ET.fromstring(text)
    releases = root.findall("releases/release")
    if not releases:
        return [f"{METAINFO}：release の行が無い（手順書 02 の1）"]
    for r in releases:
        rv = r.get("version") or ""
        if not VERSION_RE.match(rv) or "-preview." in rv:
            problems.append(f"{METAINFO}：release の版 {rv} が正式版の形でない（0.1.0 の仮の行は初めての正式版で消す。手順書 02 の1）")
    top = releases[0]
    if top.get("version") != v:
        problems.append(f"{METAINFO}：一番上の release の版 {top.get('version')} が版 {v} と違う（手順書 02 の1）")
    m = re.search(rf"^## \[{re.escape(v)}\] - (\d{{4}}-\d\d-\d\d)", changelog, re.M)
    if m and top.get("date") != m.group(1):
        problems.append(f"{METAINFO}：一番上の release の日 {top.get('date')} が CHANGELOG の日 {m.group(1)} と違う")
    stale = [i.text for i in root.findall("screenshots/screenshot/image") if f"/c2pa4cosplayer/v{v}/" not in (i.text or "")]
    if stale:
        problems.append(f"{METAINFO}：screenshot の URL の版が v{v} でない：" + "、".join(stale))
    return problems


def section(v, changelog):
    m = re.search(rf"^## \[{re.escape(v)}\] - \d{{4}}-\d\d-\d\d.*?$(.*?)(?=^## |\Z)", changelog, re.M | re.S)
    return m.group(1).strip() + "\n" if m else ""


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--tag", required=True)
    p.add_argument("--notes")
    p.add_argument("--conf", default=str(ROOT / "dev/src/app-tauri/tauri.conf.json"))
    p.add_argument("--changelog", default=str(ROOT / "CHANGELOG.md"))
    p.add_argument("--report", action="append", help="適合報告（既定は site/src の OpenACR の2つ）")
    p.add_argument("--known-red", default=str(ROOT / "tools/known_red.txt"))
    p.add_argument("--metainfo", default=str(ROOT / METAINFO))
    a = p.parse_args(argv)
    changelog = Path(a.changelog).read_text(encoding="utf-8")
    v, problems = check(a.tag, Path(a.conf).read_text(encoding="utf-8"), changelog)
    reports = a.report or [str(ROOT / r) for r in REPORTS]
    problems += check_report(v, {Path(r).name: Path(r).read_text(encoding="utf-8") for r in reports})
    problems += check_known_red(v, Path(a.known_red).read_text(encoding="utf-8"))
    problems += check_metainfo(v, Path(a.metainfo).read_text(encoding="utf-8"), changelog)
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
