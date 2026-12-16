#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""workflow の action の固定が、本家の札（注記の版）の commit であることを確かめる（P-10 の段1設計 決め37。第11章 8.1「Actions の固定」）。

  python3 tools/check_action_pins.py      外れがあれば `<file>:<行> <uses>` を並べて 1

`uses: <owner>/<repo>[/<道>]@<40桁の sha> # <注記>` を集め、`<owner>/<repo>` ごとに `git ls-remote --tags` を1回読む。
注記が `v` で始まる時は、注記の名の札か、注記に `.` が続く名の札の commit（注釈つきの札は剥いた先 `^{}`）に sha があれば良し。
注釈つきの札の物（tag object）の SHA は commit でないので外れ（`git ls-remote --tags --refs` はこちらを返す）。
注記が枝の名（`master` 等）の時は、空の一時の repo で本家から `git fetch --depth=1` できれば良し。網を要する（CI の deps の job で流す）。
固定の action が古い Node（24 未満）で走る形（action.yml の `runs.using`）も外れ（runner は Node 20 の action を Node 24 で無理に
走らせて警告を出す）。composite は中の段の action も1段まで見る（P-10 の段1設計 決め92）。
"""
import re
import subprocess
import sys
import tempfile
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
WF = ROOT / ".github" / "workflows"
USES = re.compile(r"uses:\s*([A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+)(?:/[A-Za-z0-9_./-]+)?@([0-9a-f]{40})\s*#\s*(\S+)")
# action の道（owner/repo[/下の道]）と sha（固定の行）、composite の中の段の道と ref
SPEC = re.compile(r"uses:\s*([A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+(?:/[A-Za-z0-9_./-]+)?)@([0-9a-f]{40})")
STEP_USES = re.compile(r"^\s*-?\s*uses:\s*([A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+(?:/[A-Za-z0-9_./-]+)?)@([^\s#'\"]+)", re.M)
RUNTIME = re.compile(r"^\s*using:\s*['\"]?([A-Za-z0-9]+)", re.M)
MIN_NODE = 24


def fetch_text(url):
    """URL の字。無い（404）・読めない時は None。"""
    try:
        with urllib.request.urlopen(url, timeout=30) as r:
            return r.read().decode("utf-8", "replace")
    except (urllib.error.URLError, OSError):
        return None


def action_yml(spec, ref, fetch):
    """action.yml（無ければ action.yaml）の字。spec は owner/repo[/下の道]。"""
    parts = spec.split("/")
    base, sub = "/".join(parts[:2]), "/".join(parts[2:])
    for name in ("action.yml", "action.yaml"):
        text = fetch(f"https://raw.githubusercontent.com/{base}/{ref}/{sub + '/' if sub else ''}{name}")
        if text is not None:
            return text
    return None


def old_node(spec, ref, fetch=fetch_text, depth=0):
    """古い Node（24 未満）で走る action の一覧（`道@ref (nodeNN)`）。composite は中の段を1段まで見る。読めなければ外れ。"""
    text = action_yml(spec, ref, fetch)
    if text is None:
        return [f"{spec}@{ref} (action.yml unreadable)"]
    m = RUNTIME.search(text)
    using = m.group(1) if m else ""
    out = []
    n = re.fullmatch(r"node(\d+)", using)
    if n and int(n.group(1)) < MIN_NODE:
        out.append(f"{spec}@{ref} ({using})")
    if using == "composite" and depth < 1:
        for s, r in STEP_USES.findall(text):
            out += old_node(s, r, fetch, depth + 1)
    return out


def tag_commits(ls_remote_text):
    """{札の名: commit}。注釈つきの札は `^{}` の行（剥いた先）を、軽い札は札の行を使う。"""
    plain, peeled = {}, {}
    for line in ls_remote_text.splitlines():
        parts = line.split("\t")
        if len(parts) != 2 or not parts[1].startswith("refs/tags/"):
            continue
        sha, ref = parts[0].strip(), parts[1].strip()[len("refs/tags/"):]
        if ref.endswith("^{}"):
            peeled[ref[:-3]] = sha
        else:
            plain[ref] = sha
    return {name: peeled.get(name, sha) for name, sha in plain.items()}


def matches(sha, note, ls_remote_text):
    """sha が、注記の名の札か注記に `.` が続く名の札の commit であるか。"""
    for name, commit in tag_commits(ls_remote_text).items():
        if (name == note or name.startswith(note + ".")) and commit == sha:
            return True
    return False


def pins():
    """[(ファイル, 行, owner/repo, sha, 注記, 行の字)]"""
    out = []
    for f in sorted(WF.glob("*.yml")):
        for n, line in enumerate(f.read_text(encoding="utf-8").splitlines(), 1):
            m = USES.search(line)
            if m:
                out.append((f.name, n, m.group(1), m.group(2), m.group(3), line.strip()))
    return out


def fetchable(repo, sha):
    with tempfile.TemporaryDirectory() as d:
        subprocess.run(["git", "init", "-q", d], check=True)
        r = subprocess.run(["git", "-C", d, "fetch", "-q", "--depth=1", f"https://github.com/{repo}", sha], capture_output=True)
        return r.returncode == 0


def main():
    found = pins()
    cache, bad = {}, []
    for name, n, repo, sha, note, text in found:
        if note.startswith("v"):
            if repo not in cache:
                r = subprocess.run(["git", "ls-remote", "--tags", f"https://github.com/{repo}"], capture_output=True, text=True)
                cache[repo] = r.stdout if r.returncode == 0 else None
            if cache[repo] is None or not matches(sha, note, cache[repo]):
                bad.append(f"{name}:{n} {text}")
        elif not fetchable(repo, sha):
            bad.append(f"{name}:{n} {text}")
    for b in bad:
        print(f"PIN NOT A TAG COMMIT OF THE NOTE: {b}")
    # 走らせる Node の版（決め92）。同じ action と sha は1度だけ読む
    seen, old = set(), []
    for name, n, _repo, _sha, _note, text in found:
        m = SPEC.search(text)
        if not m or m.groups() in seen:
            continue
        seen.add(m.groups())
        for o in old_node(m.group(1), m.group(2)):
            old.append(f"{name}:{n} {o}")
    for o in old:
        print(f"ACTION RUNS ON AN OLD NODE (< {MIN_NODE}): {o}")
    print(f"pins: {len(found)}, bad: {len(bad)}, old node: {len(old)}")
    return 1 if bad or old else 0


if __name__ == "__main__":
    sys.exit(main())
