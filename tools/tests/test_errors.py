# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""T-L1-13（エラーの台帳の各事象）。

エラーの台帳（dev/errors.yaml）と試験の一致（第1章 10.3「台帳とテストの存在の一致」、第11章 8.1。P-13。計画 WP-3 (5)）。
台帳の各行の `test` は `crate::tests::（mod::）*fn` の形で、その関数が `dev/src/<crate>/src/tests.rs`（入れ子の `mod` を辿る）に
`#[test]` 付きで在ること。試験を書けない行は `（未。理由）` の形で理由を残す（0.12：穴は隠さない）。その数を報告する。
"""
import re
import unittest
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[2]
LEDGER = ROOT / "dev/errors.yaml"


def _tests_source(crate: str) -> str:
    p = ROOT / "dev/src" / crate.replace("_", "-") / "src" / "tests.rs"
    return p.read_text(encoding="utf-8") if p.exists() else ""


def _module_body(src: str, path: list[str]) -> str | None:
    """`mod a { mod b { … } }` を辿って本文を返す。無ければ None。"""
    body = src
    for name in path:
        m = re.search(r"(?:pub(?:\(crate\))? )?mod " + re.escape(name) + r"\s*\{", body)
        if not m:
            return None
        i = m.end()
        depth = 1
        j = i
        while depth and j < len(body):
            c = body[j]
            if c == "{":
                depth += 1
            elif c == "}":
                depth -= 1
            j += 1
        body = body[i : j - 1]
    return body


def test_exists(ref: str) -> bool:
    parts = ref.split("::")
    if len(parts) < 3 or parts[1] != "tests":
        return False
    crate, mods, fn = parts[0], parts[2:-1], parts[-1]
    body = _module_body(_tests_source(crate), mods)
    if body is None:
        return False
    return re.search(r"#\[test\]\s*(?:#\[[^\n]*\]\s*)*fn " + re.escape(fn) + r"\s*\(", body) is not None


class Errors(unittest.TestCase):
    def setUp(self):
        self.entries = yaml.safe_load(LEDGER.read_text(encoding="utf-8"))["entries"]

    def test_numbers_are_unique_and_kinds_valid(self):
        numbers = [e["number"] for e in self.entries]
        self.assertEqual(len(numbers), len(set(numbers)))
        for e in self.entries:
            self.assertIn(e["kind"], ("normal", "fault"), e["number"])
            self.assertRegex(e["number"], r"^[A-Z]{3}-\d{3}$")
            self.assertEqual(e["message_key"], f"err.{e['number']}")

    def test_every_row_names_an_existing_test_or_records_why_not(self):
        missing, unwritten = [], []
        for e in self.entries:
            if e.get("retired"):
                continue
            ref = str(e.get("test", "")).strip()
            if ref.startswith("（未"):
                unwritten.append(e["number"])
                continue
            if not test_exists(ref):
                missing.append(f"{e['number']}: {ref}")
        self.assertEqual(missing, [], f"台帳の test が見つからない {len(missing)} 件")
        # 書けない理由を残した行（隠さない）。増えたら理由を読む
        self.assertLessEqual(len(unwritten), 2, unwritten)

    def test_messages_exist_in_three_languages(self):
        import json

        for lang in ("ja", "en", "zh"):
            m = json.loads((ROOT / "i18n" / f"{lang}.json").read_text(encoding="utf-8"))
            for e in self.entries:
                if e.get("retired"):
                    continue
                for k in ("what", "safe", "next"):
                    self.assertIn(f"err.{e['number']}.{k}", m, f"{lang} {e['number']}")


if __name__ == "__main__":
    unittest.main()
