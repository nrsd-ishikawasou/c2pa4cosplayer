# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""P-9 配布物の試験（段1設計 11）。設定の形を見る（実機のビルドは未確認）。"""
import importlib.util
import json
import os
import re
import shutil
import subprocess
import tarfile
import tempfile
import time
import unicodedata
import unittest
import xml.etree.ElementTree as ET
from pathlib import Path

try:
    import tomllib
except ImportError:  # Python 3.10（Ubuntu 22.04 の容器）は tomli（同じ API。P-10 の段1設計 決め29）
    import tomli as tomllib

ROOT = Path(__file__).resolve().parent.parent.parent


def script_bash(name=os.name, env=os.environ):
    """台本を起こす bash。Windows の CreateProcess は道の無い名を PATH より先に System32 で探し、WSL の起動役に当たるので、
    CI の `shell: bash` と同じ Git for Windows の bash（PATH を整える起動役）を使う（P-10 の段1設計 決め63）。"""
    if name == "nt":
        git = Path(env.get("ProgramFiles", r"C:\Program Files")) / "Git" / "bin" / "bash.exe"
        if git.is_file():
            return str(git)
    return "bash"


BASH = script_bash()


def run_bash(*args, **kw):
    # 台本の印字は UTF-8（Windows の既定の符号 cp1252 で読まない）
    return subprocess.run([BASH, *args], capture_output=True, encoding="utf-8", errors="replace", **kw)


TAURI = ROOT / "dev/src/app-tauri"
FLATPAK = ROOT / "dev/flatpak"
APP_ID = "jp.nrsd.c2pa4cosplayer"
# 第11章 5.1 の表（そのまま許可する物と、フォントに限る OFL）
# 第11章 5.1 の2行（2026-10-12 に2行目を足した）
ACCEPTED_BY_SPEC = {"MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "Unicode-3.0", "IJG", "OFL-1.1",
                    "BSL-1.0", "NCSA", "bzip2-1.0.6", "MIT-0", "Unlicense", "CC0-1.0", "CDLA-Permissive-2.0",
                    "Apache-2.0 WITH LLVM-exception"}
# 拡張の置き場だけの狭い許し（Flatpak が作って同じ道に見せ、砂箱の user-dirs.dirs に置き場を書く。P-14 の段1設計 決め22）
CAPTURE_FS_ARG = "--filesystem=xdg-download/{}:create"
ALLOWED_FINISH_ARGS = {"--share=network", "--share=ipc", "--socket=wayland", "--socket=fallback-x11", "--device=dri"}


def conf(name="tauri.conf.json"):
    return json.loads((TAURI / name).read_text(encoding="utf-8"))


def load(name):
    spec = importlib.util.spec_from_file_location(name, ROOT / "tools" / f"{name}.py")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


CSP_ALLOWED = {"'self'", "asset:", "http://asset.localhost", "data:", "'unsafe-inline'"}


def csp_outside_sources(csp):
    """CSP の源のうち、アプリの内の資源でない物（第1章 4「画面は外部の読み込みを禁じる」。P-9 の段1設計 決め36）。"""
    bad = []
    for directive in filter(None, (d.strip() for d in csp.split(";"))):
        name, *sources = directive.split()
        bad += [f"{name} {s}" for s in sources if s not in CSP_ALLOWED]
    return bad


class TauriBundle(unittest.TestCase):
    def test_csp_loads_nothing_from_outside_the_app(self):
        csp = conf()["app"]["security"]["csp"]
        self.assertEqual(csp_outside_sources(csp), [])
        self.assertIn("default-src 'self'", csp)
        # 外の源を足せば止まる
        self.assertEqual(csp_outside_sources(csp + "; connect-src https:"), ["connect-src https:"])
        # OS ごと・プレビュー・署名無しの重ねの設定は CSP を上書きしない（JSON Merge Patch で重なる）
        for name in sorted(p.name for p in TAURI.glob("tauri.*.conf.json")):
            self.assertNotIn("security", conf(name).get("app", {}), name)

    def test_targets_and_updater_artifacts(self):
        c = conf()
        self.assertEqual(c["identifier"], APP_ID)
        # app が無いと bundler 2.9.4 は macOS で DMG の後に .app を消す（bundle.rs の「Clean up .app」）。.app は minos の
        # 確かめと更新用の .app.tar.gz が要る。bundler は今の OS の種類だけを残すので他の OS には効かない（P-9 の段1設計 決め25）
        self.assertEqual(c["bundle"]["targets"], ["nsis", "app", "dmg", "appimage"])
        self.assertIs(c["bundle"]["createUpdaterArtifacts"], False, "DD-9-4：更新の電子署名は運営者の PC")
        self.assertEqual(c["bundle"]["publisher"], "株式会社流山ソフトウェア開発")
        # 入れ替えは確かめて置いた物で行い、plugin は 127.0.0.1 の使い捨ての案内だけを引く（app-client の段1設計 決め137、
        # P-9 の決め30）。案内の場所は設定に置かず、https でない 127.0.0.1 を通す
        u = c["plugins"]["updater"]
        self.assertNotIn("endpoints", u)
        self.assertIs(u["dangerousInsecureTransportProtocol"], True)
        self.assertIn("pubkey", u)
        self.assertIn("beforeBuildCommand", c["build"])

    def test_nsis_per_user_three_languages_no_selector(self):
        w = conf()["bundle"]["windows"]
        self.assertEqual(w["nsis"]["installMode"], "currentUser")
        self.assertEqual(w["nsis"]["languages"], ["Japanese", "SimpChinese", "English"])
        self.assertIs(w["nsis"]["displayLanguageSelector"], False)
        self.assertEqual(w["webviewInstallMode"]["type"], "downloadBootstrapper")
        for lang, f in w["nsis"]["customLanguageFiles"].items():
            p = TAURI / f
            self.assertTrue(p.is_file(), f)
            self.assertIn("deleteAppData", p.read_text(encoding="utf-8"), "DD-9-7 の欄の文")

    # tauri-cli 2.11.5（第11章 7.1。`--locked` で tauri-bundler 2.9.4）の組み込みの言語のファイルの文の名（P-9 の段1設計 決め20）
    TAURI_MESSAGES = {
        "addOrReinstall", "alreadyInstalled", "alreadyInstalledLong", "appRunning", "appRunningOkKill",
        "chooseMaintenanceOption", "choowHowToInstall", "createDesktop", "dontUninstall", "dontUninstallDowngrade",
        "failedToKillApp", "installingWebview2", "newerVersionInstalled", "older", "olderOrUnknownVersionInstalled",
        "silentDowngrades", "unableToUninstall", "uninstallApp", "uninstallBeforeInstalling", "unknown",
        "webview2AbortError", "webview2DownloadError", "webview2DownloadSuccess", "webview2Downloading",
        "webview2InstallError", "webview2InstallSuccess", "deleteAppData",
    }
    BUNDLER = "tauri-bundler-2.9.4"
    NSIS_LANG = {"Japanese": "LANG_JAPANESE", "English": "LANG_ENGLISH", "SimpChinese": "LANG_SIMPCHINESE"}
    LANG_STRING = re.compile(r'LangString (\w+) \$\{(\w+)\} "(.*)"$')

    def lang_strings(self, text):
        return {m.group(1): (m.group(2), m.group(3)) for m in map(self.LANG_STRING.match, text.splitlines()) if m}

    def bundler_language_file(self, lang):
        """cargo の cache の tauri-bundler の crate の中の言語のファイル（cargo が取得の時に確かめた物。無ければ None）。"""
        home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
        for crate in sorted(home.glob(f"registry/cache/*/{self.BUNDLER}.crate")):
            with tarfile.open(crate) as t:
                f = t.extractfile(f"{self.BUNDLER}/src/bundle/windows/nsis/languages/{lang}.nsh")
                return f.read().decode("utf-8") if f else None
        return None

    def test_nsis_language_files_have_all_tauri_messages(self):
        """カスタムの言語のファイルは組み込みの文の一式と入れ替わる（2.9.4 の mod.rs 460〜475行）ので、Tauri の文を全部
        持ち、替えるのは欄の字と確かめの窓の文だけ（第9章 2.3。P-9 の段1設計 決め20）。"""
        files = conf()["bundle"]["windows"]["nsis"]["customLanguageFiles"]
        for lang, f in files.items():
            got = self.lang_strings((TAURI / f).read_text(encoding="utf-8"))
            self.assertEqual(set(got), self.TAURI_MESSAGES | {"deleteAppDataConfirm"}, lang)
            self.assertEqual({v[0] for v in got.values()}, {self.NSIS_LANG[lang]}, lang)
            src = self.bundler_language_file(lang)
            if src is None:
                continue
            want = self.lang_strings(src)
            self.assertEqual(set(want), self.TAURI_MESSAGES, f"{self.BUNDLER} {lang}")
            for name, v in want.items():
                if name != "deleteAppData":
                    self.assertEqual(got[name], v, f"{lang} {name} は字句のまま写す")

    def test_nsis_delete_app_data_label_fits_one_line(self):
        """欄は幅 400 を DPI で拡大した1行（2.9.4 の installer.nsi 429〜456行）。字の幅を全角2・半角1で数えて60以下
        （P-9 の段1設計 決め21 の PO4。描かれた幅は Windows の CI で見る）。"""
        files = conf()["bundle"]["windows"]["nsis"]["customLanguageFiles"]
        for lang, f in files.items():
            label = self.lang_strings((TAURI / f).read_text(encoding="utf-8"))["deleteAppData"][1]
            width = sum(2 if unicodedata.east_asian_width(c) in "WF" else 1 for c in label)
            self.assertLessEqual(width, 60, f"{lang}: {label}")

    def test_nsis_uninstall_asks_before_deleting_records(self):
        """欄を選んで進めた時は、データを消す判定より前の hook で確かめの窓を出し、いいえなら欄の選びを外す（第9章 2.3、
        第10章 3.6。P-9 の段1設計 決め21）。窓の文は画面の「この端末の記録を消す」の名を引く。"""
        nsis = conf()["bundle"]["windows"]["nsis"]
        self.assertEqual(nsis.get("installerHooks"), "./nsis/hooks.nsh")
        hooks = (TAURI / "nsis" / "hooks.nsh").read_text(encoding="utf-8")
        m = re.search(r"!macro NSIS_HOOK_PREUNINSTALL\n(.*?)!macroend", hooks, re.S)
        self.assertIsNotNone(m, "NSIS_HOOK_PREUNINSTALL")
        for needle in ("$DeleteAppDataCheckboxState = 1", "$UpdateMode <> 1", "MB_YESNO", "MB_DEFBUTTON2",
                       '"$(deleteAppDataConfirm)"', "/SD IDYES", "IDNO", "StrCpy $DeleteAppDataCheckboxState 0"):
            self.assertIn(needle, m.group(1))
        ui = {"Japanese": "ja", "English": "en", "SimpChinese": "zh"}
        for lang, f in nsis["customLanguageFiles"].items():
            text = self.lang_strings((TAURI / f).read_text(encoding="utf-8"))["deleteAppDataConfirm"][1]
            words = json.loads((ROOT / "i18n" / f"{ui[lang]}.json").read_text(encoding="utf-8"))
            self.assertIn(words["dialog.wipe.title"], text, lang)

    def test_resources_map_and_one_runtime_per_os(self):
        res = conf()["bundle"]["resources"]
        self.assertIsInstance(res, dict)
        # 文言のファイル：中心が書く文と OS の確かめの窓の文の元（app-client の段1設計 決め35）
        self.assertEqual(res.get("../../../i18n"), "i18n")
        for src, dst in res.items():
            if src == "../../../i18n":
                continue
            self.assertTrue(src.startswith("../../../assets/"), src)
            self.assertTrue(dst.startswith("assets/"), dst)
            self.assertNotIn("runtime", src, "ランタイムは OS ごとのファイルで")
        self.assertTrue((ROOT / "assets/fonts").is_dir() and (ROOT / "assets/models").is_dir())
        targets = {"tauri.linux.conf.json": "x86_64-unknown-linux-gnu", "tauri.windows.conf.json": "x86_64-pc-windows-msvc"}
        for name, triple in targets.items():
            r = conf(name)["bundle"]["resources"]
            self.assertEqual(len(r), 1, name)
            (src, dst), = r.items()
            self.assertEqual(src, f"../../../assets/runtime/{triple}")
            self.assertEqual(dst, f"assets/runtime/{triple}")
        # macOS は動的ライブラリを Contents/Frameworks に置き、bundler が本体と同じ身元で署名する（Apple の置き場の表、
        # ライブラリの検証。P-9 の段1設計 決め29、core-mark の決め22）。字は目録の macOS のランタイムの道と同じ
        mac = conf("tauri.macos.conf.json")["bundle"]
        self.assertNotIn("resources", mac, "macOS のランタイムは resources でなく frameworks")
        runtime = [p for p in reuse_assets_sha256() if p.startswith("assets/runtime/aarch64-apple-darwin/")]
        self.assertEqual(len(runtime), 1, runtime)
        self.assertEqual(mac["macOS"].get("frameworks"), [f"../../../{runtime[0]}"])

    def test_release_profile_builds_one_codegen_unit(self):
        # P-9 の段1設計 決め24：ThinLTO の内部の記号の付け名が組み立てごとに変わるので、配る実行物は1つの codegen unit で組む（第9章 3.2）
        cargo = tomllib.loads((TAURI / "Cargo.toml").read_text(encoding="utf-8"))
        self.assertEqual(cargo.get("profile", {}).get("release", {}).get("codegen-units"), 1)

    def test_macos_and_windows_signing_settings(self):
        m = conf("tauri.macos.conf.json")["bundle"]["macOS"]
        self.assertEqual(m["minimumSystemVersion"], "13.4", "第11章 3.1（同梱の ONNX ランタイム 1.23.2 の minos）")
        self.assertIs(m["hardenedRuntime"], True)
        w = conf("tauri.windows.conf.json")["bundle"]["windows"]
        # SignTool ＋ Artifact Signing の dlib（tools/sign_windows.ps1。P-10 で直した。endpoint は release.yml の metadata.json）
        self.assertTrue(w["signCommand"].startswith("powershell -NoProfile -ExecutionPolicy Bypass -File"))
        self.assertTrue(w["signCommand"].endswith("tools\\sign_windows.ps1 %1"))
        self.assertTrue(w["signCommand"].endswith(" %1"))

    def test_preview_config(self):
        p = conf("tauri.preview.conf.json")
        self.assertRegex(p["version"], r"^\d+\.\d+\.\d+-preview\.\d+$", "第9章 5.1 の版の形")
        # プレビュー版の案内の道は app-client が版の印から決める（plugin の案内の場所を使わない。P-9 の決め30）
        self.assertNotIn("plugins", p)

    def test_signing_overlays(self):
        # 資格が無い時の重ね（第9章 3.1。P-9 の段1設計 決め49、段2設計 (410) の項1）。null は鍵を消す（RFC 7396）
        self.assertFalse((TAURI / "tauri.unsigned.conf.json").exists())
        self.assertEqual(conf("tauri.windows-unsigned.conf.json")["bundle"], {"windows": {"signCommand": None}})
        # アドホックの署名（身元 `-`）。Hardened Runtime のライブラリの検証はチームの識別子で照らすので外す
        self.assertEqual(conf("tauri.macos-adhoc.conf.json")["bundle"], {"macOS": {"signingIdentity": "-", "hardenedRuntime": False}})
        # 自己署名の身元は環境変数 APPLE_SIGNING_IDENTITY（tauri-cli が設定の値を置き換える）なので、重ねは Hardened Runtime だけ
        self.assertEqual(conf("tauri.macos-selfsigned.conf.json")["bundle"], {"macOS": {"hardenedRuntime": False}})

    def test_deny_and_about_share_the_spec_set(self):
        t = tomllib.loads((ROOT / "dev/about.toml").read_text(encoding="utf-8"))
        d = tomllib.loads((ROOT / "deny.toml").read_text(encoding="utf-8"))
        self.assertEqual(set(t["accepted"]), set(d["licenses"]["allow"]))
        self.assertEqual(set(t["targets"]), {"x86_64-unknown-linux-gnu", "x86_64-pc-windows-msvc", "aarch64-apple-darwin"})

    def test_icons_exist(self):
        for f in conf()["bundle"]["icon"]:
            self.assertTrue((TAURI / f).is_file(), f)

    def test_asset_protocol_is_enabled_with_runtime_scope(self):
        # 画面はキャッシュの絵を asset の方式で読む（全体実装設計書 5.5）。tauri 2 は feature `protocol-asset` と
        # 設定 `assetProtocol.enable` の両方で方式を登録する。範囲は起動の setup で中心のキャッシュの3つだけを足すので
        # 設定の範囲は空（原本・書き出した先を読ませない。第1章 6.2。app-client の段2設計 項3）
        cargo = tomllib.loads((TAURI / "Cargo.toml").read_text(encoding="utf-8"))
        self.assertIn("protocol-asset", cargo["dependencies"]["tauri"]["features"])
        ap = conf()["app"]["security"]["assetProtocol"]
        self.assertTrue(ap["enable"])
        self.assertEqual(ap.get("scope", []), [])
        main = (TAURI / "src/main.rs").read_text(encoding="utf-8")
        for sub in ("previews", "grid", "thumbs"):
            self.assertIn(f'"{sub}"', main)
        self.assertIn("asset_protocol_scope()", main)

    def test_macos_dmg_has_no_license_agreement(self):
        # P-9 の段1設計 決め28：licenseFile があると bundler は DMG に使用許諾を入れ、開く時に英語だけの同意を求める。
        # 仕様の同意はアプリの G-02 なので、macOS の設定で消す（JSON Merge Patch の null）。Windows の NSIS の頁は残す
        mac = json.loads((TAURI / "tauri.macos.conf.json").read_text(encoding="utf-8"))
        self.assertIn("licenseFile", mac["bundle"])
        self.assertIsNone(mac["bundle"]["licenseFile"])
        self.assertTrue(conf()["bundle"]["licenseFile"], "Windows の NSIS の許諾の頁は最上位の licenseFile")

    def test_macos_floor_is_one_value(self):
        # 同梱の dylib の minos の上限は、アプリの下限（tauri.macos.conf.json）と CI の minos の段で同じ値（P-9 の段1設計 決め26）
        floor = ".".join(str(n) for n in macos_floor())
        for wf in ("ci.yml", "release.yml"):
            text = (ROOT / ".github" / "workflows" / wf).read_text(encoding="utf-8")
            # 引数の道は ${{ … }} の空白を含み得るので、行の最後の語を下限として取る
            args = re.findall(r"check_macos_minos\.sh .*\s(\S+)\s*$", text, re.M)
            self.assertTrue(args, wf)
            self.assertEqual(set(args), {floor}, wf)

    def test_app_version_is_the_bundle_version(self):
        # app-client の段1設計 決め135：中心が名乗る版（最低限の版と更新の比べ、C2PA、控え、落ちた時の報告）は
        # 配布物と同じ Tauri の package_info の版（tauri.conf.json の version。preview は --config の上書き）
        main = (TAURI / "src/main.rs").read_text(encoding="utf-8")
        self.assertIn("let app_version = app.package_info().version.to_string();", main)
        self.assertIn("app_version: app_version.clone(),", main)
        self.assertNotIn("CARGO_PKG_VERSION", main)

    def test_windows_manifest_is_long_path_aware(self):
        # 第3章 10.1「Windows では長いパスを扱う（longPathAware）」。P-9 の段1設計 決め19。tauri の dialog のために
        # Common-Controls v6 の依存（tauri-build の既定）も残す。名前空間は Microsoft「Maximum Path Length Limitation」
        build = (TAURI / "build.rs").read_text(encoding="utf-8")
        self.assertIn('app_manifest(include_str!("windows-app-manifest.xml"))', build)
        root = ET.parse(TAURI / "windows-app-manifest.xml").getroot()
        asm1, asm3 = "{urn:schemas-microsoft-com:asm.v1}", "{urn:schemas-microsoft-com:asm.v3}"
        ws2 = "{http://schemas.microsoft.com/SMI/2016/WindowsSettings}"
        self.assertEqual(root.tag, asm1 + "assembly")
        lpa = root.find(f"{asm3}application/{asm3}windowsSettings/{ws2}longPathAware")
        self.assertIsNotNone(lpa)
        self.assertEqual(lpa.text.strip(), "true")
        cc = root.find(f"{asm1}dependency/{asm1}dependentAssembly/{asm1}assemblyIdentity")
        self.assertIsNotNone(cc)
        self.assertEqual(cc.get("name"), "Microsoft.Windows.Common-Controls")
        self.assertEqual(cc.get("version"), "6.0.0.0")


class Flatpak(unittest.TestCase):
    def manifest(self):
        import yaml

        return yaml.safe_load((FLATPAK / f"{APP_ID}.yml").read_text(encoding="utf-8"))

    def test_manifest_shape_and_permissions(self):
        m = self.manifest()
        self.assertEqual(m["app-id"], APP_ID)
        self.assertEqual(m["runtime"], "org.gnome.Platform")
        self.assertEqual(m["command"], "c2pa4cosplayer")
        capture = re.search(r'pub const CAPTURE_DIR: &str = "([^"]+)";',
                            (ROOT / "dev/src/app-client/src/osbridge.rs").read_text(encoding="utf-8")).group(1)
        self.assertEqual(set(m["finish-args"]), ALLOWED_FINISH_ARGS | {CAPTURE_FS_ARG.format(capture)})
        self.assertEqual([a for a in m["finish-args"] if a.startswith("--filesystem")], [CAPTURE_FS_ARG.format(capture)])
        srcs = m["modules"][0]["sources"]
        self.assertIn("cargo-sources.json", srcs)
        self.assertIn("node-sources.json", srcs)
        ort = [s for s in srcs if isinstance(s, dict) and s.get("type") == "archive"][0]
        self.assertEqual(ort["sha256"], "1fa4dcaef22f6f7d5cd81b28c2800414350c10116f5fdd46a2160082551c5f9b", "REUSE.toml の runtime の注記と同じ")
        self.assertTrue(ort["url"].endswith("/v1.23.2/onnxruntime-linux-x64-1.23.2.tgz"), ort["url"])
        self.assertEqual(json.loads((FLATPAK / "flathub.json").read_text())["only-arches"], ["x86_64"])

    def test_manifest_bundles_the_reference_and_takes_the_licenses_from_the_release(self):
        # 第9章 4.3（Flatpak も同じ root.json）：Git のタグには同梱の包み・root・許諾の一覧が無い（P-9 の段1設計 決め32）
        m = self.manifest()
        mod = m["modules"][0]
        cmds = mod["build-commands"]
        i_b = next(i for i, c in enumerate(cmds) if c.startswith("python3 tools/bundle_assets.py --site site --assets assets"))
        i_cp = next(i for i, c in enumerate(cmds) if "assets/reference assets/tuf" in c)
        self.assertLess(i_b, i_cp)
        # tauri-build は組む時に resources の道を全部見る（無いと止まる）ので、Git に無い物は cargo の段より前に置く
        # （Linux の設定の assets/runtime/x86_64-unknown-linux-gnu。P-9 の段1設計 決め33）
        i_build = next(i for i, c in enumerate(cmds) if c.startswith("cargo --offline build"))
        i_rt = next(
            i for i, c in enumerate(cmds)
            if "assets/runtime/x86_64-unknown-linux-gnu/libonnxruntime.so.1.23.2" in c and "/app/" not in c
        )
        self.assertLess(i_rt, i_build)
        self.assertLess(i_b, i_build)
        linux = json.loads((TAURI / "tauri.linux.conf.json").read_text(encoding="utf-8"))
        self.assertIn("../../../assets/runtime/x86_64-unknown-linux-gnu", linux["bundle"]["resources"])
        files = [s for s in mod["sources"] if isinstance(s, dict) and s.get("type") == "file"]
        self.assertEqual(len(files), 1)
        self.assertTrue(files[0]["url"].endswith("/licenses-flatpak.txt"), files[0]["url"])
        self.assertEqual((files[0]["dest"], files[0]["dest-filename"]), ("assets", "licenses.txt"))
        self.assertNotIn("C2PA4COSPLAYER_UPDATE_PUBKEY", m["build-options"].get("env", {}), "P-9 の決め31 で外した変数")

    def test_metainfo_and_desktop(self):
        root = ET.parse(FLATPAK / f"{APP_ID}.metainfo.xml").getroot()
        self.assertEqual(root.get("type"), "desktop-application")
        self.assertEqual(root.findtext("id"), APP_ID)
        self.assertEqual(root.findtext("project_license"), "Apache-2.0")
        self.assertEqual(root.findtext("launchable"), f"{APP_ID}.desktop")
        langs = {e.get("{http://www.w3.org/XML/1998/namespace}lang") for e in root.findall("summary")}
        self.assertEqual(langs, {None, "ja", "zh-CN"})
        d = (FLATPAK / f"{APP_ID}.desktop").read_text(encoding="utf-8")
        self.assertIn("Exec=c2pa4cosplayer %u", d)
        self.assertIn("MimeType=x-scheme-handler/c2pa4cosplayer;", d)
        self.assertIn("Name[ja]=", d)
        for s in (64, 128, 256, 512):
            self.assertTrue((FLATPAK / "icons" / f"{s}.png").is_file())

    def test_metainfo_screenshots(self):
        # Flathub は screenshot を求める（linter の metainfo-missing-screenshots。P-9 の段1設計 決め38）。画像は NRSD が撮る
        # （ファイルの有無は repo-check の flathub_screenshots_exist）。URL はタグの形で、版は一番上の release
        root = ET.parse(FLATPAK / f"{APP_ID}.metainfo.xml").getroot()
        version = root.find("releases").find("release").get("version")
        shots = root.find("screenshots").findall("screenshot") if root.find("screenshots") is not None else []
        self.assertTrue(3 <= len(shots) <= 6, len(shots))
        self.assertEqual([s.get("type") for s in shots], ["default"] + [None] * (len(shots) - 1))
        url = re.compile(
            rf"^https://raw\.githubusercontent\.com/[A-Za-z0-9-]+/c2pa4cosplayer/v{re.escape(version)}"
            r"/dev/flatpak/screenshots/[1-9]\.png$"
        )
        lang = "{http://www.w3.org/XML/1998/namespace}lang"
        for s in shots:
            images = s.findall("image")
            self.assertEqual(len(images), 1)
            self.assertRegex(images[0].text, url)
            caps = s.findall("caption")
            self.assertEqual(sorted(c.get(lang) or "" for c in caps), ["", "ja", "zh-CN"])
            for c in caps:
                t = (c.text or "").strip()
                self.assertTrue(t, "caption が空")
                self.assertFalse(t[-1] in ".。", t)
                self.assertFalse(t[0].isdigit(), t)
                self.assertFalse(". " in t or "。" in t, f"1文だけ：{t}")


class Licenses(unittest.TestCase):
    def test_about_toml_accepted_is_within_the_spec(self):
        t = tomllib.loads((ROOT / "dev/about.toml").read_text(encoding="utf-8"))
        self.assertTrue(set(t["accepted"]) <= ACCEPTED_BY_SPEC, set(t["accepted"]) - ACCEPTED_BY_SPEC)
        self.assertIn("MIT", t["accepted"])
        self.assertTrue((ROOT / "dev/about.hbs").is_file())

    def test_build_licenses_merges_inputs(self):
        bl = load("build_licenses")
        with tempfile.TemporaryDirectory() as d:
            ui = Path(d) / "ui"
            (ui / "node_modules/a").mkdir(parents=True)
            (ui / "node_modules/devonly").mkdir(parents=True)
            (ui / "package-lock.json").write_text(json.dumps({"packages": {"": {}, "node_modules/a": {"version": "1.0.0", "license": "MIT"}, "node_modules/devonly": {"version": "2", "dev": True}}}), encoding="utf-8")
            (ui / "node_modules/a/package.json").write_text('{"name":"a","license":"MIT"}', encoding="utf-8")
            (ui / "node_modules/a/LICENSE").write_text("MIT text of a", encoding="utf-8")
            pkgs = bl.npm_runtime_packages(ui)
            self.assertEqual([p[0] for p in pkgs], ["a"])
            assets = bl.reuse_assets(ROOT / "REUSE.toml")
            self.assertEqual(len(assets), 15)  # モデル3、ランタイム4、フォント7、合言葉の一覧1（P-8）
            fonts = [a for a in assets if a[1] == "OFL-1.1"]
            self.assertEqual(len(fonts), 7)
            self.assertTrue(all("SIL OPEN FONT LICENSE" in a[3] for a in fonts), "OFL.txt の本文")
            out = bl.build("== Rust の部品\n- x", pkgs, assets, ["libgtk-3.so.0 (LGPL-2.1)"])
            self.assertIn("MIT text of a", out)
            self.assertIn("font/Caveat: OFL-1.1", out)
            self.assertIn("libgtk-3.so.0", out)
            self.assertNotIn("devonly", out)

    def test_build_licenses_lists_where_the_mpl_sources_are(self):
        # P-9 の段1設計 決め23：MPL-2.0 の 3.2(a)。実行形式で配る時は源の入手の方法を知らせる
        bl = load("build_licenses")
        cargo = (
            "== Rust の部品（cargo-about。第9章 6.2）\n- Mozilla Public License 2.0 (MPL-2.0): 2\n\n"
            + "-" * 80 + "\nMIT License (MIT)\n使う部品: anyhow 1.0.104\n\nMIT text\n"
            + "-" * 80 + "\nMozilla Public License 2.0 (MPL-2.0)\n使う部品: cssparser 0.37.0, option-ext 0.2.0\n\nMPL text\n"
        )
        self.assertEqual(bl.mpl_sources(cargo), [("cssparser", "0.37.0"), ("option-ext", "0.2.0")])
        out = bl.build(cargo, [], [], [])
        self.assertIn("MPL-2.0 の部品の源", out)
        self.assertIn("- cssparser 0.37.0: https://crates.io/crates/cssparser/0.37.0", out)
        self.assertIn("- option-ext 0.2.0: https://crates.io/crates/option-ext/0.2.0", out)
        self.assertNotIn("MPL-2.0 の部品の源", bl.build("== Rust の部品\n- x", [], [], []))

    def test_real_ui_lock_lists_runtime_packages(self):
        bl = load("build_licenses")
        names = [p[0] for p in bl.npm_runtime_packages(ROOT / "ui")]
        self.assertIn("@tauri-apps/api", names)
        self.assertNotIn("vitest", names)


class Scripts(unittest.TestCase):
    def test_check_dist_size(self):
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / "a.AppImage").write_bytes(b"x" * 10)
            r = run_bash(str(ROOT / "tools/check_dist_size.sh"), d, "5")
            self.assertEqual(r.returncode, 1)
            self.assertIn("TOO LARGE", r.stdout)
            r = run_bash(str(ROOT / "tools/check_dist_size.sh"), d)
            self.assertEqual(r.returncode, 0)

    def test_check_dist_size_works_without_gnu_stat(self):
        # P-10 の段1設計 決め57 の DM8：macOS の BSD の stat は `-c` を断る。道具はどの OS にもある物で大きさを取る
        with tempfile.TemporaryDirectory() as d, tempfile.TemporaryDirectory() as bindir:
            (Path(d) / "a.dmg").write_bytes(b"x" * 10)
            fake = Path(bindir) / "stat"
            fake.write_text('#!/bin/sh\nfor a in "$@"; do [ "$a" = "-c" ] && { echo "stat: illegal option -- c" >&2; exit 1; }; done\nexit 1\n')
            fake.chmod(0o755)
            env = {**os.environ, "PATH": f"{bindir}{os.pathsep}{os.environ['PATH']}"}
            r = run_bash(str(ROOT / "tools/check_dist_size.sh"), d, env=env)
            self.assertEqual(r.returncode, 0, r.stderr)
            self.assertIn("ok  a.dmg  10", r.stdout)

    def test_shell_scripts_brace_variables_before_non_ascii(self):
        # P-9 の段1設計 決め27：macOS の libc は UTF-8 の地域で 0x80〜0xFF の1バイトを Latin-1 の字とみなし、bash は
        # `$LIMIT（` を `LIMITï` という変数に読む（set -u で止まる）。変数のすぐ後ろに ASCII でない字を置くなら波括弧で書く
        pat = re.compile(r"\$[A-Za-z_][A-Za-z0-9_]*[^\x00-\x7f]")
        bad = []
        for sh in sorted((ROOT / "tools").rglob("*.sh")):
            if "node_modules" in sh.parts:
                continue
            for n, line in enumerate(sh.read_text(encoding="utf-8").splitlines(), 1):
                if not line.lstrip().startswith("#") and pat.search(line):
                    bad.append(f"{sh.relative_to(ROOT)}:{n}")
        for wf in sorted((ROOT / ".github" / "workflows").glob("*.yml")):
            for n, line in enumerate(wf.read_text(encoding="utf-8").splitlines(), 1):
                if not line.lstrip().startswith("#") and pat.search(line):
                    bad.append(f"{wf.relative_to(ROOT)}:{n}")
        self.assertEqual(bad, [])

    def test_script_bash_is_git_for_windows_on_windows(self):
        # P-10 の段1設計 決め63：Windows の CreateProcess は道の無い名を PATH より先に System32 で探し、WSL の起動役に当たる
        with tempfile.TemporaryDirectory() as pf, tempfile.TemporaryDirectory() as empty:
            git = Path(pf) / "Git" / "bin" / "bash.exe"
            git.parent.mkdir(parents=True)
            git.write_bytes(b"")
            self.assertEqual(script_bash("nt", {"ProgramFiles": pf}), str(git))
            self.assertEqual(script_bash("nt", {"ProgramFiles": empty}), "bash")
            self.assertEqual(script_bash("posix", {}), "bash")

    def _fake_xcrun(self, bindir, status):
        # 偽の xcrun：呼びの引数を1行ずつ書き、notarytool submit には status の JSON を返す（P-10 の段1設計 決め71）
        fake = Path(bindir) / "xcrun"
        fake.write_text(
            "#!/bin/bash\n"
            'echo "$*" >> "$(dirname "$0")/calls.txt"\n'
            'if [ "$1 $2" = "notarytool submit" ]; then echo \'{"id": "sub-1", "status": "' + status + '", "message": "m"}\'; fi\n'
            "exit 0\n"
        )
        fake.chmod(0o755)
        return Path(bindir) / "calls.txt"

    def _notarize_env(self, bindir):
        return {**os.environ, "PATH": f"{bindir}{os.pathsep}{os.environ['PATH']}", "APPLE_API_KEY": "K1", "APPLE_API_ISSUER": "I1", "APPLE_API_KEY_PATH": "/k/AuthKey.p8"}

    @unittest.skipIf(os.name == "nt", "macOS の job だけで使う")
    def test_notarize_dmg_staples_an_accepted_dmg(self):
        # 決め71（第9章 3.1）：bundler は DMG を公証しない。資格の渡し方は bundler が .app で使う形（tauri-macos-sign の lib.rs）
        with tempfile.TemporaryDirectory() as d, tempfile.TemporaryDirectory() as bindir:
            dmg = Path(d) / "x.dmg"
            dmg.write_bytes(b"1")
            calls = self._fake_xcrun(bindir, "Accepted")
            r = run_bash(str(ROOT / "tools/notarize_dmg.sh"), str(dmg), env=self._notarize_env(bindir))
            self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
            self.assertEqual(calls.read_text().splitlines(), [
                f"notarytool submit {dmg} --output-format json --wait --key-id K1 --key /k/AuthKey.p8 --issuer I1",
                f"stapler staple -v {dmg}",
                f"stapler validate {dmg}",
            ])

    @unittest.skipIf(os.name == "nt", "macOS の job だけで使う")
    def test_notarize_dmg_stops_on_an_invalid_submission(self):
        with tempfile.TemporaryDirectory() as d, tempfile.TemporaryDirectory() as bindir:
            dmg = Path(d) / "x.dmg"
            dmg.write_bytes(b"1")
            calls = self._fake_xcrun(bindir, "Invalid")
            env = {**self._notarize_env(bindir), "GITHUB_ACTIONS": "true"}
            r = run_bash(str(ROOT / "tools/notarize_dmg.sh"), str(dmg), env=env)
            self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
            self.assertIn("::error title=notarize DMG::x.dmg", r.stdout)
            self.assertIn("Invalid", r.stdout)
            got = calls.read_text().splitlines()
            self.assertIn("notarytool log sub-1 --key-id K1 --key /k/AuthKey.p8 --issuer I1", got)
            self.assertFalse(any(c.startswith("stapler") for c in got), got)
            # 資格が空なら公証を呼ばずに1
            calls.unlink()
            env.pop("APPLE_API_KEY")
            r = run_bash(str(ROOT / "tools/notarize_dmg.sh"), str(dmg), env=env)
            self.assertEqual(r.returncode, 1)
            self.assertIn("::error title=notarize DMG::", r.stdout)
            self.assertFalse(calls.exists())

    def test_collect_dist_copies_the_distributables(self):
        # P-10 の段1設計 決め62：3つの workflow の集める処理を1つの台本に
        with tempfile.TemporaryDirectory() as b, tempfile.TemporaryDirectory() as out:
            for rel in ("nsis/x.exe", "dmg/y.dmg", "appimage/z.AppImage", "macos/w.app/Contents/Info.plist"):
                (Path(b) / rel).parent.mkdir(parents=True, exist_ok=True)
                (Path(b) / rel).write_bytes(b"1")
            r = run_bash(str(ROOT / "tools/collect_dist.sh"), b, out + "/dist", "--app")
            self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
            got = sorted(p.name for p in (Path(out) / "dist").iterdir())
            self.assertEqual(got, ["w.app", "x.exe", "y.dmg", "z.AppImage"])
            self.assertTrue((Path(out) / "dist/w.app/Contents/Info.plist").is_file())

    def test_collect_dist_reports_a_missing_app(self):
        # 記録は認証が無いと読めないので、.app が無い訳を注記に出す（決め62）
        with tempfile.TemporaryDirectory() as b, tempfile.TemporaryDirectory() as out:
            (Path(b) / "macos").mkdir()
            (Path(b) / "macos/other.txt").write_bytes(b"1")
            env = {**os.environ, "GITHUB_ACTIONS": "true"}
            r = run_bash(str(ROOT / "tools/collect_dist.sh"), b, out, "--app", env=env)
            self.assertEqual(r.returncode, 1)
            self.assertIn("::error title=collect_dist::no .app in", r.stdout)
            self.assertIn("other.txt", r.stdout)

    def test_check_dist_size_reports_too_large_as_an_annotation(self):
        # TOO LARGE を注記に出し、.app があれば中の大きい物の内訳を添える（決め62）
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / "a.dmg").write_bytes(b"x" * 10)
            (Path(d) / "w.app/Contents/Resources").mkdir(parents=True)
            (Path(d) / "w.app/Contents/Resources/fonts").write_bytes(b"x" * 4096)
            env = {**os.environ, "GITHUB_ACTIONS": "true"}
            r = run_bash(str(ROOT / "tools/check_dist_size.sh"), d, "5", env=env)
            self.assertEqual(r.returncode, 1)
            self.assertIn("::error title=dist size::a.dmg 10 > 5", r.stdout)
            self.assertIn("fonts=", r.stdout)

    # AppImage の道具は Linux の job だけで使う。Windows の道は GNU の sha256sum が逃がし、道を外す sed に当たらない（決め63）
    @unittest.skipIf(os.name == "nt", "AppImage の道具は Linux の job だけで使う")
    def test_appimage_hash_script_fails_without_cache(self):
        with tempfile.TemporaryDirectory() as d:
            r = run_bash(str(ROOT / "tools/appimage_runtime_hash.sh"), d + "/none")
            self.assertEqual(r.returncode, 2)
            (Path(d) / "linuxdeploy-x86_64.AppImage").write_bytes(b"ld")
            r = run_bash(str(ROOT / "tools/appimage_runtime_hash.sh"), d)
            self.assertEqual(r.returncode, 0, r.stderr)
            self.assertRegex(r.stdout, r"^[0-9a-f]{64}  linuxdeploy-x86_64\.AppImage$")

    @unittest.skipIf(os.name == "nt", "AppImage の道具は Linux の job だけで使う")
    def test_appimage_hash_script_reads_the_embedded_runtime(self):
        # P-9 の段1設計 決め41：実行部（type2-runtime）は tauri のキャッシュに無く、AppImage の始めの ELF（大きさは section の表の
        # 終わり＝--appimage-offset）。そのバイトの SHA-256 と、中の上流の版の字（commit）を印字する
        import hashlib
        import struct
        head = bytearray(64)
        head[:6] = b"\x7fELF\x02\x01"
        struct.pack_into("<Q", head, 0x28, 200)  # e_shoff
        struct.pack_into("<HH", head, 0x3A, 64, 2)  # e_shentsize・e_shnum → 終わりは 200＋128＝328
        elf = bytes(head) + b"https://github.com/AppImage/type2-runtime/commit/abc1234\0".ljust(264, b"\0")
        self.assertEqual(len(elf), 328)
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / "linuxdeploy-x86_64.AppImage").write_bytes(b"ld")
            app = Path(d) / "x.AppImage"
            app.write_bytes(elf + b"hsqs" + b"\1" * 500)  # 後ろは埋めた像（ハッシュに入らない）
            r = run_bash(str(ROOT / "tools/appimage_runtime_hash.sh"), "--appimage", str(app), d)
            self.assertEqual(r.returncode, 0, r.stderr)
            self.assertIn(f"{hashlib.sha256(elf).hexdigest()}  type2-runtime@abc1234\n", r.stdout)
            self.assertRegex(r.stdout, r"[0-9a-f]{64}  linuxdeploy-x86_64\.AppImage")
            # ELF でなければ止める
            (Path(d) / "y.AppImage").write_bytes(b"#!/bin/sh\n")
            r = run_bash(str(ROOT / "tools/appimage_runtime_hash.sh"), "--appimage", str(Path(d) / "y.AppImage"), d)
            self.assertEqual(r.returncode, 2, r.stdout)


def dist_dir():
    d = os.environ.get("C2PA4COSPLAYER_DIST")
    return Path(d) if d else None


def appimage_host_libs():
    """tools/appimage_host_libs.txt → {soname: Ubuntu の包み}（AppImage が同梱せず動く機械に求める共有の部品。P-10 の段1設計 決め97）。"""
    out = {}
    for line in (ROOT / "tools" / "appimage_host_libs.txt").read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        soname, package = line.split()
        out[soname] = package
    return out


class AppImageHostLibs(unittest.TestCase):
    def test_list_is_well_formed(self):
        # 1行 = soname と包みの2つ。重なりは無い。b8e0cd79 の回で 24.04 の runner に無かった libEGL（GStreamer の GL の部品が
        # 読む）と、同じ部品が読む libGL が載る
        names = []
        for line in (ROOT / "tools" / "appimage_host_libs.txt").read_text(encoding="utf-8").splitlines():
            line = line.strip()
            if line and not line.startswith("#"):
                self.assertEqual(len(line.split()), 2, line)
                names.append(line.split()[0])
        self.assertEqual(len(names), len(set(names)))
        libs = appimage_host_libs()
        self.assertEqual(libs["libEGL.so.1"], "libegl1")
        self.assertEqual(libs["libGL.so.1"], "libgl1")
        # DT_NEEDED に出ない dlopen の物：同梱の libepoxy が開き、開けないと abort する（ubuntu:24.04 の容器で本体が落ちた）
        self.assertEqual(libs["libGLESv2.so.2"], "libgles2")


def macos_floor():
    """アプリの macOS の下限（tauri.macos.conf.json の minimumSystemVersion。第11章 3.1）を (主, 副) で。"""
    v = json.loads((TAURI / "tauri.macos.conf.json").read_text(encoding="utf-8"))["bundle"]["macOS"]["minimumSystemVersion"]
    return tuple(int(x) for x in v.split(".")[:2])


# 署名の形（第9章 DD-9-1・3.1。workflow が資格の有無から決めて環境変数 C2PA4COSPLAYER_SIGNING_<OS> に置く。P-9 の段1設計 決め49、
# P-10 の段1設計 決め109）
SIGNING_MODES = {"windows": ("signed", "unsigned"), "macos": ("developer-id", "self-signed", "adhoc")}


def signing_mode(kind, env=None):
    """T-L5-05 の判定を選ぶ署名の形。無い・知らない値は None（どの形で組んだか分からない配布物は通さない）。"""
    env = os.environ if env is None else env
    value = env.get(f"C2PA4COSPLAYER_SIGNING_{kind.upper()}")
    return value if value in SIGNING_MODES[kind] else None


def macos_signature_commands(dmg, app, mode):
    """T-L5-05 の DMG の確かめ（P-9 の段1設計 決め47・決め49）：中の .app の署名（どの形も）と、Developer ID の時は DMG に
    staple した公証の票（tools/notarize_dmg.sh の最後の確かめと同じ命令）。どれも終了コード0で通る。"""
    cmds = [("codesign", ["codesign", "--verify", "--strict", str(app)])]
    if mode == "developer-id":
        cmds.append(("notarization", ["xcrun", "stapler", "validate", str(dmg)]))
    return cmds


def macos_signature_kind(codesign_stderr):
    """`codesign -dv --verbose=4` の出力から署名の種類（SIGNING_MODES の macOS の値）。分からない時は None。
    アドホックは `Signature=adhoc`、Developer ID はその Authority とチームの識別子、自己署名は葉だけの鎖（Authority が1つ）で
    チームの識別子が無い（P-9 の段2設計 (410) の項2）。"""
    if re.search(r"^Signature=adhoc$", codesign_stderr, re.M):
        return "adhoc"
    team = re.search(r"^TeamIdentifier=(.+)$", codesign_stderr, re.M)
    has_team = bool(team) and team.group(1).strip() != "not set"
    if macos_team_name(codesign_stderr) and has_team:
        return "developer-id"
    if len(re.findall(r"^Authority=.+$", codesign_stderr, re.M)) == 1 and not has_team:
        return "self-signed"
    return None


def macos_signer(codesign_stderr):
    """codesign の出力の署名者：(TeamIdentifier、最初の Authority)。`not set` と無い物は None（アドホックは両方 None）。"""
    team = re.search(r"^TeamIdentifier=(.+)$", codesign_stderr, re.M)
    leaf = re.search(r"^Authority=(.+)$", codesign_stderr, re.M)
    t = team.group(1).strip() if team else None
    return (None if t in (None, "not set") else t, leaf.group(1).strip() if leaf else None)


def macos_same_signer(main_stderr, lib_stderr):
    """同梱の物の署名が本体と同じ形・同じ署名者か（T-L5-01。P-9 の段1設計 決め29・決め50）。合えば None、違えば訳の文。"""
    kind = macos_signature_kind(main_stderr)
    if kind is None:
        return "SHA-256 が目録と違い、本体も署名されていない"
    if macos_signature_kind(lib_stderr) != kind:
        return f"本体（{kind}）と違う形の署名"
    if macos_signer(lib_stderr) != macos_signer(main_stderr):
        return "本体と違う署名者"
    return None


# README の「4. 公式版の見分け方」の表で署名の名を書く行（3言語）。T-L5-05 は署名した者の名をこの名と照らす（要件 R-9-2-1、
# 第9章 DD-9-3。P-9 の段1設計 決め48）
README_SIGNER_ROWS = {
    "windows": ("Windows のコード署名の発行元", "Windows 代码签名的发布者", "Publisher of the Windows code signature"),
    "macos": ("macOS の Developer ID のチーム名", "macOS Developer ID 的团队名", "macOS Developer ID team name"),
}


def bare_name(cell):
    """README の値の欄の名：後ろの括弧書き（「（」か「 (」から後）を除く。"""
    return re.split(r"（| \(", cell, maxsplit=1)[0].strip()


def readme_signer_names(text):
    """README の表から {windows・macos: 3言語の行の名の並び}。行が無い言語は並びに入らない。"""
    cells = {}
    for line in text.splitlines():
        parts = [p.strip() for p in line.strip().strip("|").split("|")]
        if len(parts) == 2:
            cells[parts[0]] = parts[1]
    return {kind: [bare_name(cells[h]) for h in heads if h in cells] for kind, heads in README_SIGNER_ROWS.items()}


def windows_signer_name_command(exe):
    """署名の証明書の主体の名を BOM の無い UTF-8 で書く PowerShell の1行（既定の ANSI の符号では日本語の名が崩れる）。"""
    return (
        "[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false; "
        f"(Get-AuthenticodeSignature '{exe}').SignerCertificate.GetNameInfo('SimpleName', $false)"
    )


def macos_team_name(codesign_stderr):
    """`codesign -dv --verbose=4` の出力（標準の誤りの出力）の最初の Developer ID Application の Authority の名。無ければ None。"""
    m = re.search(r"^Authority=Developer ID Application: (.+) \([A-Z0-9]{10}\)$", codesign_stderr, re.M)
    return m.group(1) if m else None


class SignatureChecks(unittest.TestCase):
    def test_t_l5_05_dmg_checks_by_signing_mode(self):
        # DMG の確かめ（P-9 の段1設計 決め47・決め49）：どの形も .app の署名を見て、公証の票は Developer ID の時だけ
        for mode in SIGNING_MODES["macos"]:
            cmds = [c for _, c in macos_signature_commands(Path("a.dmg"), Path("A.app"), mode)]
            self.assertIn(["codesign", "--verify", "--strict", "A.app"], cmds, mode)
            self.assertEqual(["xcrun", "stapler", "validate", "a.dmg"] in cmds, mode == "developer-id", mode)

    def test_signing_mode_reads_the_two_variables(self):
        # workflow が置く形（P-10 の段1設計 決め109）。無い・知らない値は None（T-L5-05 は飛ばさず赤にする）
        env = {"C2PA4COSPLAYER_SIGNING_WINDOWS": "unsigned", "C2PA4COSPLAYER_SIGNING_MACOS": "self-signed"}
        self.assertEqual(signing_mode("windows", env), "unsigned")
        self.assertEqual(signing_mode("macos", env), "self-signed")
        self.assertIsNone(signing_mode("windows", {}))
        self.assertIsNone(signing_mode("macos", {"C2PA4COSPLAYER_SIGNING_MACOS": "signed"}))
        self.assertIsNone(signing_mode("windows", {"C2PA4COSPLAYER_SIGNING_WINDOWS": "adhoc"}))

    def test_macos_signature_kind(self):
        # `codesign -dv --verbose=4` の出力（標準の誤りの出力）から署名の種類（P-9 の段2設計 (410) の項2）
        dev = (
            "Executable=/A.app/Contents/MacOS/a\nAuthority=Developer ID Application: Example Corp (ABCDE12345)\n"
            "Authority=Developer ID Certification Authority\nAuthority=Apple Root CA\nTeamIdentifier=ABCDE12345\n"
        )
        self.assertEqual(macos_signature_kind(dev), "developer-id")
        self.assertEqual(macos_signature_kind("Executable=/A.app/Contents/MacOS/a\nSignature=adhoc\nTeamIdentifier=not set\n"), "adhoc")
        self_signed = "Executable=/A.app/Contents/MacOS/a\nAuthority=NRSD c2pa4cosplayer self-signed\nTeamIdentifier=not set\n"
        self.assertEqual(macos_signature_kind(self_signed), "self-signed")
        self.assertIsNone(macos_signature_kind("/A.app: code object is not signed at all\n"))
        # 鎖が2つ以上でチームの無い署名（自己署名の葉でない）は分からない種類
        self.assertIsNone(macos_signature_kind("Authority=Leaf\nAuthority=Some CA\nTeamIdentifier=not set\n"))

    def test_macos_same_signer_by_form(self):
        # T-L5-01：同梱の dylib は本体と同じ形・同じ署名者で署名し直される（P-9 の段1設計 決め29・決め50）
        def dev(team):
            return (
                f"Authority=Developer ID Application: Example Corp ({team})\nAuthority=Developer ID Certification Authority\n"
                f"Authority=Apple Root CA\nTeamIdentifier={team}\n"
            )

        adhoc = "Signature=adhoc\nTeamIdentifier=not set\n"
        unsigned = "x: code object is not signed at all\n"

        def selfsigned(name):
            return f"Authority={name}\nTeamIdentifier=not set\n"

        self.assertIsNone(macos_same_signer(dev("ABCDE12345"), dev("ABCDE12345")))
        self.assertIn("署名者", macos_same_signer(dev("ABCDE12345"), dev("ZZZZZ99999")))
        self.assertIsNone(macos_same_signer(adhoc, adhoc))
        self.assertIn("形", macos_same_signer(adhoc, unsigned))
        self.assertIsNone(macos_same_signer(selfsigned("NRSD c2pa4cosplayer self-signed"), selfsigned("NRSD c2pa4cosplayer self-signed")))
        self.assertIn("署名者", macos_same_signer(selfsigned("NRSD c2pa4cosplayer self-signed"), selfsigned("Other")))
        self.assertIn("本体も署名されていない", macos_same_signer(unsigned, adhoc))
        self.assertEqual(macos_signer(dev("ABCDE12345")), ("ABCDE12345", "Developer ID Application: Example Corp (ABCDE12345)"))
        self.assertEqual(macos_signer(adhoc), (None, None))

    def test_readme_names_the_same_signers_in_three_languages(self):
        # 公式版の見分け方の署名の名は3言語の行でそろう（T-L5-05 がこの名と署名の名を照らす。P-9 の段1設計 決め48）
        names = readme_signer_names((ROOT / "README.md").read_text(encoding="utf-8"))
        for kind in ("windows", "macos"):
            self.assertEqual(len(names[kind]), 3, f"{kind}: README の3言語の行が見つからない {names[kind]}")
            self.assertEqual(len(set(names[kind])), 1, f"{kind}: 3言語の名が違う {names[kind]}")

    def test_bare_name_drops_the_annotation(self):
        self.assertEqual(bare_name("株式会社流山ソフトウェア開発（Artifact Signing の証明書）"), "株式会社流山ソフトウェア開発")
        self.assertEqual(bare_name("株式会社流山ソフトウェア開発 (Artifact Signing certificate)"), "株式会社流山ソフトウェア開発")
        self.assertEqual(bare_name("Example Co., Ltd."), "Example Co., Ltd.")

    def test_readme_signer_names_sees_a_one_language_change(self):
        # 1つの言語の行だけ名を変えた写しで、名がそろわなくなる（リポジトリの README は変えない）
        text = (ROOT / "README.md").read_text(encoding="utf-8")
        changed = text.replace("| Windows 代码签名的发布者 | —", "| Windows 代码签名的发布者 | 別の名", 1)
        self.assertNotEqual(changed, text)
        self.assertEqual(len(set(readme_signer_names(changed)["windows"])), 2)

    def test_macos_team_name_reads_the_first_developer_id_authority(self):
        out = (
            "Executable=/A.app/Contents/MacOS/a\nAuthority=Developer ID Application: Example Corp (ABCDE12345)\n"
            "Authority=Developer ID Certification Authority\nAuthority=Apple Root CA\nTeamIdentifier=ABCDE12345\n"
        )
        self.assertEqual(macos_team_name(out), "Example Corp")
        self.assertIsNone(macos_team_name("Executable=/A.app/Contents/MacOS/a\nSignature=adhoc\n"))

    def test_windows_signer_name_command_reads_the_subject_in_utf8(self):
        # この試験は dist の job で3つの OS で流れる。道の字は OS で違う（Windows は逆斜線）ので、同じ Path の値から作る
        exe = Path("C:/a/b.exe")
        cmd = windows_signer_name_command(exe)
        self.assertIn("[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false", cmd)
        self.assertIn(".SignerCertificate.GetNameInfo('SimpleName', $false)", cmd)
        self.assertIn(f"Get-AuthenticodeSignature '{exe}'", cmd)


def reuse_assets_sha256():
    """REUSE.toml の素材の目録（nrsd-sha256 を持つ注記）→ {配布物の中の相対の path: sha256}。"""
    t = tomllib.loads((ROOT / "REUSE.toml").read_text(encoding="utf-8"))
    out = {}
    for a in t.get("annotations", []):
        h = a.get("nrsd-sha256")
        if not h:
            continue
        paths = a["path"] if isinstance(a["path"], list) else [a["path"]]
        p = paths[0]
        if p.startswith("assets/"):
            out[p] = h
    return out


def reuse_assets_content_sha256():
    """REUSE.toml の素材の目録の、署名の区画を除いた中身の値（nrsd-sha256-content）→ {path: 値}（第11章 DD-11-14）。"""
    t = tomllib.loads((ROOT / "REUSE.toml").read_text(encoding="utf-8"))
    out = {}
    for a in t.get("annotations", []):
        h = a.get("nrsd-sha256-content")
        if h:
            out[a["path"] if isinstance(a["path"], str) else a["path"][0]] = h
    return out


def sha256_of(path):
    import hashlib

    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


@unittest.skipUnless(dist_dir(), "C2PA4COSPLAYER_DIST（配布物のフォルダー）が無い：CI の dist job か、cargo tauri build の後に置く")
class RealArtifacts(unittest.TestCase):
    """配布物の実物を読む（段1設計 17。T-L5-01・02・04・05・08）。"""

    # 第17稿 7.1 の表：配布物の中に要る物（resources の下）
    # 全体実装設計書 7.1 の表。同梱の TUF の組は core-ref が起点の root を読む所（P-9 の段1設計 決め45）
    REQUIRED = ["assets/fonts", "assets/models", "assets/passwords", "assets/reference/reference", "assets/reference/tuf/1.root.json", "assets/tuf/root.json", "assets/licenses.txt", "i18n/ja.json", "i18n/en.json", "i18n/zh.json"]
    LIMIT = 300 * 1024 * 1024  # 第9章 2.1

    @classmethod
    def setUpClass(cls):
        cls.dist = dist_dir()
        cls.files = sorted(p for p in cls.dist.iterdir() if p.suffix in (".AppImage", ".exe", ".dmg"))
        if not cls.files:
            raise unittest.SkipTest(f"{cls.dist} に .AppImage/.exe/.dmg が無い")
        cls.tmp = tempfile.mkdtemp(prefix="dist-")

    _roots = {}

    def extracted(self, f):
        """配布物の中の resources の根（AppImage は --appimage-extract、NSIS は 7z、DMG は CI の macOS だけ）。"""
        if f in self._roots:
            return self._roots[f]
        root = self._extract(f)
        self._roots[f] = root
        return root

    def _extract(self, f):
        out = Path(self.tmp) / f.stem
        # 前の試みが通らなかった時は場所を作り直す（失敗が後の試験に FileExistsError として続かない。決め27）
        if out.exists():
            shutil.rmtree(out, ignore_errors=True)
        out.mkdir()
        if f.suffix == ".AppImage":
            subprocess.run([str(f), "--appimage-extract"], cwd=out, check=True, capture_output=True, env={**os.environ, "APPIMAGE_EXTRACT_AND_RUN": "1"})
            return out / "squashfs-root" / "usr" / "lib" / "c2pa4cosplayer"
        if f.suffix == ".exe":
            subprocess.run(["7z", "x", "-y", str(f)], cwd=out, check=True, capture_output=True)
            return out
        if f.suffix == ".dmg":
            mount = out / "mnt"
            mount.mkdir()
            # hdiutil は一時の使用中で落ちる事がある（Tauri の DMG の台本も detach を待ちを挟んでやり直す）。3度まで試し、
            # 通らなければ終了コードと誤りの文を出す（試験の注記で訳が読めるように。P-9 の段1設計 決め27）
            for wait in (2, 4, 0):
                r = subprocess.run(["hdiutil", "attach", "-nobrowse", "-mountpoint", str(mount), str(f)], capture_output=True, text=True)
                if r.returncode == 0:
                    break
                time.sleep(wait)
            else:
                raise AssertionError(f"hdiutil attach {f.name}: exit {r.returncode}: {r.stderr.strip()} {r.stdout.strip()}")
            app = next(mount.glob("*.app"))
            return app / "Contents" / "Resources"
        raise AssertionError(f.suffix)

    def test_t_l5_02_size_within_budget(self):
        # T-L5-02
        for f in self.files:
            self.assertLessEqual(f.stat().st_size, self.LIMIT, f"{f.name}: {f.stat().st_size} bytes")

    def test_appimage_runtime_needs_no_libfuse2(self):
        # 第9章 2.1：AppImage の実行部は静的（type2-runtime。libfuse を内に持ち libfuse2 を要さない）。組む日で替わり得るので
        # （linuxdeploy の appimage の plugin は continuous）、実物の ELF に読み込み役（PT_INTERP）と読み込む部品（DT_NEEDED）が
        # 無い事を毎回見る（P-9 の段1設計 決め40）
        import struct

        for f in [p for p in self.files if p.suffix == ".AppImage"]:
            with open(f, "rb") as h:
                head = h.read(64)
                self.assertEqual(head[:4], b"\x7fELF", f.name)
                (phoff,) = struct.unpack_from("<Q", head, 32)
                phentsize, phnum = struct.unpack_from("<HH", head, 54)
                h.seek(phoff)
                ph = h.read(phentsize * phnum)
                types, needed = [], 0
                for i in range(phnum):
                    p_type, _, p_offset, _, _, p_filesz = struct.unpack_from("<IIQQQQ", ph, i * phentsize)
                    types.append(p_type)
                    if p_type == 2:  # PT_DYNAMIC
                        h.seek(p_offset)
                        dyn = h.read(p_filesz)
                        for j in range(0, len(dyn) - 15, 16):
                            tag, _ = struct.unpack_from("<qQ", dyn, j)
                            if tag == 0:
                                break
                            needed += tag == 1  # DT_NEEDED
                self.assertNotIn(3, types, f"{f.name}: 読み込み役（PT_INTERP）がある")
                self.assertEqual(needed, 0, f"{f.name}: 読み込む共有の部品（DT_NEEDED）がある")

    def test_appimage_host_libs_are_declared(self):
        # T-L5-03 の 24.04（P-10 の段1設計 決め97）：AppImage の ELF が読む部品（DT_NEEDED）のうち中に無い物は、動く機械が持つ物で、
        # tools/appimage_host_libs.txt に全部が載る（24.04 の job はその包みを入れてから起こす）。除く部品の一覧は linuxdeploy
        # （continuous）が持ち、組む日で替わり得るので、毎回の実物で見る
        apps = [p for p in self.files if p.suffix == ".AppImage"]
        if not apps:
            self.skipTest("AppImage が無い")
        readelf = shutil.which("readelf")
        self.assertIsNotNone(readelf, "readelf が無い")
        declared = appimage_host_libs()
        for f in apps:
            tree = self.extracted(f).parents[2]  # squashfs-root
            bundled, needed = set(), set()
            for p in tree.rglob("*"):
                if p.is_symlink():
                    bundled.add(p.name)
                    continue
                if not p.is_file():
                    continue
                with open(p, "rb") as h:
                    if h.read(4) != b"\x7fELF":
                        continue
                bundled.add(p.name)
                # readelf は言語の設定で「Shared library」を訳す（ja_JP では「共有ライブラリ」）ので C で読む
                out = subprocess.run([readelf, "-d", str(p)], capture_output=True, text=True, env={**os.environ, "LC_ALL": "C"}).stdout
                needed |= set(re.findall(r"\(NEEDED\)\s+Shared library: \[([^\]]+)\]", out))
            self.assertGreater(len(needed), 0, f"{f.name}: 読む部品が1つも見えない（readelf の読みの誤り）")
            missing = sorted(needed - bundled - declared.keys())
            self.assertEqual(missing, [], f"{f.name}: 同梱せず tools/appimage_host_libs.txt にも無い共有の部品")

    def test_t_l5_01_contents_and_asset_hashes(self):
        # T-L5-01
        want = reuse_assets_sha256()
        content = reuse_assets_content_sha256()
        for f in self.files:
            root = self.extracted(f)
            for rel in self.REQUIRED:
                self.assertTrue((root / rel).exists(), f"{f.name}: {rel} が無い")
            # 素材の目録の SHA-256（モデル・フォント等）。ランタイムはその OS の分だけ（tauri.<os>.conf.json）
            target = {".AppImage": "x86_64-unknown-linux-gnu", ".exe": "x86_64-pc-windows-msvc", ".dmg": "aarch64-apple-darwin"}[f.suffix]
            for rel, h in want.items():
                if rel.startswith("assets/runtime/") and f"/{target}/" not in f"/{rel}/":
                    continue
                p = root / rel
                mac_runtime = f.suffix == ".dmg" and rel.startswith("assets/runtime/")
                if mac_runtime:
                    # macOS のランタイムは Contents/Frameworks（P-9 の段1設計 決め29）
                    p = root.parent / "Frameworks" / Path(rel).name
                self.assertTrue(p.is_file(), f"{f.name}: {rel} が無い")
                if mac_runtime and sha256_of(p) != h:
                    # 組み立ては本体と同じ身元で署名し直す（Developer ID・自己署名・アドホック）。署名の形と署名者が本体と同じで、
                    # 署名の区画を除いた中身の値が目録と同じ（アプリの起動の照らしと同じ規則。第11章 DD-11-14、P-9 の段1設計 決め51）
                    self.assert_signed_like_main(root.parent, p)
                    got = load("macho_content_hash").content_sha256(p.read_bytes())
                    self.assertEqual(got, content.get(rel), f"{f.name}: {rel} の署名の区画を除いた中身の値が目録と違う")
                    continue
                self.assertEqual(sha256_of(p), h, f"{f.name}: {rel} の SHA-256 が目録と違う")

    def main_executable(self, f):
        """配布物の主の実行物（AppImage は usr/bin、NSIS は取り出した .exe、DMG は Contents/MacOS）。"""
        root = self.extracted(f)
        if f.suffix == ".AppImage":
            return root.parent.parent / "bin" / "c2pa4cosplayer"
        if f.suffix == ".exe":
            return next(p for p in root.rglob("*.exe") if p.name.lower() == "c2pa4cosplayer.exe")
        return next((root.parent / "MacOS").iterdir())

    def test_t_l5_08_dependency_list_embedded(self):
        # T-L5-08（cargo-auditable の埋め込み。DD-11-12）：release・preview は `cargo auditable` で組み、依りの一覧を名
        # `.dep-v0` の節に入れる（cargo-auditable 0.7.8 の object_file.rs。ELF・PE・Mach-O で同じ名）。CI の dist は
        # auditable で組まないので、release・preview の段が置く印の時だけ見る（P-9 の段1設計 決め46）
        if os.environ.get("C2PA4COSPLAYER_DIST_AUDITABLE") != "1":
            self.skipTest("cargo auditable で組んだ配布物でない（release・preview の段が印を置く）")
        for f in self.files:
            exe = self.main_executable(f)
            # assertIn はバイトの全部を誤りの文に出す（数十 MB）ので、真偽で見る
            found = b".dep-v0" in exe.read_bytes()
            self.assertTrue(found, f"{f.name}: {exe.name} に依りの一覧（.dep-v0）が無い")

    def assert_signed_like_main(self, contents, lib):
        """署名ありの .app：その物の署名が本体と同じ形・同じ署名者（Developer ID はチーム、自己署名は葉の名、アドホックは形）で、
        `codesign --verify --strict` が通る（Apple の道具で。P-9 の段1設計 決め29・決め50）。"""
        def display(p):
            return subprocess.run(["codesign", "-dv", "--verbose=4", str(p)], capture_output=True, text=True).stderr

        main = next((contents / "MacOS").iterdir())
        m, l = display(main), display(lib)
        why = macos_same_signer(m, l)
        self.assertIsNone(why, f"{lib.name}: {why}: 本体 {m.strip()} / 同梱 {l.strip()}")
        r = subprocess.run(["codesign", "--verify", "--strict", str(lib)], capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, f"{lib.name}: {r.stderr.strip()}")

    def test_t_l5_08_license_list_bundled(self):
        # T-L5-08（ライセンスの一覧の分。SBOM・attestations は release.yml）
        for f in self.files:
            text = (self.extracted(f) / "assets/licenses.txt").read_text(encoding="utf-8", errors="replace")
            self.assertIn("Apache-2.0", text)
            self.assertGreater(len(text), 10_000, f"{f.name}: ライセンスの一覧が短い（置き物のまま？）")
            # 配る実行物の依り（殻）から作った一覧（P-10 の段1設計 決め35 (b)）
            self.assertRegex(text, r"(?:使う部品: |, )tauri \d+\.\d+\.\d+", f"{f.name}: 殻の依りが一覧に無い")

    def test_t_l5_04_macos_minos(self):
        # T-L5-04。下限は tauri.macos.conf.json の minimumSystemVersion から読む（第11章 3.1。P-9 の段1設計 決め26）
        dmgs = [f for f in self.files if f.suffix == ".dmg"]
        if not dmgs:
            self.skipTest("DMG が無い（macOS の CI だけ）")
        floor = macos_floor()
        for f in dmgs:
            # Contents の下の全部（ランタイムは Frameworks。P-9 の段1設計 決め29）。空のまま通らない
            libs = sorted(self.extracted(f).parent.rglob("*.dylib"))
            self.assertTrue(libs, f"{f.name}: dylib が無い")
            for lib in libs:
                out = subprocess.run(["otool", "-l", str(lib)], capture_output=True, text=True, check=True).stdout
                m = re.search(r"minos (\d+)\.(\d+)", out)
                self.assertIsNotNone(m, lib.name)
                self.assertLessEqual((int(m.group(1)), int(m.group(2))), floor, f"{lib.name}: minos {m.group(0)}")

    def test_t_l5_05_signatures_present(self):
        # T-L5-05。Windows は Authenticode、macOS は codesign。判定は workflow が置く署名の形で選ぶ（資格がある時だけ署名する。
        # 第9章 DD-9-1・3.1。P-9 の段1設計 決め49）。形が無い・知らない時は飛ばさず赤（P-10 の段1設計 決め79 の止め方のまま）
        # 署名した者の名は、資格で署名した形（signed・developer-id）の時だけ README の公式版の見分け方の名と照らす（要件 R-9-2-1。
        # 違えば本当の名で README を直す。P-9 の段1設計 決め48）
        names = readme_signer_names((ROOT / "README.md").read_text(encoding="utf-8"))
        for f in self.files:
            if f.suffix == ".exe":
                mode = signing_mode("windows")
                if mode is None:
                    self.fail(f"{f.name}: 署名の形 C2PA4COSPLAYER_SIGNING_WINDOWS が無い・知らない値（{SIGNING_MODES['windows']}）")
                r = subprocess.run(["powershell", "-NoProfile", "-Command", f"(Get-AuthenticodeSignature '{f}').Status"], capture_output=True, text=True)
                if mode == "unsigned":
                    # 署名を外す重ねが効いた事を見る
                    self.assertEqual(r.stdout.strip(), "NotSigned", f"{f.name}: 署名の無い形で組んだのに署名の状態が違う")
                    continue
                self.assertEqual(r.stdout.strip(), "Valid", f"{f.name}: Authenticode の署名が無い")
                r = subprocess.run(["powershell", "-NoProfile", "-Command", windows_signer_name_command(f)], capture_output=True, text=True, encoding="utf-8")
                signer = r.stdout.strip().lstrip("﻿")
                self.assertEqual(signer, (names["windows"] or [None])[0], f"{f.name}: 署名の証明書の主体の名が README の値と違う")
            elif f.suffix == ".dmg":
                mode = signing_mode("macos")
                if mode is None:
                    self.fail(f"{f.name}: 署名の形 C2PA4COSPLAYER_SIGNING_MACOS が無い・知らない値（{SIGNING_MODES['macos']}）")
                app = next((self.extracted(f).parent.parent).glob("*.app"), None) or self.extracted(f).parent.parent
                # 署名と、Developer ID の時は公証の票（P-9 の段1設計 決め47）
                for label, cmd in macos_signature_commands(f, app, mode):
                    r = subprocess.run(cmd, capture_output=True, text=True)
                    self.assertEqual(r.returncode, 0, f"{f.name}: {label} が通らない: {r.stderr.strip()}")
                r = subprocess.run(["codesign", "-dv", "--verbose=4", str(app)], capture_output=True, text=True)
                self.assertEqual(macos_signature_kind(r.stderr), mode, f"{f.name}: 署名の種類が形と違う: {r.stderr.strip()}")
                if mode == "developer-id":
                    self.assertEqual(macos_team_name(r.stderr), (names["macos"] or [None])[0], f"{f.name}: Developer ID のチーム名が README の値と違う")
            else:
                self.skipTest("AppImage は署名を持たない（更新の電子署名は minisign。第9章 3.1）")


if __name__ == "__main__":
    unittest.main()
