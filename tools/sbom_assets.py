#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""同梱の素材の部品表（CycloneDX 1.6）：素材の目録（REUSE.toml の nrsd- の鍵）と AppImage の実行部のハッシュの記録から作る
（第11章 6「CI がそこから部品表とライセンスの一覧に自動で加える」、第9章 DD-9-8。P-10 の段1設計 決め76）。

  tools/sbom_assets.py --reuse REUSE.toml --target <三つ組> --version <版> [--bundler-tools <記録>] -o <出力>

目録の注記のうち nrsd-kind を持つ物を部品にする（nrsd-target を持つ物は --target と同じ物だけ）。記録（sha256sum の行）の
各行は application の部品にする。時刻を入れず並びを揃えるので、同じ入力から同じバイトになる。
"""
import argparse
import json
import re
import sys
import uuid
from pathlib import Path

try:
    import tomllib
except ImportError:  # Python 3.10（Ubuntu 22.04 の容器）は tomli（同じ API。P-10 の段1設計 決め29）
    import tomli as tomllib

# CycloneDX 1.6 の部品の種類
KIND_TYPE = {"font": "file", "model": "machine-learning-model", "passwords": "data", "runtime": "library"}
APP = "c2pa4cosplayer"


def first_path(a):
    p = a.get("path")
    return p[0] if isinstance(p, list) else p


def asset_components(reuse_text, target):
    out = []
    for a in tomllib.loads(reuse_text).get("annotations", []):
        kind = a.get("nrsd-kind")
        if not kind or ("nrsd-target" in a and a["nrsd-target"] != target):
            continue
        path = first_path(a)
        c = {
            "type": KIND_TYPE.get(kind, "file"),
            "bom-ref": f"asset:{path}",
            "name": a.get("nrsd-name") or Path(path).name,
        }
        if a.get("nrsd-version"):
            c["version"] = a["nrsd-version"]
        if a.get("nrsd-sha256"):
            c["hashes"] = [{"alg": "SHA-256", "content": a["nrsd-sha256"]}]
        if a.get("SPDX-License-Identifier"):
            c["licenses"] = [{"expression": a["SPDX-License-Identifier"]}]
        if a.get("nrsd-source"):
            c["externalReferences"] = [{"type": "distribution", "url": a["nrsd-source"]}]
        c["properties"] = [{"name": "nrsd:kind", "value": kind}, {"name": "nrsd:path", "value": path}]
        out.append(c)
    return out


def bundler_components(text):
    out = []
    for line in text.splitlines():
        m = re.match(r"^([0-9a-f]{64})\s+\*?(.+)$", line.strip())
        if not m:
            continue
        name = m.group(2).strip()
        out.append({
            "type": "application",
            "bom-ref": f"bundler-tool:{name}",
            "name": Path(name).name,
            "hashes": [{"alg": "SHA-256", "content": m.group(1)}],
            "properties": [{"name": "nrsd:kind", "value": "bundler-tool"}, {"name": "nrsd:path", "value": name}],
        })
    return out


def build(reuse_text, target, version, bundler_text=None):
    comps = asset_components(reuse_text, target)
    if bundler_text is not None:
        comps += bundler_components(bundler_text)
    comps.sort(key=lambda c: c["bom-ref"])
    bom = {
        "bomFormat": "CycloneDX",
        "specVersion": "1.6",
        "version": 1,
        "metadata": {
            "component": {"type": "application", "bom-ref": APP, "name": APP, "version": version},
            "properties": [{"name": "nrsd:target", "value": target}],
        },
        "components": comps,
    }
    body = json.dumps(bom, ensure_ascii=False, sort_keys=True)
    bom["serialNumber"] = f"urn:uuid:{uuid.uuid5(uuid.NAMESPACE_URL, 'nrsd-sbom-assets:' + body)}"
    return bom


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument("--reuse", required=True)
    p.add_argument("--target", required=True)
    p.add_argument("--version", required=True)
    p.add_argument("--bundler-tools")
    p.add_argument("-o", "--out", required=True)
    a = p.parse_args(argv)
    bundler = Path(a.bundler_tools).read_text(encoding="utf-8") if a.bundler_tools else None
    bom = build(Path(a.reuse).read_text(encoding="utf-8"), a.target, a.version, bundler)
    out = Path(a.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(bom, ensure_ascii=False, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    print(f"sbom-assets: {len(bom['components'])} components ({a.target})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
