#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""境界の一覧の照合（第1章 6.2、第11章 8.1。P-13。全体実装設計書 第17稿 5.1）。
dev/generated/commands.json は app-client の gen-bindings（specta）が Rust の命令の署名から書く（nrsd.generated.commands/2）。本道具は書かない。
  tools/bridges.py --check    生成物・橋の表（dev/docs/jp/ブロック/app-client.md）・画面（ui/src/lib/api.ts の COMMANDS）・殻（generate_handler!）が同じ集合か、
                             命令ごとの橋の番号と引数の名前が一致するか、screens.json が ui.md「画面の収め方」の画面と一致するかを見る（CI。違えば 1）
表の読み方：1行 = |B-番号|`命令`、`命令(引数)`、`a_b`／`c`（a_c の略）、`templates_*`（接頭辞）|画面|由来|。
"""
import argparse
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PAGE = ROOT / "dev/docs/jp/ブロック/app-client.md"
OUT = ROOT / "dev/generated/commands.json"
SCREENS = ROOT / "dev/generated/screens.json"
UI_PAGE = ROOT / "dev/docs/jp/ブロック/ui.md"
UI_API = ROOT / "ui/src/lib/bindings.ts"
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
    """生成物 bindings.ts の `commands` の鍵（app-client の gen-bindings が書く。2026-10-12 に api.ts から替えた）。"""
    t = UI_API.read_text(encoding="utf-8")
    body = t[t.index("export const commands = {") :]
    return sorted(re.findall(r"^  ([a-z0-9_]+)\(", body, flags=re.M))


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


def shell_args():
    """殻の包みの引数の名前（Tauri の State・AppHandle・Window は線上の引数でない）。"""
    t = HANDLER.read_text(encoding="utf-8")
    out = {}
    for m in re.finditer(r"\nfn ([a-z0-9_]+)\((.*?)\)\s*(?:->\s*[^{]+)?\{", t, re.S):
        args = []
        for a in re.split(r",(?![^<(]*[>)])", m.group(2)):
            a = a.strip()
            if not a or ":" not in a:
                continue
            name, ty = a.split(":", 1)
            if any(k in ty for k in ("State<", "AppHandle", "Window", "WebviewWindow")):
                continue
            args.append(name.strip())
        out[m.group(1)] = args
    return out


# 殻の包みの戻りの字句と、生成物の ret（TypeScript の型）の写しが決まる組（P-13 の段1設計 決め12 (b)）。
# 中心の関数が戻りを持たない時の生成物は void（線の上はどちらも null）
WIRE = {"String": {"string"}, "PathBuf": {"string"}, "()": {"null", "void"}, "bool": {"boolean"}}


def shell_returns(text=None):
    """殻の包みの戻りの字句（`R<…>` の中。無ければ None）、Debug の字句を返す包みの名、読めた名（決め12）。
    源を `#[tauri::command]` の印で切ってから1つずつ読む（1つの正規表現で全部を拾うと、戻りの無い包みから次の包みを飲み込む）。"""
    t = HANDLER.read_text(encoding="utf-8") if text is None else text
    rets, debug, seen = {}, [], set()
    for chunk in t.split("#[tauri::command]\n")[1:]:
        m = re.match(r"(?:async )?fn ([a-z0-9_]+)\(", chunk)
        if not m:
            continue
        name = m.group(1)
        seen.add(name)
        end = re.search(r"\n\}\n", chunk)
        body = chunk[: end.start()] if end else chunk
        sig = body.split("{\n", 1)[0]
        r = re.search(r"->\s*R<(.+)>\s*$", sig, re.S)
        rets[name] = r.group(1).strip() if r else None
        # Debug の書式は `{:?}` のほか、名を字の中に書く `{s:?}`・`{:#?}` も（P-13 の決め14）
        if re.search(r'format!\(\s*"[^"]*\{[A-Za-z0-9_]*:#?\?\}', body):
            debug.append(name)
    return rets, debug, seen


def ui_screens():
    """ui.md「画面の収め方」の表の画面（G-01〜G-25 の行。範囲は展開）。"""
    t = UI_PAGE.read_text(encoding="utf-8")
    t = t[t.index("## 画面の収め方") :]
    t = t[: t.index("\n## ", 10)]
    screens = set()
    for line in t.splitlines():
        m = re.match(r"^\|(G-\d{2})(?:〜(G-\d{2}))?\|", line)
        if not m:
            continue
        a = int(m.group(1)[2:])
        b = int(m.group(2)[2:]) if m.group(2) else a
        for i in range(a, b + 1):
            screens.add(f"G-{i:02d}")
    return screens


def check(gen=None):
    page = parse_page()
    problems = []
    if not OUT.exists():
        return ["dev/generated/commands.json が無い（cargo run -p app-client --features bindings --bin gen-bindings）"]
    cur = json.loads(OUT.read_text(encoding="utf-8"))
    if cur.get("schema") != "nrsd.generated.commands/2":
        problems.append(f"commands.json の schema が違う：{cur.get('schema')}")
    ui = ui_commands()
    rs = handler_commands()
    if ui != rs:
        problems.append(f"ui の COMMANDS と殻の generate_handler が違う：ui だけ {sorted(set(ui) - set(rs))}、殻だけ {sorted(set(rs) - set(ui))}")
    gen_names = sorted(c["name"] for c in cur["commands"])
    if gen_names != rs:
        problems.append(f"生成物と殻の命令が違う：生成物だけ {sorted(set(gen_names) - set(rs))}、殻だけ {sorted(set(rs) - set(gen_names))}")
    _, not_in_table, not_in_code = resolve(page, gen_names)
    for n in not_in_table:
        problems.append(f"生成物にあるが橋の表に無い：{n}")
    for n in not_in_code:
        problems.append(f"橋の表にあるが生成物に無い：{n}")
    # 橋の番号（接頭辞の行は接頭辞で引く）
    bridge_of = {}
    for c in page["commands"]:
        if "name" in c:
            bridge_of[c["name"]] = c["bridge"]
    for c in cur["commands"]:
        b = bridge_of.get(c["name"])
        if b is None:
            for pc in page["commands"]:
                if "prefix" in pc and c["name"].startswith(pc["prefix"]):
                    b = pc["bridge"]
        if b is not None and b != c["bridge"]:
            problems.append(f"橋の番号が違う：{c['name']} 生成物 {c['bridge']} 表 {b}")
    # 殻の包みは生成した型をそのまま返す（手で JSON を組むと生成物（commands.json・bindings.ts）と形がずれる。2026-10-12 の L4）
    handler = HANDLER.read_text(encoding="utf-8")
    hand = []
    for m in re.finditer(r"#\[tauri::command\]\n(?:async )?fn (\w+)\(.*?\n\}\n", handler, flags=re.S):
        if "serde_json::json!" in m.group(0):
            hand.append(m.group(1))
    if hand:
        problems.append(f"殻の包みが JSON を手で組んでいる（生成した型をそのまま返す）：{hand}")
    # 殻の包みは Debug の字句で返さず、戻りの字句が生成物の ret と食い違わない（決め12。2026-12-11 の L4 で露見）
    rets, debug, seen = shell_returns()
    if debug:
        problems.append(f"殻の包みが Debug の字句を返している（生成した型をそのまま返す）：{debug}")
    if sorted(seen) != rs:
        problems.append(f"殻の包みを読み落とした：{sorted(set(rs) - seen)}")
    for c in cur["commands"]:
        r = rets.get(c["name"])
        want = WIRE.get(r) if r is not None else None
        if want is not None and c["ret"] not in want:
            problems.append(f"殻の包みの戻りが生成物と違う：{c['name']} 殻 R<{r}> 生成物 {c['ret']}")
    # 殻の包みの引数の名前
    sa = shell_args()
    for c in cur["commands"]:
        want = [a["name"] for a in c["args"]]
        got = sa.get(c["name"])
        if got is not None and got != want:
            problems.append(f"殻の包みの引数が違う：{c['name']} 殻 {got} 生成物 {want}")
    # 画面
    if SCREENS.exists():
        sj = json.loads(SCREENS.read_text(encoding="utf-8"))
        gs = {s["screen"] for s in sj["screens"]}
        us = ui_screens()
        if gs != us:
            problems.append(f"screens.json と ui.md の画面が違う：生成物だけ {sorted(gs - us)}、ui.md だけ {sorted(us - gs)}")
    else:
        problems.append("dev/generated/screens.json が無い")
    for e in ("progress", "notice", "save_state", "update_ready", "startup_prompt", "dropped_files", "peer_event"):
        if e not in cur.get("events", []):
            problems.append(f"知らせの名前が生成物に無い：{e}")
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
