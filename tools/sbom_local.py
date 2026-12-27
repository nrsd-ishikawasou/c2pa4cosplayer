#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""cargo-cyclonedx の部品表から組む機械の道を除き、手で直して置く外の部品に出どころを書く（P-10 の段1設計 決め98）。

cargo-cyclonedx 0.5.10 は path の部品（workspace の crate、dev/vendor の直した写し）の purl の download_url と bom-ref に、
組む機械の道（`file:///<道>`、`path+file:///<道>#<版>`）を書く。
(a) その道を repo の根からの道にし、`<repo の URL>/tree/<commit>/<道>` に替える（頭の部品の `download_url=file://.` は --top の
    道）。依りの節の `ref`・`dependsOn` を同じ対応で替える。
(b) dev/vendor/vendored.toml の crate（名・版・道が合う物）に CycloneDX の pedigree（ancestors に crates.io の purl と .crate の
    SHA-256、notes に直したファイル）を足す（core-common の段1設計 決め57）。
(c) 替えた後に `file://` が残れば落とす。
Windows の runner の道（`file:///D:/a/…` と `D:\\a\\…`）も同じに読む。
使い方：python3 tools/sbom_local.py <部品表.json> --repo <https://github.com/<owner>/<repo>> --commit <sha> --top <頭の crate の道>
        [--root <repo の根>]
"""
import argparse
import json
import re
import sys
import tomllib
import urllib.parse
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from known_red import utf8_stdout  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
DRIVE =re.compile(r"^/?([A-Za-z]):[/\\]")


def norm(p):
    """道を比べる形に（逆斜線を斜線に、Windows の頭の「/D:/」「D:\\」を「d:/」に、末尾の斜線を除く）。"""
    p = p.replace("\\", "/")
    m = DRIVE.match(p)
    if m:
        p = m.group(1).lower() + ":/" + p[m.end():]
    return p.rstrip("/")


def rel_of(url_path, root):
    """`file://` の後の道（% で逃がした形）→ repo の根からの道。根の外なら None。"""
    p = norm(urllib.parse.unquote(url_path))
    r = norm(str(root))
    if p == r:
        return ""
    if p.startswith(r + "/"):
        return p[len(r) + 1:]
    return None


def components(bom):
    """頭の部品と、部品の木の全部（入れ子も）。"""
    stack = [bom.get("metadata", {}).get("component")] + list(bom.get("components", []))
    while stack:
        c = stack.pop()
        if isinstance(c, dict):
            yield c
            stack.extend(c.get("components", []))


def vendored_crates(root):
    p = root / "dev" / "vendor" / "vendored.toml"
    return tomllib.loads(p.read_text(encoding="utf-8")).get("crate", []) if p.exists() else []


def process(bom, root, repo, commit, top, vendored=None):
    """部品表を書き換え、誤りの文の並びを返す。`root` は道を読む根、`vendored` は記録（既定はこの repo の vendored.toml）。"""
    base = f"{repo.rstrip('/')}/tree/{commit}"
    errors, refmap = [], {}
    if vendored is None:
        vendored = vendored_crates(ROOT)
    for c in components(bom):
        rel = None
        # purl は `pkg:<型>/<名>@<版>?<限定子>#<下の道>`（実行物の部品は `#src/main.rs` を持つ）
        purl, hsep, subpath = c.get("purl", "").partition("#")
        head, sep, query = purl.partition("?")
        if sep:
            quals = []
            for q in query.split("&"):
                k, _, v = q.partition("=")
                if k == "download_url" and v.startswith("file://"):
                    path = v[len("file://"):]
                    rel = top if path == "." else rel_of(path, root)
                    if rel is None:
                        errors.append(f"{c.get('name')}: purl の道 {v} が repo の外")
                        quals.append(q)
                        continue
                    v = f"{base}/{rel}" if rel else base
                quals.append(f"{k}={v}")
            c["purl"] = f"{head}?{'&'.join(quals)}{hsep}{subpath}"
        ref = c.get("bom-ref", "")
        if ref.startswith("path+file://"):
            path, _, frag = ref[len("path+file://"):].partition("#")
            r = rel_of(path, root)
            if r is None:
                errors.append(f"{c.get('name')}: bom-ref の道 {ref} が repo の外")
            else:
                new = f"path+{base}/{r}#{frag}" if r else f"path+{base}#{frag}"
                refmap[ref] = new
                c["bom-ref"] = new
        for v in vendored:
            if (c.get("name"), c.get("version"), rel) == (v["name"], v["version"], v["path"]):
                c["pedigree"] = {
                    "ancestors": [{
                        "type": "library",
                        "name": v["name"],
                        "version": v["version"],
                        "purl": f"pkg:cargo/{v['name']}@{v['version']}",
                        "hashes": [{"alg": "SHA-256", "content": v["crate_sha256"]}],
                    }],
                    "notes": (f"crates.io {v['name']} {v['version']} (.crate SHA-256 {v['crate_sha256']}) vendored at "
                              f"{v['path']} with patched files: {', '.join(v.get('patched', []))} "
                              f"(dev/vendor/vendored.toml; {v.get('reason', '')})"),
                }
    for d in bom.get("dependencies", []):
        d["ref"] = refmap.get(d.get("ref"), d.get("ref"))
        if "dependsOn" in d:
            d["dependsOn"] = [refmap.get(x, x) for x in d["dependsOn"]]
    if "file://" in json.dumps(bom, ensure_ascii=False):
        errors.append("替えた後も file:// が残る（組む機械の道を出さない）")
    return errors


def main(argv=None):
    utf8_stdout()
    ap = argparse.ArgumentParser()
    ap.add_argument("sbom")
    ap.add_argument("--repo", required=True)
    ap.add_argument("--commit", required=True)
    ap.add_argument("--top", required=True)
    ap.add_argument("--root", default=str(ROOT))
    a = ap.parse_args(argv)
    path = Path(a.sbom)
    bom = json.loads(path.read_text(encoding="utf-8"))
    errors = process(bom, Path(a.root), a.repo, a.commit, a.top)
    for e in errors:
        print(f"::error title=sbom-local::{e}", file=sys.stderr)
    if errors:
        return 1
    path.write_text(json.dumps(bom, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    return 0


if __name__ == "__main__":
    sys.exit(main())
