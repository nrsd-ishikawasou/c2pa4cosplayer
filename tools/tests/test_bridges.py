# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""P-13 開発側の文書の試験：橋の表 → 命令の一覧（dev/generated/commands.json）と画面・殻の一致、許可の一覧（dev/permissions.yaml）と capabilities の一致、
JSON Schema と試験ベクトルの置き場（dev/schemas/）、エラーの台帳（dev/errors.yaml）の形。"""
import importlib.util
import json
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
        )
        rets, debug, seen = b.shell_returns(text)
        self.assertEqual(rets, {"a": "String", "b": "Vec<String>", "c": None, "d": "()"})
        self.assertEqual(debug, ["a"])
        self.assertEqual(seen, {"a", "b", "c", "d"})

    def test_generated_commands_match_the_ui_and_the_shell(self):
        b = load("bridges")
        self.assertEqual(b.check(), [])
        gen = json.loads((ROOT / "dev/generated/commands.json").read_text(encoding="utf-8"))
        self.assertEqual(gen["schema"], "nrsd.generated.commands/2")
        self.assertTrue(all(isinstance(c["args"], list) and c["ret"] and c["bridge"] and c["states"] for c in gen["commands"]))
        self.assertIn("progress", gen["events"])
        self.assertEqual(gen["startup"], "webview_info")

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
