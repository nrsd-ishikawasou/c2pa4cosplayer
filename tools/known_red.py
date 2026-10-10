#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""設計どおり赤い試験（NRSD が置く物が無い間は落ちる試験）だけを CI で許す（第11章 8.1。CLAUDE の10手順：穴は失敗するテストとして残す）。

  cargo test --workspace --no-fail-fast 2>&1 | tee test.log
  tools/known_red.py test.log            一覧（tools/known_red.txt）に無い赤があれば 1、一覧にある物が通っていれば知らせる（一覧から消す）
`known_red.txt` の1行は `<crate>::<test の経路>  # 理由`。
"""
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LIST = ROOT / "tools" / "known_red.txt"
FAILED = re.compile(r"^test (\S+) \.\.\. FAILED$", re.M)
RUNNING = re.compile(r"^\s+Running (?:unittests )?\S+ \((?:target/debug/deps/)?([a-z_]+)-[0-9a-f]+\)$", re.M)


def known():
    out = {}
    for line in LIST.read_text(encoding="utf-8").splitlines():
        line = line.split("#", 1)[0].strip()
        if line:
            out[line] = True
    return out


def failures(log):
    """{crate::test}。`Running … (deps/<crate>-<hash>)` の見出しで crate を決める。"""
    found = set()
    crate = "?"
    for line in log.splitlines():
        m = RUNNING.match(line)
        if m:
            crate = m.group(1).replace("_", "-")
            continue
        m = FAILED.match(line)
        if m:
            found.add(f"{crate}::{m.group(1)}")
    return found


def main(argv=None):
    argv = argv if argv is not None else sys.argv[1:]
    if len(argv) != 1:
        print(__doc__)
        return 2
    log = Path(argv[0]).read_text(encoding="utf-8", errors="replace")
    red = failures(log)
    allowed = known()
    unexpected = sorted(r for r in red if r not in allowed)
    passed_now = sorted(k for k in allowed if k not in red)
    for r in unexpected:
        print(f"UNEXPECTED RED: {r}")
    for k in passed_now:
        print(f"now green (remove from tools/known_red.txt): {k}")
    print(f"known red: {len(red & set(allowed))}, unexpected: {len(unexpected)}")
    return 1 if unexpected else 0


if __name__ == "__main__":
    sys.exit(main())
