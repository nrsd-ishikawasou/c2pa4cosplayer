#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""文言の平易さの検査（第10章 2.7「言葉の平易さ」、第11章 8.1）。CI で i18n/<言語>.json の全文を見る。

規則：
- 1文の長さ：ja・zh は60字以内、en は30語以内（第10章 2.7 は「1文60字以内」。英語は語で数える）。
- 専門の語（鍵 `glossary.<名前>.term` の語）が本文に出る文言は、その用語集の項目（`glossary.<名前>.def`）があること。
- 略語を使わない：鍵 `abbreviations` 以外の本文に、表の語（下）を出さない。

  tools/plain_language.py [--max-ja 60] [--max-en 30]   違反を印字し、あれば 1 を返す
"""
import argparse
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
I18N = ROOT / "i18n"
LANGS = ("ja", "zh", "en")
# 画面に出してはいけない略語（第10章 2.7「略語は使わない」）。正式の語で書く。
ABBREVIATIONS = {
    "ja": ["認証局（CA）"],
    "zh": [],
    "en": [" approx.", " e.g.", " i.e.", " etc."],
}
SPLIT = re.compile(r"(?<=[。．！？!?\.])\s*")


def sentences(text, lang):
    # ICU の {…} と URL は長さに数えるが分割はしない（句点の無い URL は1文）
    for s in SPLIT.split(text):
        s = s.strip()
        if s:
            yield s


def length(s, lang):
    return len(s.split()) if lang == "en" else len(s)


def check(max_ja=60, max_en=30):
    problems = []
    for lang in LANGS:
        d = json.loads((I18N / f"{lang}.json").read_text(encoding="utf-8"))
        limit = max_en if lang == "en" else max_ja
        terms = {k[len("glossary."):-len(".term")]: v for k, v in d.items() if k.startswith("glossary.") and k.endswith(".term") and isinstance(v, str)}
        for key, text in d.items():
            if not isinstance(text, str):
                continue
            for s in sentences(text, lang):
                n = length(s, lang)
                if n > limit:
                    problems.append(f"{lang}: {key}: {n} > {limit}: {s[:40]}…")
            if not key.startswith("glossary."):
                for name, term in terms.items():
                    if term and term in text and f"glossary.{name}.def" not in d:
                        problems.append(f"{lang}: {key}: 専門の語「{term}」に用語集 glossary.{name}.def が無い")
            if key != "abbreviations":
                for ab in ABBREVIATIONS[lang]:
                    if ab in text:
                        problems.append(f"{lang}: {key}: 略語「{ab.strip()}」")
            # 使う略語は全部、略語の一覧（鍵 `abbr.<小文字>`。ヘルプ G-22 が示す）に展開と意味がある
            # （第10章 2.7「言葉の平易さ」、WCAG 3.1.4 の G62。ui の段1設計 決め201）
            if not key.startswith(("abbr.", "glossary.")):
                for token in abbreviations_in(text):
                    if f"abbr.{token.lower()}" not in d:
                        problems.append(f"{lang}: {key}: 略語「{token}」に略語の一覧 abbr.{token.lower()} が無い")
    return problems


# 略語の一覧に置かない大文字の語（略語でない物）：許可範囲の記号（G-10 の札が名と説明を並べる）、ファイルの名、
# ASN.1 の型の名、製品の名 Touch ID の一部
NOT_ABBREVIATIONS = {"P1", "P2", "A1", "A2", "A3", "README", "SHA256SUMS", "SEQUENCE", "ID"}
TOKEN = re.compile(r"(?<![A-Za-z])[A-Z][A-Z0-9]{1,}(?![A-Za-z])")


def abbreviations_in(text):
    """文言の中の略語（独り立ちの大文字2字以上の語）。差し込みの名 {…} と誤りの番号（例 TSA-003）は除く。"""
    t = re.sub(r"\{[^}]*\}", "", text)
    t = re.sub(r"\b[A-Z]{2,5}-\d{3}\b", "", t)
    return {m.group(0) for m in TOKEN.finditer(t)} - NOT_ABBREVIATIONS


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--max-ja", type=int, default=60)
    p.add_argument("--max-en", type=int, default=30)
    a = p.parse_args(argv)
    problems = check(a.max_ja, a.max_en)
    for x in problems:
        print(x)
    print(f"plain language: {len(problems)} problems")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
