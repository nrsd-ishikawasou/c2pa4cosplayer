#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""集めの job `check` の判定：その回の全部の job（matrix の脚ごと）が success の時だけ通す（P-10 の段1設計 決め75）。
  tools/ci_jobs_gate.py --repo <owner/repo> --run-id <回> [--self check] [--from-file <jobs の JSON>]
`needs.<job>.result` の字だけでは、runner に取られず取り消された matrix の脚と、それで飛ばされた job を通し得る
（2026-12-14 の回 49304825516）。Actions の `GET /repos/<repo>/actions/runs/<回>/jobs`（job ごとに一番新しい実行）を
読み、名が自分でない job のうち、終わっていない物・結論が success でない物があれば 1（CI では `::error` の注記）、
無ければ 0。`GH_TOKEN` があればそれで読む（ci.yml の check は `actions: read`）。`--from-file` は試験の見本。
読みは共通の口 http_get（一時の落ちを試し直す）で、試した後も読めなければ訳の注記を出して 1（P-10 の段1設計 決め115）。
"""
import argparse
import json
import os
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import http_get  # noqa: E402
from known_red import escape, utf8_stdout  # noqa: E402

API = "https://api.github.com"
PER_PAGE = 100


def run_jobs(repo, run_id):
    headers = {"Accept": "application/vnd.github+json", "X-GitHub-Api-Version": "2022-11-28"}
    if os.environ.get("GH_TOKEN"):
        headers["Authorization"] = f"Bearer {os.environ['GH_TOKEN']}"
    jobs, page = [], 1
    while True:
        url = f"{API}/repos/{repo}/actions/runs/{run_id}/jobs?per_page={PER_PAGE}&page={page}"
        got = json.loads(http_get.get(url, headers, user_agent="ci-jobs-gate/1", timeout=30)).get("jobs", [])
        jobs += got
        if len(got) < PER_PAGE:
            return {"jobs": jobs}
        page += 1


def offenders(data, me):
    """success でない job（名と状態・結論）。"""
    out = []
    for j in data.get("jobs", []):
        if j.get("name") == me:
            continue
        if j.get("status") != "completed" or j.get("conclusion") != "success":
            out.append(f"{j.get('name')}: {j.get('status')}/{j.get('conclusion')}")
    return out


def main(argv=None):
    utf8_stdout()
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--repo", required=True)
    p.add_argument("--run-id", required=True)
    p.add_argument("--self", dest="me", default="check")
    p.add_argument("--from-file")
    args = p.parse_args(argv)
    if args.from_file:
        with open(args.from_file, encoding="utf-8") as f:
            data = json.load(f)
    else:
        try:
            data = run_jobs(args.repo, args.run_id)
        except http_get.ERRORS as e:
            msg = f"ci jobs gate: could not read the jobs of run {args.run_id} ({http_get.reason(e)})"
            print(f"::error title=CI JOBS::{escape(msg)}" if os.environ.get("GITHUB_ACTIONS") == "true" else msg)
            return 1
    if not data.get("jobs"):
        msg = f"ci jobs gate: no jobs listed for run {args.run_id} ({args.repo})"
        print(f"::error title=CI JOBS::{escape(msg)}" if os.environ.get("GITHUB_ACTIONS") == "true" else msg)
        return 1
    bad = offenders(data, args.me)
    if bad:
        msg = "ci jobs gate: not every job succeeded: " + "; ".join(bad)
        print(f"::error title=CI JOBS::{escape(msg)}" if os.environ.get("GITHUB_ACTIONS") == "true" else msg)
        return 1
    print(f"ci jobs gate: all {len(data['jobs']) - 1} jobs succeeded (run {args.run_id})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
