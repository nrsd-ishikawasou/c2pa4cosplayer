# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""要件の追跡（計画 WP-11）：150件それぞれに満たし方があり、T-番号は 03 とコードの両方にある。"""
import importlib.util
import json
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent


def load():
    spec = importlib.util.spec_from_file_location("trace_requirements", ROOT / "tools/trace_requirements.py")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


class Requirements(unittest.TestCase):
    def test_150_requirements_each_have_a_way_to_be_met(self):
        tr = load()
        out = tr.trace()
        self.assertEqual(out["count"], 150, "概要設計書の要件は150件（試験設計書 02 の表）")
        self.assertEqual(out["problems"], [], "\n".join(out["problems"]))

    def test_generated_file_is_fresh(self):
        tr = load()
        out = tr.trace()
        cur = json.loads(tr.OUT.read_text(encoding="utf-8"))
        self.assertEqual(cur, out, "dev/generated/requirements.json が古い（tools/trace_requirements.py --write）")
