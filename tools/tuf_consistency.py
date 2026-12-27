#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""公開する TUF の targets と、包み・配布物の一致（第11章 8.1「公開する TUF のメタデータの整合」。P-10 の段1設計 決め78）。

  tools/tuf_consistency.py --site site --repo <owner/repo> [--sums-dir <dir>]

`site/tuf/` の一番新しい委任 `reference`（N.reference.json）の target ごとに `site/<名>` の長さと SHA-256 が合い、
委任 `release`（N.release.json）の target `dist/<名>` ごとに、target の `custom.version` の版の GitHub のリリースの
SHA256SUMS に `<名>` の行が在って SHA-256 が合う事を見る。合わなければ 1（CI では `::error` の注記）。委任が無い間
（tuf-init の前）は 0。`--sums-dir` は試験の見本（`<dir>/<版>/SHA256SUMS`）。
SHA256SUMS の読みは共通の口 http_get（一時の落ちを試し直す）で、読めない時は訳を外れの文に添える（P-10 の段1設計 決め115）。
"""
import argparse
import hashlib
import json
import os
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import http_get  # noqa: E402
from known_red import escape, utf8_stdout  # noqa: E402


def latest_role(tuf, role):
    best = None
    for p in tuf.glob(f"*.{role}.json"):
        n = p.name.split(".", 1)[0]
        if n.isdigit() and (best is None or int(n) > best[0]):
            best = (int(n), p)
    return best[1] if best else None


def targets_of(path):
    return json.loads(path.read_text(encoding="utf-8")).get("signed", {}).get("targets", {})


def sha256_file(p):
    h = hashlib.sha256()
    with open(p, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def parse_sums(text):
    out = {}
    for line in text.splitlines():
        m = re.match(r"^([0-9a-f]{64})\s+\*?(.+)$", line.strip())
        if m:
            out[m.group(2).strip()] = m.group(1)
    return out


def sums_for(version, repo, sums_dir, cache):
    """(SHA256SUMS の表か None, 読めない訳)。"""
    if version in cache:
        return cache[version]
    why = ""
    if sums_dir:
        p = Path(sums_dir) / version / "SHA256SUMS"
        text = p.read_text(encoding="utf-8") if p.is_file() else None
        if text is None:
            why = "no SHA256SUMS under --sums-dir"
    else:
        url = f"https://github.com/{repo}/releases/download/v{version}/SHA256SUMS"
        try:
            text = http_get.get(url, user_agent="tuf-consistency/1", timeout=30).decode("utf-8", "replace")
        except http_get.ERRORS as e:
            text, why = None, http_get.reason(e)
    cache[version] = (parse_sums(text) if text is not None else None, why)
    return cache[version]


def problems(site, repo, sums_dir=None):
    site = Path(site)
    tuf = site / "tuf"
    out = []
    ref = latest_role(tuf, "reference")
    if ref:
        for name, t in sorted(targets_of(ref).items()):
            f = site / name
            want = t.get("hashes", {}).get("sha256")
            if not f.is_file():
                out.append(f"{ref.name}: {name} is missing under site/")
            elif f.stat().st_size != t.get("length") or sha256_file(f) != want:
                out.append(f"{ref.name}: {name} differs from the signed length/sha256")
    rel = latest_role(tuf, "release")
    if rel:
        cache = {}
        for name, t in sorted(targets_of(rel).items()):
            version = (t.get("custom") or {}).get("version")
            if not version:
                out.append(f"{rel.name}: {name} has no custom.version")
                continue
            sums, why = sums_for(version, repo, sums_dir, cache)
            base = name.split("/", 1)[1] if name.startswith("dist/") else name
            if sums is None:
                out.append(f"{rel.name}: SHA256SUMS of v{version} could not be read ({why})")
            elif sums.get(base) != t.get("hashes", {}).get("sha256"):
                out.append(f"{rel.name}: {name} (v{version}) differs from the release SHA256SUMS")
    return out, bool(ref or rel)


def main(argv=None):
    utf8_stdout()
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--site", required=True)
    p.add_argument("--repo", required=True)
    p.add_argument("--sums-dir")
    a = p.parse_args(argv)
    bad, any_role = problems(a.site, a.repo, a.sums_dir)
    if not any_role:
        print("tuf consistency: no delegated roles yet (before tuf-init)")
        return 0
    if bad:
        msg = "tuf consistency: " + "; ".join(bad)
        print(f"::error title=TUF CONSISTENCY::{escape(msg)}" if os.environ.get("GITHUB_ACTIONS") == "true" else msg)
        return 1
    print("tuf consistency: the signed targets match the bundle and the release files")
    return 0


if __name__ == "__main__":
    sys.exit(main())
