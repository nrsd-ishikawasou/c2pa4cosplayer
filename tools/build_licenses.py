#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""同梱するライセンスの一覧 assets/licenses.txt を作る（DD-11-9、第9章 6.2）。G-23 が NOTICE の後に出す。

入力：
  --cargo <file>      cargo-about の出力（dev/about.hbs の形）
  --ui <dir>          ui/（package-lock.json と node_modules。実行時の依存＝dev: true でない物）
  --reuse <file>      REUSE.toml（素材の注記。フォントは隣の OFL.txt の本文）
  --appimage-libs <file>  AppImage に同梱した共有の部品の一覧（1行1つ。CI が渡す。LGPL の表記）
  -o <file>           出力（既定 assets/licenses.txt）
"""
import argparse
import json
import sys
from pathlib import Path

try:
    import tomllib
except ImportError:  # Python 3.10（Ubuntu 22.04 の容器）は tomli（同じ API。P-10 の段1設計 決め29）
    import tomli as tomllib

LINE = "=" * 80


def npm_runtime_packages(ui_dir):
    """package-lock.json v3 の packages のうち dev でない物（名前, 版, license, LICENSE の本文）。"""
    lock = json.loads((Path(ui_dir) / "package-lock.json").read_text(encoding="utf-8"))
    out = []
    for key, v in lock.get("packages", {}).items():
        if not key or v.get("dev") or v.get("extraneous"):
            continue
        name = key.split("node_modules/")[-1]
        pdir = Path(ui_dir) / key
        lic = v.get("license")
        text = ""
        pj = pdir / "package.json"
        if pj.is_file():
            try:
                j = json.loads(pj.read_text(encoding="utf-8"))
                lic = lic or j.get("license") or ""
            except json.JSONDecodeError:
                pass
        for cand in sorted(pdir.glob("LICEN[CS]E*")) if pdir.is_dir() else []:
            if cand.is_file():
                text = cand.read_text(encoding="utf-8", errors="replace")
                break
        out.append((name, v.get("version", ""), str(lic or ""), text))
    out.sort()
    return out


def reuse_assets(reuse_path):
    """REUSE.toml の nrsd-kind の注記 → (名前, ライセンス, 著作権, 本文)。フォントは OFL.txt の本文。"""
    r = tomllib.loads(Path(reuse_path).read_text(encoding="utf-8"))
    root = Path(reuse_path).resolve().parent
    out = []
    for a in r.get("annotations", []):
        if "nrsd-kind" not in a:
            continue
        paths = a["path"] if isinstance(a["path"], list) else [a["path"]]
        lic = a.get("SPDX-License-Identifier", "")
        if isinstance(lic, list):
            lic = " AND ".join(lic)
        cr = a.get("SPDX-FileCopyrightText", "")
        if isinstance(cr, list):
            cr = "; ".join(cr)
        text = ""
        for p in paths[1:]:
            f = root / p
            if f.is_file() and f.name.upper().startswith("OFL"):
                text = f.read_text(encoding="utf-8", errors="replace")
        out.append((a.get("nrsd-name", paths[0]), lic, cr, text))
    return out


def mpl_sources(cargo_text):
    """cargo-about の出力（dev/about.hbs の形）の MPL-2.0 の節の「使う部品: <名> <版>, …」を [(名, 版)] にする。"""
    out = []
    lines = cargo_text.splitlines()
    for i, line in enumerate(lines):
        if line.strip().endswith("(MPL-2.0)") and i + 1 < len(lines) and lines[i + 1].startswith("使う部品: "):
            for item in lines[i + 1][len("使う部品: "):].split(", "):
                name, _, ver = item.strip().partition(" ")
                if name and ver:
                    out.append((name, ver))
    return out


def build(cargo_text, npm_pkgs, assets, appimage_libs):
    parts = [
        "c2pa4cosplayer に同梱する第三者の構成要素とライセンス / Third-party components and licenses / 随附的第三方组件与许可",
        "この一覧はリリースごとに自動で作られる（基本設計 第11章 DD-11-9、第9章 6.2）。",
        "",
        LINE,
        cargo_text.strip() or "（Rust の部品の一覧なし）",
        "",
    ]
    # MPL-2.0 の 3.2(a)：実行形式で配る時は源の入手の方法を知らせる（P-9 の段1設計 決め23。第11章 5.1 の個別の許し）
    mpl = mpl_sources(cargo_text)
    if mpl:
        parts += [LINE, "== MPL-2.0 の部品の源（MPL-2.0 の 3.2(a)。手を加えずに使い、源は次の場所から入手できます）"]
        parts += [f"- {name} {ver}: https://crates.io/crates/{name}/{ver}" for name, ver in mpl]
        parts.append("")
    parts += [
        LINE,
        "== 画面の部品（npm。実行時の依存）",
    ]
    for name, ver, lic, text in npm_pkgs:
        parts.append(f"- {name} {ver}: {lic or '（license の欄なし）'}")
    for name, ver, lic, text in npm_pkgs:
        if text:
            parts += ["", "-" * 80, f"{name} {ver} ({lic})", "", text.strip()]
    parts += ["", LINE, "== 同梱の素材（フォント・モデル・ONNX ランタイム。REUSE.toml）"]
    for name, lic, cr, text in assets:
        parts.append(f"- {name}: {lic}. {cr}")
    for name, lic, cr, text in assets:
        if text:
            parts += ["", "-" * 80, f"{name} ({lic})", "", text.strip()]
    parts += ["", LINE, "== Linux の AppImage に同梱する OS 由来の共有の部品（LGPL。第11章 5.1 の例外、第9章 6.2）"]
    parts.append(
        "これらは動的にリンクした共有の部品のままで同梱し、利用者が差し替えられます。対応するソース（Ubuntu 22.04 のソースの包み）は配布物と同じ場所（GitHub のリリースと香港のミラー）に置きます。"
    )
    if appimage_libs:
        parts += [f"- {l}" for l in appimage_libs]
    else:
        parts.append("（この配布物は AppImage ではないか、一覧が渡されていません）")
    return "\n".join(parts) + "\n"


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    root = Path(__file__).resolve().parent.parent
    p.add_argument("--cargo", required=True)
    p.add_argument("--ui", default=str(root / "ui"))
    p.add_argument("--reuse", default=str(root / "REUSE.toml"))
    p.add_argument("--appimage-libs")
    p.add_argument("-o", "--out", default=str(root / "assets/licenses.txt"))
    a = p.parse_args(argv)
    libs = []
    if a.appimage_libs:
        libs = [l.strip() for l in Path(a.appimage_libs).read_text(encoding="utf-8").splitlines() if l.strip()]
    text = build(Path(a.cargo).read_text(encoding="utf-8"), npm_runtime_packages(a.ui), reuse_assets(a.reuse), libs)
    Path(a.out).write_text(text, encoding="utf-8")
    print(f"{a.out}: {len(text)} bytes")
    return 0


if __name__ == "__main__":
    sys.exit(main())
