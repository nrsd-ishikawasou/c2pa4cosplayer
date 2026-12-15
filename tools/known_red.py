#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""設計どおり赤い試験（NRSD が置く物が無い間は落ちる試験）だけを CI で許す（第11章 8.1。CLAUDE の10手順：穴は失敗するテストとして残す）。

  cargo test --workspace --no-fail-fast 2>&1 | tee test.log
  tools/known_red.py test.log            一覧（tools/known_red.txt）に無い赤があれば 1、一覧にある物が通っていれば知らせる（一覧から消す）
`known_red.txt` の1行は `<crate>::<test の経路>  # 理由`。
組めない試験（`error: could not compile`）、FAILED を出さずに落ちた実行物（abort・signal）、cargo の誤りも赤に数える
（P-10 の段1設計 決め33）。GitHub Actions の中では、一覧に無い赤ごとに `::error` の注記を出す（決め32。ログは認証が無いと読めないが、
注記は公開の API で読める）。
"""
import collections
import os
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LIST = ROOT / "tools" / "known_red.txt"
ANSI = re.compile(r"\x1b\[[0-9;]*m")
# doc の試験の名は空白を含む（`src/lib.rs - f (line 3)`）
FAILED = re.compile(r"^test (.+?) \.\.\. FAILED$")
PASSED = re.compile(r"^test (.+?) \.\.\. ok$")
# 実行物の見出し。--manifest-path で根から流すと、道は今の場所からの相対（dev/src/target/…。Windows は \ と .exe）
RUNNING = re.compile(r"^\s+Running (?:unittests )?\S+ \((?:.*[/\\])?([A-Za-z0-9_]+)-[0-9a-f]+(?:\.exe)?\)$")
DOCTESTS = re.compile(r"^\s+Doc-tests (\S+)$")
# 落ちた試験の出力の塊（`---- <名> stdout ----` から、次の塊・`failures:`・`test result:` まで）
BLOCK = re.compile(r"^---- (.+?) stdout ----$")
BUILD_ERROR = re.compile(r"^error: could not compile (.+)$")
TARGET_FAILED = re.compile(r"^error: (?:doc)?test failed, to rerun pass `(.*)`$")
SUMMARY = re.compile(r"^error: \d+ targets? failed:$")
CARGO_ERROR = re.compile(r"^error(?:\[E\d+\])?: (.+)$")
RUSTC_LOCATION = re.compile(r"^\s*--> ")
# unittest -v：`test_x (tools.tests.test_dist.RealArtifacts.test_x) ... FAIL`（ERROR も赤）
UNITTEST = re.compile(r"^(\w+) \(([\w.]+)\) \.\.\. (?:FAIL|ERROR)$")
UNITTEST_OK = re.compile(r"^(\w+) \(([\w.]+)\) \.\.\. ok$")
UNITTEST_BLOCK = re.compile(r"^(?:FAIL|ERROR): (\w+) \(([\w.]+)\)$")
# WebdriverIO の spec reporter：`[0-1] FAILED in … - file:///…/03_export.e2e.ts`（行の頭は worker の印）
WORKER = re.compile(r"^\[(\d+-\d+)\] ?(.*)$")
WDIO = re.compile(r"^\[(\d+-\d+)\] FAILED in .* - file://.*/([\w.-]+\.e2e\.ts)$")
WDIO_OK = re.compile(r"^\[\d+-\d+\] PASSED in .* - file://.*/([\w.-]+\.e2e\.ts)$")
# spec の報告：全部の流れの後に `[<名> #<cid>] …` の前置きで出る（@wdio/cli の printReporters。P-10 の段1設計 決め41）。
# 失敗の部分は `<番号>) <suite> <試験>` の行から
REPORT = re.compile(r"^\[[^\[\]]*? #(\d+-\d+)\] ?(.*)$")
REPORT_FAILURE = re.compile(r"^\d+\) ")
# 記録を作る段が最後に書く命令の終了コード（`{ <命令> && st=0 || st=$?; echo "known_red-exit: $st"; } 2>&1 | tee <記録>`）
EXIT = re.compile(r"^known_red-exit: (\d+)$", re.M)
# vitest：` FAIL  tests/axe.test.ts > axe-core … > G21 has no axe violations`
VITEST = re.compile(r"^ FAIL  (\S+\.test\.ts) > (.+)$")
EXCERPT_LINES = 40
# 試験の出力の塊は全部を持ち（この行数まで）、読み終えた後に先頭と末尾に縮める（P-10 の段1設計 決め40 (b)）
BLOCK_CAP = 2000
# GitHub は注記の文を 4,096バイト（UTF-8）で切る。余白をとってこの長さに収める（決め47）
NOTE_BYTES = 4000
# @wdio/tauri-service の窓の状態の知らせ（焦点合わせを飛ばすだけ）。worker の行から、続く stack の行と一緒に除く（決め47）
WINDOW_WARN = re.compile(r"\bWARN tauri-service:window:")
# e2e が回さなかった確かめの記録（worker の前置きの後が `NOTICE `。ui の段1設計 決め205 (d)）。赤には数えず notice の注記に
NOTICE = re.compile(r"^\[\d+-\d+\] ?NOTICE (.+)$")


def fit(text, limit=NOTE_BYTES):
    """注記の文を UTF-8 で limit バイト以下にする：先頭の5行（合わせて limit の4分の1まで）と「…」と、入るだけの末尾の行。"""
    if len(text.encode("utf-8")) <= limit:
        return text
    lines = text.split("\n")
    head, used = [], 0
    for line in lines[:5]:
        n = len(line.encode("utf-8")) + 1
        if used + n > limit // 4:
            break
        head.append(line)
        used += n
    used += len("…".encode("utf-8")) + 1
    tail = []
    for line in reversed(lines[len(head) :]):
        n = len(line.encode("utf-8")) + 1
        if used + n > limit:
            if not tail:
                # 末尾の1行も入らなければ、その行の末尾の字だけ
                tail.append(line.encode("utf-8")[-(limit - used) :].decode("utf-8", "ignore"))
            break
        tail.append(line)
        used += n
    return "\n".join([*head, "…", *reversed(tail)])


def trim(lines):
    """長い抜き出しを、先頭の5行（panic の場所）と末尾の34行（落ちた試験と要約）にする。"""
    if len(lines) <= EXCERPT_LINES:
        return lines
    return [*lines[:5], "…", *lines[-34:]]


def known():
    out = {}
    for line in LIST.read_text(encoding="utf-8").splitlines():
        line = line.split("#", 1)[0].strip()
        if line:
            out[line] = True
    return out


def parse(log):
    """記録を1回読み、(赤, 通った印のある項, 項ごとの抜き出し) を返す。4種の記録（第11章 8.1「設計どおりの赤」）：
    cargo test（実行物の見出しで crate を決める。統合の試験は実行物の名）、unittest -v（`unittest::<module.Class.test>`）、
    WebdriverIO（`e2e::<spec>.e2e.ts`）、vitest（`vitest::<file> > <名前>`）。"""
    lines = [ANSI.sub("", raw.rstrip()) for raw in log.splitlines()]
    red, passed, excerpts = set(), set(), {}
    recent = collections.deque(maxlen=EXCERPT_LINES)
    # 今の実行物の直近の行（落ちた実行物の抜き出しに、落ちる前に標準誤りへ出た行を入れる。決め39）
    here = collections.deque(maxlen=EXCERPT_LINES)
    workers = collections.defaultdict(lambda: collections.deque(maxlen=EXCERPT_LINES))
    # tauri-service の窓の状態の WARN の後（その stack の行を除く間）の worker
    window_warn = set()
    # spec の報告の行（cid ごと）と、WebdriverIO の赤の項の cid（決め41）
    reports = collections.defaultdict(list)
    e2e_cid = {}
    crate = "?"
    failed_here = False
    block = None
    ublock = None

    def note(entry, text):
        red.add(entry)
        excerpts.setdefault(entry, list(text)[:EXCERPT_LINES])

    for i, line in enumerate(lines):
        if block is not None:
            if BLOCK.match(line) is None and line != "failures:" and not line.startswith("test result:"):
                if len(excerpts[block]) < BLOCK_CAP:
                    excerpts[block].append(line)
                continue
            block = None
        if ublock is not None:
            if line.startswith("=" * 10) or (line.startswith("-" * 10) and excerpts[ublock]):
                ublock = None
            else:
                if not line.startswith("-" * 10) and len(excerpts[ublock]) < BLOCK_CAP:
                    excerpts[ublock].append(line)
                continue
        recent.append(line)
        here.append(line)
        m = WORKER.match(line)
        if m:
            cid, text = m.group(1), m.group(2)
            if WINDOW_WARN.search(text):
                window_warn.add(cid)
            elif cid in window_warn and text.lstrip().startswith("at "):
                pass
            else:
                window_warn.discard(cid)
                workers[cid].append(text)
        m = RUNNING.match(line)
        if m or DOCTESTS.match(line):
            crate = (m.group(1) if m else DOCTESTS.match(line).group(1) + "-doc").replace("_", "-")
            failed_here = False
            here.clear()
            here.append(line)
            continue
        m = BLOCK.match(line)
        if m:
            block = f"{crate}::{m.group(1)}"
            excerpts[block] = []
            continue
        m = FAILED.match(line)
        if m:
            red.add(f"{crate}::{m.group(1)}")
            failed_here = True
            continue
        m = PASSED.match(line)
        if m:
            passed.add(f"{crate}::{m.group(1)}")
            continue
        m = BUILD_ERROR.match(line)
        if m:
            note(f"build::{m.group(1)}", recent)
            continue
        m = TARGET_FAILED.match(line)
        if m:
            if not failed_here:
                note(f"crash::{crate}", [*here, *lines[i + 1 : i + 5]])
            continue
        if SUMMARY.match(line):
            continue
        m = CARGO_ERROR.match(line)
        if m:
            # rustc の誤りの塊（次の行が ` --> file:行:桁`）は `could not compile` で数える
            nxt = next((x for x in lines[i + 1 : i + 3] if x.strip()), "")
            if not RUSTC_LOCATION.match(nxt):
                note(f"cargo::{m.group(1)[:120]}", [line, *lines[i + 1 : i + 5]])
            continue
        m = UNITTEST.match(line)
        if m:
            red.add(f"unittest::{m.group(2)}")
            continue
        m = UNITTEST_OK.match(line)
        if m:
            passed.add(f"unittest::{m.group(2)}")
            continue
        m = UNITTEST_BLOCK.match(line)
        if m:
            ublock = f"unittest::{m.group(2)}"
            excerpts[ublock] = []
            continue
        m = WDIO.match(line)
        if m:
            note(f"e2e::{m.group(2)}", workers[m.group(1)])
            e2e_cid[f"e2e::{m.group(2)}"] = m.group(1)
            continue
        m = REPORT.match(line)
        if m:
            if len(reports[m.group(1)]) < BLOCK_CAP:
                reports[m.group(1)].append(m.group(2))
            continue
        m = WDIO_OK.match(line)
        if m:
            passed.add(f"e2e::{m.group(1)}")
            continue
        m = VITEST.match(line)
        if m:
            red.add(f"vitest::{m.group(1)} > {m.group(2)}")
    # WebdriverIO の赤は、後で出た spec の報告の失敗の部分を抜き出しにする（無ければ worker の行のまま）
    for entry, cid in e2e_cid.items():
        report = reports.get(cid)
        if report:
            start = next((i for i, text in enumerate(report) if REPORT_FAILURE.match(text)), 0)
            excerpts[entry] = report[start:]
    return red, passed, {k: trim(v) for k, v in excerpts.items()}


def failures(log):
    """{crate::test}（赤の項の集まり）。"""
    return parse(log)[0]


def notices(log):
    """e2e の記録の `NOTICE` の行の文を、出た順に重ねずに返す（spec ごとの起動が同じ文を出す。ui の段1設計 決め205 (d)）。"""
    out = []
    for raw in log.splitlines():
        m = NOTICE.match(ANSI.sub("", raw.rstrip()))
        if m and m.group(1) not in out:
            out.append(m.group(1))
    return out


def escape(text, prop=False):
    """GitHub Actions の workflow commands の値の書き方（`%`・`\\r`・`\\n`、題などの属性は `:`・`,` も）。"""
    out = text.replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")
    if prop:
        out = out.replace(":", "%3A").replace(",", "%2C")
    return out


def annotate(entries, excerpts):
    """GitHub Actions の中でだけ、項ごとに `::error` の注記を1つ出す（1つの段に10まで、1つの job に50まで）。"""
    if os.environ.get("GITHUB_ACTIONS") != "true":
        return
    for entry in entries:
        body = "\n".join(excerpts.get(entry) or [entry]).strip("\n") or entry
        print(f"::error title={escape('UNEXPECTED RED ' + entry, prop=True)}::{escape(fit(body))}")


def utf8_stdout():
    """標準出力を UTF-8 に置き直す。Windows の Python はパイプへの出力を ANSI のコードページで書き、日本語の注記で
    落ちて注記を出さない（P-10 の段1設計 決め54）。置き直せない出力（試験の StringIO）はそのまま。注記を出す道具の
    main が始めに呼ぶ。"""
    reconfigure = getattr(sys.stdout, "reconfigure", None)
    if reconfigure is not None:
        reconfigure(encoding="utf-8", errors="replace")


def main(argv=None):
    utf8_stdout()
    argv = argv if argv is not None else sys.argv[1:]
    if not argv:
        print(__doc__)
        return 2
    # 記録は何本でも（cargo test、unittest、vitest、WebdriverIO）
    texts = [(Path(a).name, Path(a).read_text(encoding="utf-8", errors="replace")) for a in argv]
    red, passed, excerpts = parse("\n".join(text for _, text in texts))
    # 命令の終了コードが 0 でないのに、その記録から読める赤が無い（e2e が始まらない、cargo が組む前に落ちる。決め33 (f)）
    for name, text in texts:
        code = next((int(c) for c in EXIT.findall(text) if int(c) != 0), 0)
        if code and not parse(text)[0]:
            entry = f"exit::{name} {code}"
            red.add(entry)
            excerpts[entry] = [ANSI.sub("", x.rstrip()) for x in text.splitlines() if not EXIT.match(x)][-EXCERPT_LINES:]
    allowed = known()
    unexpected = sorted(r for r in red if r not in allowed)
    # 「通った」と言えるのは、その項が通った印（`test <名> ... ok`・unittest の `... ok`・e2e の PASSED）が記録にある時だけ
    passed_now = sorted(k for k in allowed if k in passed and k not in red)
    for r in unexpected:
        print(f"UNEXPECTED RED: {r}")
    annotate(unexpected, excerpts)
    for k in passed_now:
        print(f"now green (remove from tools/known_red.txt): {k}")
    for n in notices("\n".join(text for _, text in texts)):
        print(f"NOTICE: {n}")
        if os.environ.get("GITHUB_ACTIONS") == "true":
            print(f"::notice title=e2e::{escape(fit(n))}")
    print(f"known red: {len(red & set(allowed))}, unexpected: {len(unexpected)}")
    return 1 if unexpected else 0


if __name__ == "__main__":
    sys.exit(main())
