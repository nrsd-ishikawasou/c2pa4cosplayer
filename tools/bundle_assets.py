#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""同梱の包みと TUF の root を、公開ページの源から殻の資源に写す（第8章 3.4「同梱の包み」、第9章 4.3）。

元は運営者ツールが写しに書いて commit する `site/reference/<版>/`（`nrsd-operator build`）と `site/tuf/`
（`1.root.json` は `nrsd-operator tuf-init`）。写す先は中心が読む形（`dev-bundle` の出力と同じ）：
  assets/reference/reference/<版>/   最新の版の包み（数の名のフォルダーの最大）
  assets/reference/tuf/              site/tuf/ の JSON の全部
  assets/tuf/root.json               site/tuf/1.root.json（中心は同梱の tuf/ の一番新しい root から始める）
前の3つは消してから写す（開発機の dev-bundle の試験用の root と混ぜない）。`assets/reference/.gitkeep` は残す。
元が無ければ終了コード2（正式版を試験用の root で組まない門）。`--zip` はリリースに置く写し（第8章 3.1）。

使い方：python3 tools/bundle_assets.py --site site --assets assets [--zip dist/<版>/reference-bundle-<版>.zip]
"""
import argparse
import shutil
import sys
import zipfile
from pathlib import Path

# 同じ元から同じバイトの zip にする（ZIP の時刻の下限）
ZIP_TIME = (1980, 1, 1, 0, 0, 0)


def fail(msg):
    print(f"bundle_assets: {msg}", file=sys.stderr)
    sys.exit(2)


def newest_version(reference):
    versions = [int(p.name) for p in reference.iterdir() if p.is_dir() and p.name.isdigit()] if reference.is_dir() else []
    if not versions:
        fail(f"{reference} に版のフォルダーが無い（nrsd-operator build）")
    v = max(versions)
    if not (reference / str(v) / "index.json").is_file():
        fail(f"{reference / str(v) / 'index.json'} が無い（nrsd-operator build）")
    return v


def files_under(d):
    return sorted(p for p in d.rglob("*") if p.is_file())


def write_zip(path, entries):
    path.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as z:
        for name, src in sorted(entries):
            info = zipfile.ZipInfo(name, ZIP_TIME)
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = 0o644 << 16
            z.writestr(info, src.read_bytes())


def bundle(site, assets, zip_path):
    site, assets = Path(site), Path(assets)
    root = site / "tuf" / "1.root.json"
    if not root.is_file():
        fail(f"{root} が無い（nrsd-operator tuf-init）")
    v = newest_version(site / "reference")
    ref_out = assets / "reference" / "reference"
    tuf_out = assets / "reference" / "tuf"
    root_out = assets / "tuf" / "root.json"
    for d in (ref_out, tuf_out):
        if d.exists():
            shutil.rmtree(d)
    if root_out.exists():
        root_out.unlink()
    shutil.copytree(site / "reference" / str(v), ref_out / str(v))
    tuf_out.mkdir(parents=True)
    metas = sorted(p for p in (site / "tuf").iterdir() if p.is_file() and p.suffix == ".json")
    for p in metas:
        shutil.copyfile(p, tuf_out / p.name)
    root_out.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(root, root_out)
    if zip_path:
        entries = [(f"reference/{v}/" + p.relative_to(ref_out / str(v)).as_posix(), p) for p in files_under(ref_out / str(v))]
        entries += [(f"tuf/{p.name}", p) for p in metas]
        entries.append(("root.json", root))
        write_zip(Path(zip_path), entries)
    print(f"bundled reference {v}, tuf {len(metas)} files")
    return v


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument("--site", required=True)
    p.add_argument("--assets", required=True)
    p.add_argument("--zip")
    a = p.parse_args(argv)
    bundle(a.site, a.assets, a.zip)
    return 0


if __name__ == "__main__":
    sys.exit(main())
