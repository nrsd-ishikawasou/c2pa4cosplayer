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
ANSI = re.compile(r"\x1b\[[0-9;]*m")
FAILED = re.compile(r"^test (\S+) \.\.\. FAILED$", re.M)
RUNNING = re.compile(r"^\s+Running (?:unittests )?\S+ \((?:target/debug/deps/)?([a-z_]+)-[0-9a-f]+\)$", re.M)
# unittest -v：`test_x (tools.tests.test_dist.RealArtifacts.test_x) ... FAIL`（ERROR も赤）
UNITTEST = re.compile(r"^(\w+) \(([\w.]+)\) \.\.\. (?:FAIL|ERROR)$")
# WebdriverIO の spec reporter：`[0-1] FAILED in … - file:///…/03_export.e2e.ts`
WDIO = re.compile(r"^\[\d+-\d+\] FAILED in .* - file://.*/([\w.-]+\.e2e\.ts)$")
# vitest：` FAIL  tests/axe.test.ts > axe-core … > G21 has no axe violations`
VITEST = re.compile(r"^ FAIL  (\S+\.test\.ts) > (.+)$")


def known():
    out = {}
    for line in LIST.read_text(encoding="utf-8").splitlines():
        line = line.split("#", 1)[0].strip()
        if line:
            out[line] = True
    return out


def failures(log):
    """{crate::test}。3種の記録を1つの読み手で読む（第11章 8.1「設計どおりの赤」）：
    cargo test（`Running … (deps/<crate>-<hash>)` の見出しで crate を決める）、unittest -v（`unittest::<module.Class.test>`）、
    WebdriverIO（`e2e::<spec>.e2e.ts`）、vitest（`vitest::<file> > <名前>`）。"""
    found = set()
    crate = "?"
    for line in log.splitlines():
        line = ANSI.sub("", line.rstrip())
        m = RUNNING.match(line)
        if m:
            crate = m.group(1).replace("_", "-")
            continue
        m = FAILED.match(line)
        if m:
            found.add(f"{crate}::{m.group(1)}")
            continue
        m = UNITTEST.match(line)
        if m:
            found.add(f"unittest::{m.group(2)}")
            continue
        m = WDIO.match(line)
        if m:
            found.add(f"e2e::{m.group(1)}")
            continue
        m = VITEST.match(line)
        if m:
            found.add(f"vitest::{m.group(1)} > {m.group(2)}")
    return found


def main(argv=None):
    argv = argv if argv is not None else sys.argv[1:]
    if not argv:
        print(__doc__)
        return 2
    # 記録は何本でも（cargo test、unittest、vitest、WebdriverIO）
    log = "\n".join(Path(a).read_text(encoding="utf-8", errors="replace") for a in argv)
    red = failures(log)
    allowed = known()
    unexpected = sorted(r for r in red if r not in allowed)
    # 「通った」と言えるのは、その種類の記録（cargo test／unittest／e2e／vitest）が読んだ記録に含まれる時だけ
    kinds_seen = set()
    if RUNNING.search(log):
        kinds_seen.add("cargo")
    if re.search(r"^\w+ \([\w.]+\) \.\.\. (?:ok|FAIL|ERROR|skipped)", log, re.M):
        kinds_seen.add("unittest")
    if re.search(r"^\[\d+-\d+\] (?:PASSED|FAILED) in", log, re.M):
        kinds_seen.add("e2e")
    if re.search(r"^ (?:✓|×|FAIL|PASS) ", log, re.M) or "Test Files" in log:
        kinds_seen.add("vitest")

    def kind_of(entry):
        head = entry.split("::", 1)[0]
        return head if head in ("unittest", "e2e", "vitest") else "cargo"

    # unittest は `... ok` が出た物だけ通ったと言える（skipped は通っていない）
    unittest_ok = {f"unittest::{m.group(2)}" for m in re.finditer(r"^(\w+) \(([\w.]+)\) \.\.\. ok$", log, re.M)}
    passed_now = sorted(
        k
        for k in allowed
        if k not in red and kind_of(k) in kinds_seen and (kind_of(k) != "unittest" or k in unittest_ok)
    )
    for r in unexpected:
        print(f"UNEXPECTED RED: {r}")
    for k in passed_now:
        print(f"now green (remove from tools/known_red.txt): {k}")
    print(f"known red: {len(red & set(allowed))}, unexpected: {len(unexpected)}")
    return 1 if unexpected else 0


if __name__ == "__main__":
    sys.exit(main())
