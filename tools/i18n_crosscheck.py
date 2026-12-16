#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""Rust（formatjs_icu_messageformat。core-common の `text`）と JavaScript（intl-messageformat。画面）が、同じ文言ファイルから同じ文を組むことを比べる
（第11章 4.2 の［要実測］、8.1）。対象は中心が組む定型の文 `core.*`（第10章 5）。3言語。

  tools/i18n_crosscheck.py        cargo test -p core-common i18n_crosscheck_dump（NRSD_I18N_OUT）→ node ui/scripts/i18n-crosscheck.mjs → 比べる
"""
import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
# 型つきの差し込み（{名, plural|select|date|number|time …}）。比べの値は1組だけで、その枝を通らない（P-10 の段1設計 決め87）
TYPED = re.compile(r"\{\s*[A-Za-z0-9_]+\s*,\s*([a-z]+)")


def typed_arguments(files):
    """言語 → 文言の辞書から、`core.*` の文の型つきの差し込みを「言語 鍵 型」の並びで返す。"""
    found = []
    for lang, d in files.items():
        for k, v in d.items():
            if k.startswith("core.") and isinstance(v, str):
                found += [f"{lang} {k} {m.group(1)}" for m in TYPED.finditer(v)]
    return sorted(found)


def main():
    files = {l: json.loads((ROOT / "i18n" / f"{l}.json").read_text(encoding="utf-8")) for l in ("ja", "zh", "en")}
    typed = typed_arguments(files)
    if typed:
        for t in typed:
            print(t)
        print("型つきの差し込みを使う core.* がある。比べの値がその枝（複数形・select・日付）を覆うよう、両側の値の組を足してから使う")
        return 1
    with tempfile.TemporaryDirectory() as d:
        rust = Path(d) / "rust.json"
        env = dict(os.environ, NRSD_I18N_OUT=str(rust), CARGO_TERM_COLOR="never")
        r = subprocess.run(["cargo", "test", "-p", "core-common", "i18n_crosscheck_dump"],
                           cwd=ROOT / "dev" / "src", env=env, capture_output=True, text=True)
        if r.returncode != 0 or not rust.exists():
            print(r.stdout[-2000:], r.stderr[-2000:])
            print("rust の試験 i18n_crosscheck_dump が走らなかった、または落ちた")
            return 1
        js = subprocess.run(["node", "scripts/i18n-crosscheck.mjs"], cwd=ROOT / "ui", capture_output=True, text=True)
        if js.returncode != 0:
            print(js.stdout[-2000:], js.stderr[-2000:])
            return 1
        a = json.loads(rust.read_text(encoding="utf-8"))
        b = json.loads(js.stdout)
        diffs = []
        for lang in ("ja", "zh", "en"):
            ka, kb = set(a.get(lang, {})), set(b.get(lang, {}))
            for k in sorted(ka | kb):
                if a[lang].get(k) != b[lang].get(k):
                    diffs.append(f"{lang} {k}: rust={a[lang].get(k)!r} js={b[lang].get(k)!r}")
        for x in diffs:
            print(x)
        n = sum(len(a[l]) for l in a)
        print(f"i18n crosscheck: {n} messages, {len(diffs)} differences")
        return 1 if diffs else 0


if __name__ == "__main__":
    sys.exit(main())
