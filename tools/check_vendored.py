#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""手で直して置く外の部品（dev/vendor/vendored.toml）の確かめ（core-common の段1設計 決め57）。

既定（手元・道具の試験）：記録の crate ごとに
  (i)   置き場のファイルの集まりが `<path>.sha256`（.crate の中の全部のファイルの上流の SHA-256）と同じ、
  (ii)  `patched` に無いファイルは SHA-256 が上流と同じで、在るファイルは違う、
  (iii) 3つの manifest の `[patch.crates-io]` がその名を置き場で差し替える、
  (iv)  3つの Cargo.lock のその名の項が記録の版で、source を持たない（差し替えが効いている）。
--fetch：static.crates.io の .crate を取り、SHA-256 が `crate_sha256` で、中の各ファイルが `<path>.sha256` と同じ事（記録の
  上流の値の出どころ）。
--advisories：GitHub の API で rustsec/advisory-db の `crates/<名>` を引き（404 は勧告なし）、在る ID が全部
  `reviewed_advisories` に在る事（cargo-deny は source の無い部品の勧告を照らさない。0.20.2 の advisories/helpers/db.rs 218行）。
  環境の GITHUB_TOKEN があれば渡す。
使い方：python3 tools/check_vendored.py [--root <repo>] [--fetch] [--advisories]
"""
import argparse
import hashlib
import io
import json
import os
import sys
import tarfile
import time
import tomllib
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MANIFESTS = ["dev/src/Cargo.toml", "dev/src/app-tauri/Cargo.toml", "dev/src/app-operator-tauri/Cargo.toml"]
RECORD = "dev/vendor/vendored.toml"
# 外への頼みに作り手の名を載せない（一般の名）
USER_AGENT = "vendored-crate-check/1"


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def crates(root):
    return tomllib.loads((root / RECORD).read_text(encoding="utf-8")).get("crate", [])


def upstream_hashes(root, c):
    """`<path>.sha256`（sha256sum の形）→ {道: SHA-256}。"""
    out = {}
    for line in (root / (c["path"] + ".sha256")).read_text(encoding="utf-8").splitlines():
        if line.strip():
            h, p = line.split("  ", 1)
            out[p] = h
    return out


def check_tree(root, c):
    errors = []
    up = upstream_hashes(root, c)
    d = root / c["path"]
    have = {p.relative_to(d).as_posix(): p for p in d.rglob("*") if p.is_file()}
    patched = set(c.get("patched", []))
    for p in sorted(set(up) - set(have)):
        errors.append(f"{c['name']}: {p} が置き場に無い")
    for p in sorted(set(have) - set(up)):
        errors.append(f"{c['name']}: {p} は上流の .crate に無い（足した物）")
    for p in sorted(patched - set(up)):
        errors.append(f"{c['name']}: patched の {p} は上流の .crate に無い")
    for p in sorted(set(up) & set(have)):
        same = sha256(have[p].read_bytes()) == up[p]
        if p in patched and same:
            errors.append(f"{c['name']}: {p} は直したと記録したが上流と同じ")
        if p not in patched and not same:
            errors.append(f"{c['name']}: {p} が上流と違う（直したなら patched に書く）")
    return errors


def check_patch_and_lock(root, c):
    errors = []
    want = (root / c["path"]).resolve()
    for m in MANIFESTS:
        mp = root / m
        entry = tomllib.loads(mp.read_text(encoding="utf-8")).get("patch", {}).get("crates-io", {}).get(c["name"])
        if not isinstance(entry, dict) or "path" not in entry:
            errors.append(f"{m}: [patch.crates-io] に {c['name']} の path が無い")
        elif (mp.parent / entry["path"]).resolve() != want:
            errors.append(f"{m}: [patch.crates-io] の {c['name']} が {c['path']} を指さない")
        lock = tomllib.loads((mp.parent / "Cargo.lock").read_text(encoding="utf-8"))
        pkgs = [p for p in lock.get("package", []) if p.get("name") == c["name"]]
        if [p.get("version") for p in pkgs] != [c["version"]] or any("source" in p for p in pkgs):
            got = [(p.get("version"), p.get("source", "path")) for p in pkgs]
            errors.append(f"{mp.parent.relative_to(root).as_posix()}/Cargo.lock: {c['name']} の項が {got}（{c['version']} の差し替え1つのはず）")
    return errors


def fetch_bytes(url, headers=None, tries=3, wait=10):
    """取る。網の一時の落ちは間を置いて3度まで試す（HTTP の答え（404 等）はそのまま返す）。"""
    req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT, **(headers or {})})
    for i in range(tries):
        try:
            with urllib.request.urlopen(req, timeout=60) as r:
                return r.read()
        except urllib.error.HTTPError:
            raise
        except (urllib.error.URLError, TimeoutError, ConnectionError):
            if i == tries - 1:
                raise
            time.sleep(wait)


def check_fetch(root, c, fetch=fetch_bytes):
    """.crate を取り直し、SHA-256 と中のファイルの SHA-256 を記録と照らす。"""
    data = fetch(f"https://static.crates.io/crates/{c['name']}/{c['name']}-{c['version']}.crate")
    if sha256(data) != c["crate_sha256"]:
        return [f"{c['name']}: 取った .crate の SHA-256 {sha256(data)} が記録の {c['crate_sha256']} と違う"]
    prefix = f"{c['name']}-{c['version']}/"
    got = {}
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as tf:
        for m in tf.getmembers():
            if m.isfile() and m.name.startswith(prefix):
                got[m.name[len(prefix):]] = sha256(tf.extractfile(m).read())
    up = upstream_hashes(root, c)
    diff = sorted(p for p in set(got) | set(up) if got.get(p) != up.get(p))
    return [f"{c['name']}: .sha256 の記録が .crate の中身と違う：{diff[:10]}"] if diff else []


def check_advisories(c, fetch=fetch_bytes, token=None):
    """RustSec の勧告のうち、見ていない物を返す（404 は勧告なし）。"""
    headers = {"Accept": "application/vnd.github+json"}
    if token:
        headers["Authorization"] = f"Bearer {token}"
    url = f"https://api.github.com/repos/rustsec/advisory-db/contents/crates/{c['name']}"
    try:
        items = json.loads(fetch(url, headers))
    except urllib.error.HTTPError as e:
        e.close()
        if e.code == 404:
            return []
        raise
    ids = sorted(i["name"][: -len(".md")] for i in items if i.get("name", "").endswith(".md"))
    unseen = [i for i in ids if i not in c.get("reviewed_advisories", [])]
    if unseen:
        return [f"{c['name']}: RustSec の勧告 {unseen} を見ていない（当たらなければ vendored.toml の reviewed_advisories に足し、当たれば直す）"]
    return []


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", default=str(ROOT))
    ap.add_argument("--fetch", action="store_true")
    ap.add_argument("--advisories", action="store_true")
    a = ap.parse_args(argv)
    root = Path(a.root)
    errors = []
    for c in crates(root):
        errors += check_tree(root, c)
        errors += check_patch_and_lock(root, c)
        if a.fetch:
            errors += check_fetch(root, c)
        if a.advisories:
            errors += check_advisories(c, token=os.environ.get("GITHUB_TOKEN"))
    for e in errors:
        print(f"::error title=check-vendored::{e}" if os.environ.get("GITHUB_ACTIONS") == "true" else e)
    print(f"vendored: {len(crates(root))} crate(s), {len(errors)} problem(s)")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
