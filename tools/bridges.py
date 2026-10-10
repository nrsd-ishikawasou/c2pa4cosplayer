#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""境界の一覧（dev/docs/jp/ブロック/app-client.md の「橋」の表）から、画面が呼べる命令の一覧を生成し、
画面（ui/src/lib/api.ts の COMMANDS）と殻（dev/src/app-tauri/src/commands.rs の generate_handler!）と照らす（第1章 6.2、第11章 8.1。P-13）。

  tools/bridges.py            dev/generated/commands.json を書く
  tools/bridges.py --check    書かずに、生成物・画面・殻の3つが同じ集合かを見る（CI。違えば 1）

表の読み方：1行 = |B-番号|`命令`、`命令(引数)`、`a_b`／`c`（a_c の略）、`templates_*`（接頭辞）|画面|由来|。
B-294（知らせ）と B-295（起動時の値）は命令ではなく events / startup として別に持つ。
型（引数・返り）は表に機械で書かれていないので生成しない（ui/src/lib/types.ts と app-client の Rust の型を手で保ち、
命令名の集合と許可の一覧だけをここで照らす。P-13 段1設計）。
"""
import argparse
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PAGE = ROOT / "dev/docs/jp/ブロック/app-client.md"
OUT = ROOT / "dev/generated/commands.json"
UI_API = ROOT / "ui/src/lib/api.ts"
HANDLER = ROOT / "dev/src/app-tauri/src/commands.rs"

ROW = re.compile(r"^\|(B-\d{3})\|(.*?)\|(.*?)\|(.*?)\|$")
CODE = re.compile(r"`([^`]+)`")


def expand(cell):
    """命令の欄 → (names, patterns)。`a`／`b` は a の最後の節を b に替えた物。`x_*` は接頭辞。"""
    names, patterns = [], []
    # 「／」で結んだ組を先に扱う
    for part in re.split(r"、", cell):
        codes = CODE.findall(part)
        if not codes:
            continue
        base = re.sub(r"\(.*\)$", "", codes[0]).strip()
        group = [base]
        if "／" in part:
            for alt in codes[1:]:
                alt = re.sub(r"\(.*\)$", "", alt).strip()
                if "_" in alt:
                    group.append(alt)
                else:
                    head = base.rsplit("_", 1)[0]
                    group.append(f"{head}_{alt}")
        else:
            group += [re.sub(r"\(.*\)$", "", c).strip() for c in codes[1:]]
        for g in group:
            if g.endswith("_*"):
                patterns.append(g[:-1])
            elif re.fullmatch(r"[a-z][a-z0-9_]*", g):
                names.append(g)
    return names, patterns


def parse_page(text=None):
    text = text if text is not None else PAGE.read_text(encoding="utf-8")
    commands, events, startup = [], [], []
    in_table = False
    for line in text.splitlines():
        if line.startswith("## 橋"):
            in_table = True
            continue
        if in_table and line.startswith("## "):
            break
        m = ROW.match(line) if in_table else None
        if not m or m.group(1) == "番号":
            continue
        bridge, cell, screens, source = m.group(1), m.group(2), m.group(3), m.group(4)
        if cell.startswith("知らせ："):
            events += CODE.findall(cell.split("（")[0])
            continue
        if cell.startswith("起動時の値"):
            # 起動時の値も画面が呼ぶ命令（webview_info）
            for c in CODE.findall(cell):
                n = c.split(" ")[0]
                startup.append(n)
                commands.append({"name": n, "bridge": bridge, "screens": screens, "source": source})
            continue
        names, patterns = expand(cell)
        for n in names:
            commands.append({"name": n, "bridge": bridge, "screens": screens, "source": source})
        for p in patterns:
            commands.append({"prefix": p, "bridge": bridge, "screens": screens, "source": source})
    return {"schema": "nrsd.generated.commands/1", "from": "dev/docs/jp/ブロック/app-client.md 橋", "commands": commands, "events": events, "startup": startup}


def ui_commands():
    t = UI_API.read_text(encoding="utf-8")
    body = t[t.index("export const COMMANDS = [") :]
    body = body[: body.index("]")]
    return sorted(re.findall(r"'([a-z0-9_]+)'", body))


def handler_commands():
    t = HANDLER.read_text(encoding="utf-8")
    start = t.index("generate_handler![")
    body = t[start + len("generate_handler![") : t.index("]", start)]
    return sorted(s.strip() for s in body.split(",") if s.strip())


def resolve(gen, actual):
    """生成物の名前と接頭辞を実際の集合に当てる。戻り：(表にある名前の集合, 表に無い実際の名前, 実際に無い表の名前)。"""
    names = {c["name"] for c in gen["commands"] if "name" in c}
    prefixes = [c["prefix"] for c in gen["commands"] if "prefix" in c]
    covered = set()
    for a in actual:
        if a in names or any(a.startswith(p) for p in prefixes):
            covered.add(a)
    missing_in_table = sorted(set(actual) - covered)
    missing_in_code = sorted(names - set(actual))
    unused_prefixes = [p for p in prefixes if not any(a.startswith(p) for a in actual)]
    return covered, missing_in_table, missing_in_code + [p + "*" for p in unused_prefixes]


def check(gen=None):
    gen = gen or parse_page()
    problems = []
    ui = ui_commands()
    rs = handler_commands()
    if ui != rs:
        problems.append(f"ui の COMMANDS と殻の generate_handler が違う：ui だけ {sorted(set(ui) - set(rs))}、殻だけ {sorted(set(rs) - set(ui))}")
    _, not_in_table, not_in_code = resolve(gen, rs)
    for n in not_in_table:
        problems.append(f"殻にあるが橋の表に無い：{n}")
    for n in not_in_code:
        problems.append(f"橋の表にあるが殻に無い：{n}")
    if OUT.exists():
        cur = json.loads(OUT.read_text(encoding="utf-8"))
        if cur != gen:
            problems.append("dev/generated/commands.json が表と違う（tools/bridges.py で作り直す）")
    else:
        problems.append("dev/generated/commands.json が無い")
    return problems


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--check", action="store_true")
    a = p.parse_args(argv)
    gen = parse_page()
    if a.check:
        probs = check(gen)
        for x in probs:
            print(x)
        print(f"bridges: {len([c for c in gen['commands'] if 'name' in c])} commands, {len(probs)} problems")
        return 1 if probs else 0
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(json.dumps(gen, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(f"{OUT}: {len(gen['commands'])} rows")
    probs = check(gen)
    for x in probs:
        print(x)
    return 1 if probs else 0


if __name__ == "__main__":
    sys.exit(main())
