#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""リリースの門：タグの commit の CI の検査 `check`（全部の job の集め。再現の比べを含む）が緑の時だけ進める
（第9章 3.2「一致しなければリリースを止める」。P-10 の段1設計 決め70）。

  tools/release_ci_gate.py --repo <owner/repo> --sha <commit> [--from-file <check-runs の JSON>]
GitHub の check-runs（`GET /repos/<repo>/commits/<sha>/check-runs`）を読み、名が `check` の物（やり直しがあれば最後に
始まった物）が終わって緑なら 0、無い・終わっていない・緑でなければ 1（CI では `::error` の注記）。`GH_TOKEN` があれば
それで読む（release.yml の version の job は `checks: read`）。`--from-file` は試験の見本。
"""
import argparse
import json
import os
import sys
import urllib.request

from known_red import escape, utf8_stdout

API = "https://api.github.com"


def check_runs(repo, sha):
    headers = {"Accept": "application/vnd.github+json", "X-GitHub-Api-Version": "2022-11-28"}
    if os.environ.get("GH_TOKEN"):
        headers["Authorization"] = f"Bearer {os.environ['GH_TOKEN']}"
    req = urllib.request.Request(f"{API}/repos/{repo}/commits/{sha}/check-runs?per_page=100", headers=headers)
    with urllib.request.urlopen(req, timeout=30) as r:
        return json.load(r)


def verdict(data):
    """止める訳（緑なら None）。"""
    runs = [c for c in data.get("check_runs", []) if c.get("name") == "check"]
    if not runs:
        return "no check run named 'check' for this commit (push the commit to a branch and let CI finish first)"
    last = max(runs, key=lambda c: c.get("started_at") or "")
    if last.get("status") != "completed":
        return f"the CI check is {last.get('status')}"
    if last.get("conclusion") != "success":
        return f"the CI check concluded {last.get('conclusion')}"
    return None


def main(argv=None):
    utf8_stdout()
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--repo", required=True)
    p.add_argument("--sha", required=True)
    p.add_argument("--from-file")
    args = p.parse_args(argv)
    if args.from_file:
        with open(args.from_file, encoding="utf-8") as f:
            data = json.load(f)
    else:
        data = check_runs(args.repo, args.sha)
    why = verdict(data)
    if why:
        msg = f"release gate: {why} ({args.repo}@{args.sha[:12]})"
        print(f"::error title=RELEASE GATE::{escape(msg)}" if os.environ.get("GITHUB_ACTIONS") == "true" else msg)
        return 1
    print(f"release gate: the CI check is green for {args.repo}@{args.sha[:12]}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
