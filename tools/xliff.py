#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""文言ファイル（i18n/<言語>.json。鍵 → ICU MessageFormat の文）と XLIFF 2.1 の往復（第10章 5、第11章 4.1・8.1）。

  tools/xliff.py export <言語> [-o <出力.xlf>]   i18n/ja.json を source、i18n/<言語>.json を target にした XLIFF 2.1 を書く
  tools/xliff.py import <入力.xlf> [-o <出力.json>] XLIFF の target を鍵 → 文の JSON に戻す（鍵の並びは source の JSON と同じ）
  tools/xliff.py roundtrip                       3言語を export → import して元の JSON と同じであることを確かめる（CI）

XLIFF 2.1（OASIS）：<xliff version="2.1" srcLang="ja" trgLang="…"> / <file id> / <unit id="鍵"> / <segment><source/><target/>。
ICU の `{…}` はそのまま文に置く（翻訳者が守る印として <mrk> にはしない。往復で同じ文字列になることが先）。
translate-toolkit は XLIFF 1.2 までなので自前で書く（第11章 4.1 の候補は退けた）。
"""
import argparse
import json
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
I18N = ROOT / "i18n"
NS = "urn:oasis:names:tc:xliff:document:2.0"
LANGS = ("ja", "zh", "en")
SOURCE_LANG = "ja"


def load(lang):
    return json.loads((I18N / f"{lang}.json").read_text(encoding="utf-8"))


def export_xliff(lang, source=None, target=None):
    source = source if source is not None else load(SOURCE_LANG)
    target = target if target is not None else load(lang)
    ET.register_namespace("", NS)
    xliff = ET.Element(f"{{{NS}}}xliff", {"version": "2.1", "srcLang": SOURCE_LANG, "trgLang": lang})
    f = ET.SubElement(xliff, f"{{{NS}}}file", {"id": f"i18n-{lang}", "original": f"i18n/{lang}.json"})
    for key, src in source.items():
        if not isinstance(src, str):
            continue
        unit = ET.SubElement(f, f"{{{NS}}}unit", {"id": key})
        seg = ET.SubElement(unit, f"{{{NS}}}segment")
        s = ET.SubElement(seg, f"{{{NS}}}source")
        s.text = src
        t = ET.SubElement(seg, f"{{{NS}}}target")
        t.text = target.get(key, "")
    ET.indent(xliff, space="  ")
    return '<?xml version="1.0" encoding="UTF-8"?>\n' + ET.tostring(xliff, encoding="unicode") + "\n"


def import_xliff(text):
    root = ET.fromstring(text)
    if root.tag != f"{{{NS}}}xliff" or root.get("version") != "2.1":
        raise SystemExit("XLIFF 2.1 ではない")
    out = {}
    for unit in root.iter(f"{{{NS}}}unit"):
        key = unit.get("id")
        seg = unit.find(f"{{{NS}}}segment")
        t = seg.find(f"{{{NS}}}target") if seg is not None else None
        out[key] = (t.text if t is not None and t.text is not None else "")
    return root.get("trgLang"), out


def roundtrip(langs=LANGS):
    """export → import が元の JSON（文字列の鍵だけ）と同じこと。違う鍵の一覧を返す。"""
    bad = []
    source = load(SOURCE_LANG)
    for lang in langs:
        orig = {k: v for k, v in load(lang).items() if isinstance(v, str)}
        trg, back = import_xliff(export_xliff(lang, source, orig))
        if trg != lang:
            bad.append(f"{lang}: trgLang {trg}")
        for k in orig:
            if k not in source:
                bad.append(f"{lang}: {k} は ja に無い")
            elif back.get(k) != orig[k]:
                bad.append(f"{lang}: {k}")
        for k in source:
            if isinstance(source[k], str) and k not in orig:
                bad.append(f"{lang}: {k} が無い（ja にはある）")
    return bad


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(dest="cmd", required=True)
    e = sub.add_parser("export")
    e.add_argument("lang", choices=LANGS)
    e.add_argument("-o")
    i = sub.add_parser("import")
    i.add_argument("xlf")
    i.add_argument("-o")
    sub.add_parser("roundtrip")
    a = p.parse_args(argv)
    if a.cmd == "export":
        text = export_xliff(a.lang)
        if a.o:
            Path(a.o).write_text(text, encoding="utf-8")
        else:
            sys.stdout.write(text)
    elif a.cmd == "import":
        _, d = import_xliff(Path(a.xlf).read_text(encoding="utf-8"))
        text = json.dumps(d, ensure_ascii=False, indent=2) + "\n"
        if a.o:
            Path(a.o).write_text(text, encoding="utf-8")
        else:
            sys.stdout.write(text)
    else:
        bad = roundtrip()
        for b in bad:
            print(b)
        print(f"roundtrip: {len(bad)} differences")
        return 1 if bad else 0
    return 0


if __name__ == "__main__":
    sys.exit(main())
