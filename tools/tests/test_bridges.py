# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""P-13 開発側の文書の試験：橋の表 → 命令の一覧（dev/generated/commands.json）と画面・殻の一致、許可の一覧（dev/permissions.yaml）と capabilities の一致、
JSON Schema と試験ベクトルの置き場（dev/schemas/）、エラーの台帳（dev/errors.yaml）の形。"""
import importlib.util
import json
import re
import sys
import unittest
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[2]


def load(name):
    spec = importlib.util.spec_from_file_location(name, ROOT / "tools" / f"{name}.py")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


class Bridges(unittest.TestCase):
    def test_expand_handles_the_table_notations(self):
        b = load("bridges")
        self.assertEqual(b.expand("`get_startup_state`、`set_language`"), (["get_startup_state", "set_language"], []))
        self.assertEqual(b.expand("`identity_draft_save`／`load`、`notice_texts(level, lang, platform)`"), (["identity_draft_save", "identity_draft_load", "notice_texts"], []))
        self.assertEqual(b.expand("`set_tsa_account`／`remove_tsa_account`（鍵保管へ）"), (["set_tsa_account", "remove_tsa_account"], []))
        self.assertEqual(b.expand("`templates_*`、`open_edit`"), (["open_edit"], ["templates_"]))
        self.assertEqual(b.expand("`pick_files`／`pick_folder`"), (["pick_files", "pick_folder"], []))

    def test_shell_returns_reads_types_and_debug_strings(self):
        """殻の包みの戻りの字句と Debug の字句を、複数行の引数・async・入れ子の型・戻りの無い包みで読む（P-13 の決め12）。"""
        b = load("bridges")
        text = (
            "use x;\n#[tauri::command]\nfn a(app: State<Arc<App>>) -> R<String> {\n"
            '    guarded(&app, "a", || Ok(format!("{:?}", c::x(&app)))).map_err(e)\n}\n'
            "#[tauri::command]\nasync fn b(\n    app: State<'_, Arc<App>>,\n    x: f32,\n) -> R<Vec<String>> {\n"
            "    let app = app.inner().clone();\n    blocking(move || {\n        Ok(vec![])\n    })\n    .await\n}\n"
            "#[tauri::command]\nfn c(app: State<Arc<App>>, paths: Vec<PathBuf>) {\n    c::os::dropped(&app, paths);\n}\n"
            "#[tauri::command]\nfn d(app: State<Arc<App>>) -> R<()> {\n    Ok(())\n}\n"
            # 名を字の中に書く Debug の書式も Debug の字句（P-13 の決め14。殻の operator_steps の包みがこの形だった）
            "#[tauri::command]\nfn e(app: State<Arc<App>>) -> R<Vec<String>> {\n"
            '    guarded(&app, "e", || Ok(c::y(&app)?.iter().map(|s| format!("{s:?}")).collect())).map_err(e)\n}\n'
        )
        rets, debug, seen = b.shell_returns(text)
        self.assertEqual(rets, {"a": "String", "b": "Vec<String>", "c": None, "d": "()", "e": "Vec<String>"})
        self.assertEqual(debug, ["a", "e"])
        self.assertEqual(seen, {"a", "b", "c", "d", "e"})

    def test_shell_wrappers_guard_with_their_own_name(self):
        """殻の包み（app-tauri の commands.rs）の全部が、自分の名で命令の門（`guarded`）を通す（T-L2-01 の殻の側。app-client の
        段1設計 決め166）。殻は実行物だけの crate で試験から包みを呼べないので、源を読む。門を通さない3つ（起動の前の B-295、
        App を持たない help、OS の事件の dropped）は、commands.json で8状態の全部に通る（門を飛ばしても同じ）。"""
        text = (ROOT / "dev/src/app-tauri/src/commands.rs").read_text(encoding="utf-8")
        gen = {c["name"]: c for c in json.loads((ROOT / "dev/generated/commands.json").read_text(encoding="utf-8"))["commands"]}
        unguarded = {"webview_info", "help", "dropped"}
        parts = re.split(r"#\[tauri::command\]\s*\n", text)[1:]
        self.assertGreater(len(parts), 100)
        wrong, missing = [], []
        for p in parts:
            name = re.search(r"(?:async\s+)?fn\s+(\w+)\s*\(", p).group(1)
            body = p.split("\n}\n", 1)[0]
            names = re.findall(r'guarded\(\s*&?\w+\s*,\s*"(\w+)"', body)
            if name in unguarded:
                self.assertEqual(names, [], name)
                self.assertEqual(len(gen[name]["states"]), 8, f"{name} は門を通さないので全部の状態に通る命令であること")
            elif not names:
                missing.append(name)
            elif set(names) != {name}:
                wrong.append((name, names))
        self.assertEqual(wrong, [], "自分の名でない門を通す包み")
        self.assertEqual(missing, [], "門を通さない包み")

    def test_generated_commands_match_the_ui_and_the_shell(self):
        b = load("bridges")
        self.assertEqual(b.check(), [])
        gen = json.loads((ROOT / "dev/generated/commands.json").read_text(encoding="utf-8"))
        self.assertEqual(gen["schema"], "nrsd.generated.commands/2")
        self.assertTrue(all(isinstance(c["args"], list) and c["ret"] and c["bridge"] and c["states"] for c in gen["commands"]))
        self.assertIn("progress", gen["events"])
        self.assertEqual(gen["startup"], "webview_info")

    def test_every_command_is_called_by_a_screen(self):
        # 第1章 6.2：画面から呼べる命令は画面ごと・命令ごとに最小。画面の源に呼びの無い命令を置かない（app-client の決め177。
        # 答えの欄の名が命令の名と同じ物があるので、名の字でなく `.名(` の呼びで見る。行をまたぐ形も）
        gen = json.loads((ROOT / "dev/generated/commands.json").read_text(encoding="utf-8"))
        texts = [
            p.read_text(encoding="utf-8")
            for p in (ROOT / "ui/src").rglob("*")
            if p.suffix in (".svelte", ".ts") and p.name != "bindings.ts"
        ]
        uncalled = [
            c["name"]
            for c in gen["commands"]
            if not any(re.search(r"\.\s*" + re.escape(c["name"]) + r"\s*\(", t) for t in texts)
        ]
        self.assertEqual(uncalled, [])

    def test_permissions_yaml_equals_the_capability_file(self):
        y = yaml.safe_load((ROOT / "dev/permissions.yaml").read_text(encoding="utf-8"))
        cap = json.loads((ROOT / "dev/src/app-tauri/capabilities/default.json").read_text(encoding="utf-8"))
        self.assertEqual(cap["identifier"], y["capability"])
        self.assertEqual(cap["windows"], [y["window"]])
        self.assertEqual([p["id"] for p in y["permissions"]], cap["permissions"])
        for p in y["permissions"]:
            self.assertTrue(p.get("why") and p.get("screens"), p["id"])
        forbidden = {"fs:", "shell:", "http:", "clipboard-manager:"}
        for p in cap["permissions"]:
            self.assertFalse(any(p.startswith(f) for f in forbidden), p)


class CapabilityAndIpc(unittest.TestCase):
    # 画面の許しは画面の IPC の呼びと合う（第1章 6.2 の最小。P-13 の段1設計 決め13）。Tauri の許しは画面からの
    # plugin の命令にだけ当たり、殻の Rust の plugin の口は確かめない（tauri 2.12.3 の webview/mod.rs、opener 2.7.1）
    def test_capability_matches_the_ipc_calls_of_the_screens(self):
        cap = json.loads((ROOT / "dev/src/app-tauri/capabilities/default.json").read_text(encoding="utf-8"))["permissions"]
        src = ""
        for p in sorted((ROOT / "ui/src").rglob("*")):
            if p.suffix in (".ts", ".svelte") and p.name != "bindings.ts":
                src += p.read_text(encoding="utf-8") + "\n"
        kebab = lambda s: re.sub(r"(?<!^)([A-Z])", r"-\1", s).lower()
        win = sorted(set(re.findall(r"getCurrentWindow\(\)\s*\.\s*([A-Za-z]+)\s*\(", src)))
        self.assertTrue(win, "画面が呼ぶ窓の口（今は close）")
        missing = [f"core:window:allow-{kebab(m)}" for m in win if f"core:window:allow-{kebab(m)}" not in cap]
        self.assertEqual(missing, [], "画面が呼ぶ窓の口の許しが無い")
        used = set(re.findall(r"@tauri-apps/plugin-([a-z-]+)", src)) | set(re.findall(r"plugin:([a-z-]+)\|", src))
        extra = [p for p in cap if not p.startswith("core:") and p.split(":")[0] not in used]
        self.assertEqual(extra, [], "画面が IPC で使わない plugin の許し（殻の Rust の呼びに許しは要らない）")


class SchemasAndVectors(unittest.TestCase):
    def test_every_schema_has_the_site_id_and_vectors_live_under_dev_schemas(self):
        files = sorted((ROOT / "dev/schemas").glob("*.json"))
        self.assertGreaterEqual(len(files), 40)
        for f in files:
            d = json.loads(f.read_text(encoding="utf-8"))
            name, ver = f.name[: -len(".json")].rsplit(".", 1)
            self.assertEqual(d.get("$id"), f"https://c2pa4cosplayer.nrsd.jp/schema/{name}/{ver}", f.name)
            self.assertEqual(d.get("$schema"), "https://json-schema.org/draft/2020-12/schema", f.name)
        for v in ("notice-code.json", "certs.json"):
            self.assertTrue((ROOT / "dev/schemas/vectors" / v).is_file(), v)
        self.assertFalse((ROOT / "site/src/vectors").exists(), "試験ベクトルは dev/schemas/vectors（第11章 7）")

    def test_errors_ledger_has_category_number_and_three_languages(self):
        y = yaml.safe_load((ROOT / "dev/errors.yaml").read_text(encoding="utf-8"))
        rows = y["entries"]
        self.assertGreaterEqual(len(rows), 50)
        seen = set()
        for r in rows:
            key = r["number"]
            self.assertNotIn(key, seen, key)
            seen.add(key)
            self.assertTrue(key.startswith(r["category"] + "-"), key)
            self.assertIn(r["kind"], ("normal", "fault"), key)
            if not r.get("retired"):
                self.assertTrue(r.get("test"), f"{key}: 失敗するテストの名前")


if __name__ == "__main__":
    sys.exit(unittest.main())
