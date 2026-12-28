# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""P-12 の道具の試験（段1設計 5）。python3 -m unittest discover -s tools/tests で回す（repo-check からも）。"""
import base64
import datetime as dt
import importlib.util
import json
import re
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parent.parent.parent
TOOLS = ROOT / "tools"


def load(name):
    spec = importlib.util.spec_from_file_location(name, TOOLS / f"{name}.py")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


class ReadmeDist(unittest.TestCase):
    def test_readme_recommends_disk_encryption_in_three_languages(self):
        # 第13章 H-38 の手当て「初回の案内と README で OS の暗号化を勧める」の README の側（初回の案内は G-01 の文言
        # g01.pc_encryption_*）。日英中の節ごとに Windows・Linux の名、macOS は日英が FileVault・中が 文件保险箱
        t = (ROOT / "README.md").read_text(encoding="utf-8")
        self.assertEqual(t.count("BitLocker"), 3)
        self.assertEqual(t.count("LUKS"), 3)
        self.assertEqual(t.count("FileVault"), 2)
        self.assertEqual(t.count("文件保险箱"), 1)

    def test_windows_install_screens_carry_microsofts_statement(self):
        # Microsoft の画面の写しは「Used with permission from Microsoft.」の一文と製品の正式な名で使う（法務調査 L-35。
        # P-11 の段1設計 25）。3つの言語の節の Windows の画像の行の次の行に一文、節ごとに正式な名、略した名は無い
        t = (ROOT / "README.md").read_text(encoding="utf-8")
        starts = [t.index(h) for h in ("\n## 日本語", "\n## 中文", "\n## English", "\n## Documents")]
        for begin, end in zip(starts, starts[1:]):
            lines = t[begin:end].splitlines()
            shots = [i for i, line in enumerate(lines) if "/install/windows-1.png" in line]
            self.assertEqual(len(shots), 1, lines[1])
            self.assertEqual(lines[shots[0] + 1].strip(), "Used with permission from Microsoft.", lines[1])
            self.assertIn("Microsoft Defender SmartScreen", t[begin:end], lines[1])
        self.assertNotIn("Windows 10 / 11", t)

    def test_rewrites_only_the_blocks(self):
        rd = load("readme_dist")
        text = (
            "head\n<!-- dist:ja:begin -->\nold\n<!-- dist:ja:end -->\nmid\n"
            "<!-- dist:zh:begin -->\nold\n<!-- dist:zh:end -->\n"
            "<!-- dist:en:begin -->\nold\n<!-- dist:en:end -->\ntail\n"
        )
        rows = [("a" * 64, "app_2026.11.1_x64-setup.exe"), ("b" * 64, "app_2026.11.1_aarch64.dmg"), ("c" * 64, "app_2026.11.1_amd64.AppImage"), ("d" * 64, "SBOM.json")]
        out = rd.rewrite(text, "2026.11.1", rows, "https://github.com/o/r/releases/download/v2026.11.1", "https://b.oss/release/2026.11.1", "e" * 64)
        self.assertTrue(out.startswith("head\n") and out.endswith("tail\n"))
        self.assertIn("\nmid\n", out)
        self.assertNotIn("old", out)
        lines_with_exe = [l for l in out.splitlines() if "app_2026.11.1_x64-setup.exe" in l]
        self.assertEqual(len(lines_with_exe), 3 + 1)  # ja・en・zh ＋ zh のミラー
        self.assertIn("https://b.oss/release/2026.11.1/app_2026.11.1_amd64.AppImage", out)
        self.assertNotIn("SBOM.json", out)
        self.assertIn("`" + "e" * 64 + "`", out)
        ja = out[out.find("dist:ja:begin"):out.find("dist:ja:end")]
        self.assertNotIn("b.oss", ja, "ミラーは中文の区画だけ")
        self.assertIn("flatpak install flathub jp.nrsd.c2pa4cosplayer", ja)

    def test_reads_sha256sums_and_rejects_bad_lines(self):
        rd = load("readme_dist")
        with tempfile.TemporaryDirectory() as d:
            p = Path(d) / "SHA256SUMS"
            p.write_text("a" * 64 + "  x.exe\n" + "b" * 64 + " *y.dmg\n\n", encoding="utf-8")
            self.assertEqual(rd.read_sums(p), [("a" * 64, "x.exe"), ("b" * 64, "y.dmg")])
            p.write_text("nothex  x.exe\n", encoding="utf-8")
            with self.assertRaises(SystemExit):
                rd.read_sums(p)

    def test_verify_sums_give_one_hash_per_language(self):
        rd = load("readme_dist")
        with tempfile.TemporaryDirectory() as d:
            p = Path(d) / "verify-sha256.txt"
            p.write_text("1" * 64 + "  ja/verify.html\n" + "2" * 64 + "  zh/verify.html\n" + "3" * 64 + "  en/verify.html\n", encoding="utf-8")
            sums = rd.read_verify_sums(p)
            self.assertEqual(sums, {"ja": "1" * 64, "zh": "2" * 64, "en": "3" * 64})
            text = "<!-- dist:ja:begin -->\n<!-- dist:ja:end -->\n<!-- dist:zh:begin -->\n<!-- dist:zh:end -->\n<!-- dist:en:begin -->\n<!-- dist:en:end -->\n"
            out = rd.rewrite(text, "1.0.0", [("a" * 64, "x.exe")], "https://example.test/dl", None, sums)
            ja = out[out.find("dist:ja:begin"):out.find("dist:ja:end")]
            en = out[out.find("dist:en:begin"):out.find("dist:en:end")]
            self.assertIn("1" * 64, ja)
            self.assertNotIn("3" * 64, ja)
            self.assertIn("3" * 64, en)
            p.write_text("1" * 64 + "  ja/verify.html\n", encoding="utf-8")
            with self.assertRaises(SystemExit):
                rd.read_verify_sums(p)

    def test_real_readme_has_the_blocks(self):
        rd = load("readme_dist")
        text = (ROOT / "README.md").read_text(encoding="utf-8")
        out = rd.rewrite(text, "0.0.0", [("f" * 64, "x.exe")], "https://example.test/dl")
        self.assertEqual(out.count("<!-- dist:ja:begin -->"), 1)


class CryptoComponents(unittest.TestCase):
    def test_selection_and_allowlist(self):
        cc = load("crypto_components")
        self.assertTrue(cc.crypto_like("aes-gcm"))
        self.assertTrue(cc.crypto_like("ed25519-dalek"))
        self.assertTrue(cc.crypto_like("age"))
        self.assertFalse(cc.crypto_like("image"), "image は age を含むが暗号ではない")
        self.assertFalse(cc.crypto_like("events-universal"), "universal は rsa を含むが暗号ではない")
        self.assertTrue(cc.crypto_like("rsa"))
        self.assertFalse(cc.crypto_like("serde"))
        found, unknown = cc.report({"aes", "serde", "mystery-cipher"}, {"aes"})
        self.assertEqual(found, ["aes", "mystery-cipher"])
        self.assertEqual(unknown, ["mystery-cipher"])

    def test_current_lockfiles_have_no_unknown_crypto(self):
        cc = load("crypto_components")
        names = cc.cargo_names(ROOT / "dev/src/Cargo.lock") | cc.npm_names(ROOT / "ui/package-lock.json")
        _, unknown = cc.report(names, cc.load_allow(TOOLS / "crypto_allowlist.txt"))
        self.assertEqual(unknown, [], "新しい暗号の部品は第9章 6.3 で確かめて allowlist へ")


class ColrCompare(unittest.TestCase):
    """COLRv1 の描画の Skia との見比べの値（core-render の段1設計 決め27）。numpy が要る（CI の test の job は入れる）。"""

    def setUp(self):
        try:
            import numpy  # noqa: F401
        except ImportError:
            self.skipTest("numpy が無い")

    def test_metrics_catch_a_patch_and_soften_edge_pixels(self):
        import numpy as np
        cc = load("colr_compare")
        gray = np.zeros((64, 64, 4))
        same = cc.metrics(gray, gray)
        self.assertEqual((same["mean"], same["blur_max"]), (0.0, 0.0))
        # 3×3 の黒い不透明の染み：ならした差の最大は灰（128）との差そのもの
        patch = gray.copy()
        patch[30:33, 30:33] = [0, 0, 0, 255]
        m = cc.metrics(patch, gray)
        self.assertAlmostEqual(m["blur_max"], 128.0)
        self.assertGreater(m["blur_max"], cc.BLUR_MAX)
        # 縁の1画素だけの違いは、ならすと 1/9 に
        dot = gray.copy()
        dot[10, 10] = [0, 0, 0, 255]
        self.assertLess(cc.metrics(dot, gray)["blur_max"], cc.BLUR_MAX)
        self.assertLess(cc.metrics(dot, gray)["mean"], cc.MEAN_MAX)


class ColrCompareFailures(unittest.TestCase):
    def test_failures_before_the_comparison_are_annotated(self):
        # CI の記録は認証が無いと読めないので、見比べの前の落ち（部品の読み込み等）も訳を注記に出す（`b8e0cd79` の回は
        # 注記なしに終了コード 1 だった。core-render の段1設計 決め28）。読み込みは部品を None にして必ず落とす
        import contextlib
        import io

        cc = load("colr_compare")
        with tempfile.TemporaryDirectory() as d:
            dump = Path(d) / "colr.bin"
            dump.write_bytes(b"\0" * (4 + cc.SIZE * cc.SIZE * 4))
            out = io.StringIO()
            with mock.patch.dict(sys.modules, {"numpy": None, "skia": None}), contextlib.redirect_stdout(out):
                rc = cc.main([str(Path(d) / "x.ttf"), str(dump)])
        self.assertEqual(rc, 1)
        self.assertIn("::error title=colr-compare::", out.getvalue())
        self.assertIn("numpy", out.getvalue())


class FetchC2paTestfiles(unittest.TestCase):
    """C2PA の公開の試験ファイルの取得（tools/fetch_c2pa_testfiles.py。試験の設計書 04 の D-2、P-10 の段1設計 決め104）。"""

    def test_list_is_well_formed(self):
        ft = load("fetch_c2pa_testfiles")
        items = ft.entries(ft.LIST.read_text(encoding="utf-8"))
        names = [Path(p).name for _, p in items]
        # good と bad と、core-sign の墨消しの試験のカメラの見本
        for n in [
            "adobe-20220124-CA.jpg",
            "adobe-20220124-E-sig-CA.jpg",
            "adobe-20220124-E-dat-CA.jpg",
            "nikon-20221019-building.jpeg",
            "truepic-20230212-camera.jpg",
        ]:
            self.assertIn(n, names)
        self.assertEqual(len(set(names)), len(names), "置く名が重ならない")

    def test_entries_refuse_malformed_lines(self):
        ft = load("fetch_c2pa_testfiles")
        for bad in ["abc  legacy/x.jpg", "0" * 64 + "  ../x.jpg", "0" * 64 + "  other/x.jpg", "0" * 64 + " legacy/x.jpg"]:
            with self.assertRaises(ValueError, msg=bad):
                ft.entries(bad)

    def test_place_checks_the_hash_and_skips_present_files(self):
        ft = load("fetch_c2pa_testfiles")
        good, wrong = b"good bytes", b"wrong bytes"
        items = [(ft.sha256(good), "legacy/1.4/a.jpg"), (ft.sha256(good), "legacy/1.4/b.jpg")]
        calls = []

        def fetch(url):
            calls.append(url)
            return good if url.endswith("a.jpg") else wrong

        with tempfile.TemporaryDirectory() as d:
            dest = Path(d)
            self.assertEqual(ft.place(dest, items, fetch=fetch), ["legacy/1.4/b.jpg"])
            self.assertEqual((dest / "a.jpg").read_bytes(), good)
            self.assertFalse((dest / "b.jpg").exists(), "合わない物は置かない")
            self.assertTrue(all(u.startswith(ft.BASE) for u in calls))
            # 2度目：同じハッシュの物は取らない
            calls.clear()
            ft.place(dest, items[:1], fetch=fetch)
            self.assertEqual(calls, [])

    def test_fetch_retries_temporary_http_answers(self):
        # 429 と 5xx は一時の答えとして3度まで試し、ほかの 4xx はすぐ投げる（P-10 の段1設計 決め111）
        import urllib.error

        ft = load("fetch_c2pa_testfiles")
        calls = []

        class Resp:
            def __enter__(self):
                return self

            def __exit__(self, *a):
                return False

            def read(self):
                return b"ok"

        def answers(*codes):
            def urlopen(req, timeout):
                calls.append(req.full_url)
                if len(calls) <= len(codes):
                    raise urllib.error.HTTPError(req.full_url, codes[len(calls) - 1], "x", None, None)
                return Resp()

            return urlopen

        for codes in ((503, 503), (429,), (502,)):
            calls.clear()
            with mock.patch("urllib.request.urlopen", answers(*codes)), mock.patch("time.sleep", lambda s: None):
                self.assertEqual(ft.fetch_bytes("https://example.invalid/x"), b"ok", codes)
            self.assertEqual(len(calls), len(codes) + 1, codes)
        calls.clear()
        with mock.patch("urllib.request.urlopen", answers(404)), mock.patch("time.sleep", lambda s: None):
            with self.assertRaises(urllib.error.HTTPError):
                ft.fetch_bytes("https://example.invalid/y")
        self.assertEqual(len(calls), 1)

    def test_main_reports_a_failed_fetch_as_an_annotation(self):
        # 取れない時は CI の注記に訳を出して1を返す（落ちた訳を記録なしで読む。P-10 の段1設計 決め111）
        import contextlib
        import io
        import urllib.error

        ft = load("fetch_c2pa_testfiles")

        def gone(url):
            raise urllib.error.HTTPError(url, 503, "Service Unavailable", None, None)

        with tempfile.TemporaryDirectory() as d, mock.patch.object(ft, "fetch_bytes", gone), mock.patch.dict(os.environ, {"GITHUB_ACTIONS": "true"}):
            out = io.StringIO()
            with contextlib.redirect_stdout(out), contextlib.redirect_stderr(io.StringIO()):
                code = ft.main([d])
        self.assertEqual(code, 1)
        self.assertIn("::error title=C2PA の試験ファイル::", out.getvalue())
        self.assertIn("503", out.getvalue())


class FetchBundlerTools(unittest.TestCase):
    """組む時に tauri-bundler が網から取る道具を、試し直す口で先に置く（tools/fetch_bundler_tools.py。P-10 の段1設計 決め120）。"""

    def test_appimage_places_the_five_tools_and_keeps_what_exists(self):
        fb = load("fetch_bundler_tools")
        asked = []

        def get(url):
            asked.append(url)
            return url.encode()

        with tempfile.TemporaryDirectory() as d:
            dest = Path(d)
            (dest / "AppRun-x86_64").write_bytes(b"old")
            got = fb.appimage(dest, get=get)
            names = [n for n, _, _ in fb.APPIMAGE]
            self.assertEqual(got, names[1:], "在る物は取らない")
            self.assertEqual((dest / "AppRun-x86_64").read_bytes(), b"old")
            for name, url, _ in fb.APPIMAGE[1:]:
                self.assertEqual((dest / name).read_bytes(), url.encode())
                if os.name == "posix":
                    self.assertTrue(os.access(dest / name, os.X_OK), name)
        self.assertEqual(len(asked), 4)
        # bundler の源（linuxdeploy.rs 223〜262行）の名と同じ並び
        self.assertEqual(
            names,
            [
                "AppRun-x86_64",
                "linuxdeploy-x86_64.AppImage",
                "linuxdeploy-plugin-gtk.sh",
                "linuxdeploy-plugin-gstreamer.sh",
                "linuxdeploy-plugin-appimage.AppImage",
            ],
        )

    def test_appimage_stops_on_a_required_tool_and_goes_on_without_the_optional_one(self):
        import urllib.error

        fb = load("fetch_bundler_tools")

        def gone(url):
            raise urllib.error.HTTPError(url, 503, "Service Unavailable", None, None)

        with tempfile.TemporaryDirectory() as d:
            with self.assertRaises(urllib.error.HTTPError):
                fb.appimage(Path(d), get=gone)
        warned = []
        last = fb.APPIMAGE[-1][1]
        with tempfile.TemporaryDirectory() as d:
            got = fb.appimage(Path(d), get=lambda u: gone(u) if u == last else b"x", warn=warned.append)
        self.assertEqual(len(got), 4)
        self.assertEqual(len(warned), 1)
        self.assertIn("linuxdeploy-plugin-appimage.AppImage", warned[0])

    def test_nsis_extracts_renames_and_places_the_plugin(self):
        import hashlib
        import io
        import zipfile

        fb = load("fetch_bundler_tools")
        buf = io.BytesIO()
        with zipfile.ZipFile(buf, "w") as z:
            z.writestr("nsis-3.11/makensis.exe", b"mk")
            z.writestr("nsis-3.11/Include/MUI2.nsh", b"inc")
        archive, dll = buf.getvalue(), b"dll"
        bodies = {fb.NSIS_URL: archive, fb.NSIS_UTILS_URL: dll}
        sha = {"NSIS_SHA1": hashlib.sha1(archive).hexdigest(), "NSIS_UTILS_SHA1": hashlib.sha1(dll).hexdigest()}
        with tempfile.TemporaryDirectory() as d, mock.patch.multiple(fb, **sha):
            dest = Path(d)
            self.assertEqual(fb.nsis(dest, get=bodies.__getitem__), ["NSIS"])
            self.assertEqual((dest / "NSIS" / "makensis.exe").read_bytes(), b"mk")
            self.assertEqual((dest / "NSIS" / "Include" / "MUI2.nsh").read_bytes(), b"inc")
            plugin = dest / "NSIS" / "Plugins" / "x86-unicode" / "additional" / "nsis_tauri_utils.dll"
            self.assertEqual(plugin.read_bytes(), dll)
            self.assertFalse((dest / "nsis-3.11").exists())
            # 在れば何もしない
            self.assertEqual(fb.nsis(dest, get=lambda u: self.fail(u)), [])

    def test_nsis_refuses_a_mismatched_archive(self):
        fb = load("fetch_bundler_tools")
        with tempfile.TemporaryDirectory() as d:
            with self.assertRaises(ValueError):
                fb.nsis(Path(d), get=lambda u: b"not the archive")
            self.assertFalse((Path(d) / "NSIS").exists())

    def test_versions_match_the_workflows_and_the_tool_runs_before_the_bundle(self):
        # 道具の URL は tauri-cli の固定の版の bundler の物：workflow の tauri-cli の版と道具の中の版をそろえる。Linux と
        # Windows の脚は `cargo tauri build` の段より前に道具を流す
        fb = load("fetch_bundler_tools")
        wf = ROOT / ".github" / "workflows"
        for name in ("ci.yml", "release.yml", "preview.yml"):
            text = (wf / name).read_text(encoding="utf-8")
            self.assertIn(f"cargo install tauri-cli@{fb.TAURI_CLI} --locked", text, name)
            fetch_at = text.index("tools/fetch_bundler_tools.py")
            build_at = [m.start() for m in re.finditer(r"cargo tauri build", text)]
            bundling = [b for b in build_at if "--no-bundle" not in text[b : text.index("\n", b)]]
            self.assertTrue(bundling, name)
            self.assertLess(fetch_at, bundling[0], name)
            self.assertIn("matrix.name != 'macos'", text[fetch_at - 300 : fetch_at], name)


class MachoContentHash(unittest.TestCase):
    """Mach-O の署名の区画を除いた中身の SHA-256（tools/macho_content_hash.py。第11章 DD-11-14、core-mark の段1設計 決め26）。"""

    @staticmethod
    def sample(sig_len=32, sig_byte=0xAA, vmsize=0x4000, pad=0, flip=False):
        # core-mark の試験の macho_signed_like と同じ形（頭、__LINKEDIT、LC_CODE_SIGNATURE、40バイトの中身、詰め物、署名の区画）
        import struct

        content = bytearray(range(1, 41))
        if flip:
            content[7] ^= 0xFF
        header = struct.pack("<8I", 0xFEEDFACF, 0x0100000C, 0, 6, 2, 88, 0, 0)
        seg = struct.pack("<II16sQQQQIIII", 0x19, 72, b"__LINKEDIT", 0x4000, vmsize, 120, 40 + pad + sig_len, 1, 1, 0, 0)
        sig = struct.pack("<4I", 0x1D, 16, 120 + 40 + pad, sig_len)
        return header + seg + sig + bytes(content) + bytes(pad) + bytes([sig_byte]) * sig_len

    def test_same_value_as_core_mark_and_only_resigning_fields_are_ignored(self):
        mh = load("macho_content_hash")
        a = mh.content_sha256(self.sample())
        # core-mark の tests.rs の SAMPLE_CONTENT_SHA256 と同じ値（片方の規則だけを変えるとどちらかが落ちる）
        self.assertEqual(a, "caaa912645bbe49aadcde47712b232f4a04b066ab956e288fd2021f05b9d4b47")
        self.assertEqual(mh.content_sha256(self.sample(48, 0xBB, 0x8000)), a, "署名の区画と大きさの欄")
        self.assertEqual(mh.content_sha256(self.sample(pad=16)), a, "署名の前の詰め物")
        self.assertNotEqual(mh.content_sha256(self.sample(flip=True)), a, "中身の1バイト")
        self.assertIsNone(mh.content_sha256(b"\x7fELF" + bytes(60)))
        self.assertIsNone(mh.content_sha256(self.sample()[:100]))

    def test_catalog_has_the_content_value_only_for_the_macos_runtime(self):
        import tomllib

        notes = tomllib.loads((ROOT / "REUSE.toml").read_text(encoding="utf-8"))["annotations"]
        runtimes = {a["nrsd-target"]: a for a in notes if a.get("nrsd-kind") == "runtime"}
        self.assertRegex(runtimes["aarch64-apple-darwin"].get("nrsd-sha256-content", ""), r"^[0-9a-f]{64}$")
        others = [t for t, a in runtimes.items() if t != "aarch64-apple-darwin" and "nrsd-sha256-content" in a]
        self.assertEqual(others, [], "署名し直すのは macOS のランタイムだけ")

    def test_command_prints_the_value_or_fails(self):
        with tempfile.TemporaryDirectory() as d:
            good, bad = Path(d) / "lib", Path(d) / "elf"
            good.write_bytes(self.sample())
            bad.write_bytes(b"\x7fELF" + bytes(60))
            r = subprocess.run([sys.executable, str(TOOLS / "macho_content_hash.py"), str(good)], capture_output=True, text=True)
            self.assertEqual((r.returncode, r.stdout.strip()), (0, load("macho_content_hash").content_sha256(self.sample())))
            r = subprocess.run([sys.executable, str(TOOLS / "macho_content_hash.py"), str(bad)], capture_output=True, text=True)
            self.assertEqual(r.returncode, 1)


class HttpGet(unittest.TestCase):
    """道具が網から読む口（tools/http_get.py。P-10 の段1設計 決め115。決め111 (a) の規則）。"""

    class Resp:
        def __enter__(self):
            return self

        def __exit__(self, *a):
            return False

        def read(self):
            return b"ok"

    def test_temporary_answers_are_tried_three_times(self):
        import urllib.error

        hg = load("http_get")
        calls, sleeps = [], []

        def script(*steps):
            def urlopen(req, timeout):
                calls.append(req)
                step = steps[len(calls) - 1] if len(calls) <= len(steps) else None
                if isinstance(step, int):
                    raise urllib.error.HTTPError(req.full_url, step, "x", None, None)
                if step == "net":
                    raise urllib.error.URLError("temporary failure in name resolution")
                return self.Resp()

            return urlopen

        for steps, n in (((503, 503), 3), ((429,), 2), (("net",), 2), ((500, "net"), 3)):
            calls.clear()
            with mock.patch("urllib.request.urlopen", script(*steps)), mock.patch("time.sleep", sleeps.append):
                self.assertEqual(hg.get("https://example.invalid/x"), b"ok", steps)
            self.assertEqual(len(calls), n, steps)
        calls.clear()
        sleeps.clear()
        with mock.patch("urllib.request.urlopen", script(404)), mock.patch("time.sleep", sleeps.append):
            with self.assertRaises(urllib.error.HTTPError):
                hg.get("https://example.invalid/y")
        self.assertEqual((len(calls), sleeps), (1, []))
        calls.clear()
        with mock.patch("urllib.request.urlopen", script("net", "net", "net", "net")), mock.patch("time.sleep", sleeps.append):
            with self.assertRaises(urllib.error.URLError):
                hg.get("https://example.invalid/z")
        self.assertEqual((len(calls), sleeps), (3, [10, 10]))

    def test_headers_are_sent_and_reasons_are_one_line(self):
        import urllib.error

        hg = load("http_get")
        seen = []

        def urlopen(req, timeout):
            seen.append((dict(req.header_items()), timeout))
            return self.Resp()

        with mock.patch("urllib.request.urlopen", urlopen):
            hg.get("https://example.invalid/x", {"Authorization": "Bearer t0ken"}, user_agent="probe/1", timeout=30)
        headers, timeout = seen[0]
        self.assertEqual((headers.get("User-agent"), headers.get("Authorization"), timeout), ("probe/1", "Bearer t0ken", 30))
        self.assertEqual(hg.reason(urllib.error.HTTPError("https://example.invalid/x", 503, "x", None, None)), "HTTP 503")
        self.assertEqual(hg.reason(urllib.error.URLError("first line\nsecond line")), "first line")
        self.assertEqual(hg.reason(TimeoutError("timed out")), "TimeoutError: timed out")

    def test_tools_that_annotate_reset_stdout_to_utf8(self):
        # 注記を書く道具は main の始めに known_red の utf8_stdout() を呼ぶ（Windows の Python はパイプへ cp1252 で書き、
        # 日本語の注記で落ちて注記が出ない。CLAUDE.local.md 8.7、P-10 の段1設計 決め117）
        missing = sorted(
            p.name
            for p in TOOLS.glob("*.py")
            if re.search(r"::(error|warning|notice)", p.read_text(encoding="utf-8")) and "utf8_stdout()" not in p.read_text(encoding="utf-8")
        )
        self.assertEqual(missing, [])

    def test_only_the_shared_reader_calls_urlopen(self):
        # 決め115 (e)：網を読む門の道具は共通の口で読む（同じ穴を別の塞ぎ方にしない）。届くかを測る check_windows は除く
        callers = sorted(p.name for p in TOOLS.glob("*.py") if "urlopen(" in p.read_text(encoding="utf-8"))
        self.assertEqual(callers, ["check_windows.py", "http_get.py"])


class TrialKit(unittest.TestCase):
    """試行の作業の束（tools/trial_kit.py。試験の設計書 04 の D-6、P-12 の段1設計 決め30）。"""

    def test_photo_list_has_fifty_public_domain_photos(self):
        tk = load("trial_kit")
        items = tk.entries(tk.LIST.read_text(encoding="utf-8"))
        self.assertEqual(len(items), 50)
        self.assertEqual(len({oid for _, oid, _ in items}), 50, "物の番号が重ならない")
        self.assertEqual(len({d for d, _, _ in items}), 50, "同じ画像が重ならない")

    def test_entries_refuse_malformed_lines(self):
        tk = load("trial_kit")
        for bad in [
            "0" * 64 + "  1  http://images.metmuseum.org/a.jpg",
            "0" * 64 + "  x  https://images.metmuseum.org/a.jpg",
            "0" * 64 + "  1  https://example.org/a.jpg",
            "abc  1  https://images.metmuseum.org/a.jpg",
        ]:
            with self.assertRaises(ValueError, msg=bad):
                tk.entries(bad)

    def test_place_photos_checks_the_hash_and_readme_names_every_source(self):
        tk = load("trial_kit")
        good = b"photo bytes"
        items = [(tk.sha256(good), "11", "https://images.metmuseum.org/a.jpg"), (tk.sha256(good), "22", "https://images.metmuseum.org/b.jpg")]

        def fetch(url):
            return good if url.endswith("a.jpg") else b"other"

        with tempfile.TemporaryDirectory() as d:
            dest = Path(d)
            self.assertEqual(tk.place_photos(dest, items, fetch=fetch), ["22"])
            self.assertEqual((dest / "photos" / "met-11.jpg").read_bytes(), good)
            self.assertFalse((dest / "photos" / "met-22.jpg").exists())
        text = tk.readme(items)
        for _, oid, _ in items:
            self.assertIn(f"{tk.OBJECT_PAGE}{oid}", text)
        self.assertIn("CC0", text)
        self.assertIn("photos-cosplay", text)
        # 入れ方は README の 3（署名の無いプレビュー版の警告の進め方。P-12 の段1設計 決め46）
        self.assertIn("README の「3. 入れ方」", text)
        ten = next((TOOLS / "runbooks").glob("10_*.md")).read_text(encoding="utf-8")
        trial = ten[ten.index("## 利用者の試行") : ten.index("## 見やすさ")]
        for word in ("README の「3. 入れ方」", "課題に数えない", "Smart App Control"):
            self.assertIn(word, trial)

    def test_cosplay_photos_are_required_and_copied(self):
        # T-U-05 は第4章 7.2 のとおりコスプレ写真で測る（P-12 の段1設計 決め30 の改め）
        tk = load("trial_kit")
        with tempfile.TemporaryDirectory() as d:
            dest, src = Path(d) / "kit", Path(d) / "src"
            src.mkdir()
            (src / "a.jpg").write_bytes(b"jpg")
            (src / "b.PNG").write_bytes(b"png")
            (src / "notes.txt").write_text("x")
            self.assertEqual(tk.place_cosplay(dest, src), 2)
            self.assertEqual(sorted(p.name for p in (dest / "photos-cosplay").iterdir()), ["a.jpg", "b.PNG"])
            with mock.patch("sys.stderr", new=open(os.devnull, "w")) as err:
                try:
                    with self.assertRaises(SystemExit) as cm:
                        tk.main([str(dest)])
                    self.assertEqual(cm.exception.code, 2, "--cosplay が無ければ止まる")
                    self.assertEqual(tk.main([str(dest), "--cosplay", str(Path(d) / "none")]), 1)
                finally:
                    err.close()


class CheckVendored(unittest.TestCase):
    """手で直して置く外の部品の確かめ（tools/check_vendored.py。core-common の段1設計 決め57）。"""

    def quiet_main(self, cv, argv):
        with mock.patch("sys.stdout", new=open(os.devnull, "w")) as out:
            try:
                return cv.main(argv)
            finally:
                out.close()

    def test_repository_is_consistent(self):
        cv = load("check_vendored")
        self.assertEqual(self.quiet_main(cv, ["--root", str(ROOT)]), 0)

    def test_every_vendored_file_is_tracked(self):
        # 上流の .crate は自分の .gitignore（Cargo.lock 等）を持つので、git に入れ損ねると CI の取り出しで欠ける
        cv = load("check_vendored")
        for c in cv.crates(ROOT):
            out = subprocess.run(["git", "ls-files", "-z", "--", c["path"]], cwd=ROOT, capture_output=True, check=True).stdout
            tracked = {p[len(c["path"]) + 1:] for p in out.decode().split("\0") if p}
            self.assertEqual(tracked, set(cv.upstream_hashes(ROOT, c)), c["name"])

    def copy_root(self, d):
        """置き場と記録、3つの manifest と Cargo.lock を写した repo の形。"""
        shutil.copytree(ROOT / "dev" / "vendor", d / "dev" / "vendor")
        cv = load("check_vendored")
        for m in cv.MANIFESTS:
            for name in (Path(m).name, "Cargo.lock"):
                src = ROOT / Path(m).parent / name
                (d / Path(m).parent).mkdir(parents=True, exist_ok=True)
                shutil.copy(src, d / Path(m).parent / name)
        return cv

    def test_changes_are_caught(self):
        with tempfile.TemporaryDirectory() as t:
            d = Path(t)
            cv = self.copy_root(d)
            c = cv.crates(d)[0]
            self.assertEqual(cv.check_tree(d, c) + cv.check_patch_and_lock(d, c), [])
            base = d / c["path"]
            # 直したと記録していないファイルを変える・上流に無いファイルを足す
            (base / "README.md").write_bytes((base / "README.md").read_bytes() + b"\n")
            (base / "extra.rs").write_text("// x\n")
            errs = "\n".join(cv.check_tree(d, c))
            self.assertIn("README.md が上流と違う", errs)
            self.assertIn("extra.rs は上流の .crate に無い", errs)
            # 記録の版が Cargo.lock と合わない、差し替えが1つの manifest に無い
            errs = "\n".join(cv.check_patch_and_lock(d, {**c, "version": "0.13.1"}))
            self.assertIn("Cargo.lock", errs)
            m = d / cv.MANIFESTS[1]
            m.write_text(m.read_text(encoding="utf-8").replace("[patch.crates-io]", "[patch.unused]"), encoding="utf-8")
            self.assertIn("[patch.crates-io] に", "\n".join(cv.check_patch_and_lock(d, c)))

    def test_fetch_compares_the_crate(self):
        import io
        import tarfile

        cv = load("check_vendored")

        def crate(files):
            buf = io.BytesIO()
            with tarfile.open(fileobj=buf, mode="w:gz") as tf:
                for name, data in files.items():
                    info = tarfile.TarInfo(f"x-1.0/{name}")
                    info.size = len(data)
                    tf.addfile(info, io.BytesIO(data))
            return buf.getvalue()

        with tempfile.TemporaryDirectory() as t:
            d = Path(t)
            files = {"Cargo.toml": b"[package]\n", "src/lib.rs": b"// lib\n"}
            (d / "v").mkdir()
            (d / "v" / "x-1.0.sha256").write_text("".join(f"{cv.sha256(b)}  {n}\n" for n, b in files.items()))
            data = crate(files)
            c = {"name": "x", "version": "1.0", "path": "v/x-1.0", "crate_sha256": cv.sha256(data)}
            self.assertEqual(cv.check_fetch(d, c, fetch=lambda url: data), [])
            self.assertIn("SHA-256", "\n".join(cv.check_fetch(d, {**c, "crate_sha256": "0" * 64}, fetch=lambda url: data)))
            other = crate({**files, "src/lib.rs": b"// changed\n"})
            errs = cv.check_fetch(d, {**c, "crate_sha256": cv.sha256(other)}, fetch=lambda url: other)
            self.assertIn("src/lib.rs", "\n".join(errs))

    def test_advisories_must_be_reviewed(self):
        import urllib.error

        cv = load("check_vendored")
        listing = json.dumps([{"name": "RUSTSEC-2027-0001.md"}, {"name": "README.txt"}]).encode()
        c = {"name": "x", "reviewed_advisories": []}
        self.assertIn("RUSTSEC-2027-0001", "\n".join(cv.check_advisories(c, fetch=lambda url, h: listing)))
        self.assertEqual(cv.check_advisories({**c, "reviewed_advisories": ["RUSTSEC-2027-0001"]}, fetch=lambda url, h: listing), [])

        def gone(url, h):
            raise urllib.error.HTTPError(url, 404, "Not Found", None, None)

        self.assertEqual(cv.check_advisories(c, fetch=gone), [])

    def test_fetch_retries_transient_failures_but_not_404(self):
        # CI の網の一時の落ちで deps を赤にしない（3度まで。404 は答えなので試し直さない）
        import urllib.error

        cv = load("check_vendored")
        calls = []

        class Resp:
            def __enter__(self):
                return self

            def __exit__(self, *a):
                return False

            def read(self):
                return b"ok"

        def flaky(req, timeout):
            calls.append(req.full_url)
            if len(calls) < 3:
                raise urllib.error.URLError("temporary")
            return Resp()

        with mock.patch("urllib.request.urlopen", flaky), mock.patch("time.sleep", lambda s: None):
            self.assertEqual(cv.fetch_bytes("https://example.invalid/x"), b"ok")
        self.assertEqual(len(calls), 3)

        def not_found(req, timeout):
            calls.append(req.full_url)
            raise urllib.error.HTTPError(req.full_url, 404, "Not Found", None, None)

        calls.clear()
        with mock.patch("urllib.request.urlopen", not_found), mock.patch("time.sleep", lambda s: None):
            with self.assertRaises(urllib.error.HTTPError):
                cv.fetch_bytes("https://example.invalid/y")
        self.assertEqual(len(calls), 1)

    def test_main_reports_an_unreadable_fetch_instead_of_a_traceback(self):
        # P-10 の段1設計 決め115 (d)：試した後も網から読めない時は、crate の名と訳を誤りの行（CI では注記）にして1を返す
        import contextlib
        import io
        import urllib.error

        def down(req, timeout):
            raise urllib.error.HTTPError(req.full_url, 503, "Service Unavailable", None, None)

        with tempfile.TemporaryDirectory() as t:
            d = Path(t)
            cv = self.copy_root(d)
            name = cv.crates(d)[0]["name"]
            out = io.StringIO()
            with (
                mock.patch("urllib.request.urlopen", down),
                mock.patch("time.sleep", lambda s: None),
                mock.patch.dict(os.environ, {"GITHUB_ACTIONS": "true"}),
                contextlib.redirect_stdout(out),
            ):
                code = cv.main(["--root", str(d), "--fetch"])
        text = out.getvalue()
        self.assertEqual(code, 1)
        self.assertIn(f"::error title=check-vendored::{name}: .crate を網から読めない", text)
        self.assertIn("HTTP 503", text)


class BuildEnv(unittest.TestCase):
    def test_records_commit_flags_tools_and_os(self):
        # 第9章 3.2「ビルドの環境を記録」（tools/build_env.sh。P-9 の段1設計 決め43）
        env = {**os.environ, "SOURCE_DATE_EPOCH": "1765900000", "RUSTFLAGS": "--remap-path-prefix=/w=/src", "GITHUB_SHA": "abc123"}
        r = subprocess.run(["bash", str(TOOLS / "build_env.sh")], capture_output=True, text=True, env=env, cwd="/")
        self.assertEqual(r.returncode, 0, r.stderr)
        out = r.stdout
        for want in ("commit: abc123", "SOURCE_DATE_EPOCH: 1765900000", "RUSTFLAGS: --remap-path-prefix=/w=/src", "## tools", "## os"):
            self.assertIn(want, out)
        if shutil.which("dpkg-query"):
            self.assertIn("## dpkg (installed packages)", out)
            self.assertIn("libc6", out)


class SbomLocal(unittest.TestCase):
    """部品表の path の部品から組む機械の道を除き、直した写しに出どころを書く（tools/sbom_local.py。P-10 の段1設計 決め98）。"""

    def bom(self, root_url):
        """cargo-cyclonedx 0.5.10 の形（頭の部品の下に実行物の部品、path の部品、registry の部品、依りの節）。"""
        mw = f"path+file://{root_url}/dev/vendor/minidump-writer-0.13.0#minidump-writer@0.13.0"
        cc = f"path+file://{root_url}/dev/src/core-common#0.1.0"
        top = f"path+file://{root_url}/dev/src/app-tauri#0.1.0"
        reg = "registry+https://github.com/rust-lang/crates.io-index#minidumper@0.11.0"
        return {
            "bomFormat": "CycloneDX", "specVersion": "1.3",
            "metadata": {"component": {
                "type": "application", "name": "app-tauri", "version": "0.1.0", "bom-ref": top,
                "purl": "pkg:cargo/app-tauri@0.1.0?download_url=file://.",
                "components": [{"type": "application", "name": "c2pa4cosplayer", "version": "0.1.0",
                                "bom-ref": top + " bin-target-0",
                                "purl": "pkg:cargo/app-tauri@0.1.0?download_url=file://.#src/main.rs"}]}},
            "components": [
                {"type": "library", "name": "minidump-writer", "version": "0.13.0", "bom-ref": mw,
                 "purl": f"pkg:cargo/minidump-writer@0.13.0?download_url=file://{root_url}/dev/vendor/minidump-writer-0.13.0"},
                {"type": "library", "name": "core-common", "version": "0.1.0", "bom-ref": cc,
                 "purl": f"pkg:cargo/core-common@0.1.0?download_url=file://{root_url}/dev/src/core-common"},
                {"type": "library", "name": "minidumper", "version": "0.11.0", "bom-ref": reg,
                 "purl": "pkg:cargo/minidumper@0.11.0"},
            ],
            "dependencies": [{"ref": top, "dependsOn": [cc]}, {"ref": cc, "dependsOn": [mw, reg]},
                             {"ref": mw, "dependsOn": []}, {"ref": reg, "dependsOn": []}],
        }

    def check(self, root, root_url):
        sl = load("sbom_local")
        b = self.bom(root_url)
        base = "https://github.com/o/r/tree/abc"
        self.assertEqual(sl.process(b, root, "https://github.com/o/r", "abc", "dev/src/app-tauri"), [])
        text = json.dumps(b)
        self.assertNotIn("file://", text)
        top = b["metadata"]["component"]
        self.assertEqual(top["purl"], f"pkg:cargo/app-tauri@0.1.0?download_url={base}/dev/src/app-tauri")
        self.assertEqual(top["components"][0]["purl"], f"pkg:cargo/app-tauri@0.1.0?download_url={base}/dev/src/app-tauri#src/main.rs")
        mw, cc, reg = b["components"]
        self.assertEqual(mw["purl"], f"pkg:cargo/minidump-writer@0.13.0?download_url={base}/dev/vendor/minidump-writer-0.13.0")
        self.assertEqual(cc["bom-ref"], f"path+{base}/dev/src/core-common#0.1.0")
        self.assertEqual(reg["purl"], "pkg:cargo/minidumper@0.11.0")
        # 直した写しだけに出どころ（crates.io の purl と .crate の SHA-256）
        anc = mw["pedigree"]["ancestors"][0]
        self.assertEqual((anc["type"], anc["name"], anc["version"], anc["purl"]), ("library", "minidump-writer", "0.13.0", "pkg:cargo/minidump-writer@0.13.0"))
        self.assertEqual(anc["hashes"], [{"alg": "SHA-256", "content": "f742d7445a9d4c63826d302dadbbcb607745560108e88b21c4014a9724d09dbe"}])
        self.assertIn("src/process_reader.rs", mw["pedigree"]["notes"])
        self.assertNotIn("pedigree", cc)
        # 依りの節の引きは全部、部品の bom-ref に在る
        refs = {c["bom-ref"] for c in sl.components(b)}
        for d in b["dependencies"]:
            for r in [d["ref"], *d["dependsOn"]]:
                self.assertIn(r, refs)

    def test_linux_and_macos_paths(self):
        self.check(Path("/home/runner/work/r/r"), "/home/runner/work/r/r")

    def test_windows_paths(self):
        # Url::from_file_path は file:///D:/a/…、runner の GITHUB_WORKSPACE は D:\a\…
        self.check(Path("D:\\a\\r\\r"), "/D:/a/r/r")

    def test_percent_encoded_paths(self):
        # 手元の道は日本語を % で逃がした形で入る（cargo-cyclonedx の手元の出力で見た）
        self.check(Path("/home/u/デスクトップ/r"), "/home/u/%E3%83%87%E3%82%B9%E3%82%AF%E3%83%88%E3%83%83%E3%83%97/r")

    def test_paths_outside_the_repository_fail(self):
        sl = load("sbom_local")
        b = self.bom("/elsewhere")
        errs = sl.process(b, Path("/home/runner/work/r/r"), "https://github.com/o/r", "abc", "dev/src/app-tauri")
        self.assertTrue(any("repo の外" in e for e in errs), errs)
        self.assertTrue(any("file://" in e for e in errs), errs)


class CheckWindows(unittest.TestCase):
    def test_urls_and_report_with_fake_prober(self):
        cw = load("check_windows")
        rows = cw.load_rows(ROOT / "reference/src/platforms.yaml")
        entries = cw.urls_of(rows)
        self.assertGreaterEqual(len(entries), 20)
        self.assertTrue(all(u.startswith("http") for _, _, u in entries))
        self.assertFalse(any(u.startswith("mailto:") for _, _, u in entries))
        kinds = {k for _, k, _ in entries}
        self.assertEqual(kinds, {"copyright", "copyright_jp", "portrait", "source"})

        def fake(url):
            if "x.com" in url:
                return (403, url, 0.1)
            if "meta.com" in url:
                return (200, url + "?r=1", 0.2)
            return (200, url, 0.1)

        text, bad = cw.report(entries, fake)
        self.assertIn("| x | ", text)
        self.assertTrue(all(status == 403 for _, _, _, status in bad))
        self.assertIn("届かない・要確認", text)


class ShellTools(unittest.TestCase):
    def test_mirror_sync_dry_run_copies_and_verifies(self):
        with tempfile.TemporaryDirectory() as d:
            src = Path(d) / "dist" / "2026.11.1"
            (src / "sub").mkdir(parents=True)
            (src / "a.exe").write_bytes(b"A" * 1000)
            (src / "sub" / "b.sig").write_text("sig", encoding="utf-8")
            bucket = Path(d) / "bucket"
            env = dict(os.environ, MIRROR_DRY_RUN=str(bucket))
            r = subprocess.run(["bash", str(TOOLS / "mirror_sync.sh"), "release", str(src)], env=env, capture_output=True, text=True)
            self.assertEqual(r.returncode, 0, r.stderr)
            self.assertIn("mirror ok: release/2026.11.1 (2 files)", r.stdout)
            self.assertEqual((bucket / "release/2026.11.1/sub/b.sig").read_text(encoding="utf-8"), "sig")
            r = subprocess.run(["bash", str(TOOLS / "mirror_sync.sh"), "nope", str(src)], env=env, capture_output=True, text=True)
            self.assertEqual(r.returncode, 2)

    def test_github_settings_dry_run_lists_the_calls(self):
        r = subprocess.run(["bash", str(TOOLS / "github_settings.sh"), "--dry-run", "o/r"], capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stderr)
        for want in ["gh api -X PATCH /repos/o/r ", "/repos/o/r/immutable-releases", "/repos/o/r/private-vulnerability-reporting", "/repos/o/r/rulesets"]:
            self.assertIn(want, r.stdout)
        self.assertIn('"has_issues": false', r.stdout)
        self.assertIn('"refs/tags/v*"', r.stdout)
        self.assertEqual(r.stdout.count("/repos/o/r/rulesets"), 2)
        # scorecard.yml の publish の job が GITHUB_TOKEN で PR を作る（P-12 の段1設計 決め12）
        self.assertIn("gh api -X PUT /repos/o/r/actions/permissions/workflow --input -", r.stdout)
        self.assertIn('"can_approve_pull_request_reviews": true', r.stdout)

    def test_appimage_smoke_waits_for_the_page_loaded_line(self):
        # P-10 の段1設計 決め88：T-L5-03 の 24.04。偽の AppImage が画面の読み終わりの記録を書けば0、書かずに居続ければ待ちの
        # 後に1で本体の出力の末尾を注記に。成果物は実行の許しを保たないので、台本が付ける
        def run(body, wait=3, default_runner=False):
            d = Path(tempfile.mkdtemp())
            app = d / "x.AppImage"
            # 本体は自分の番号を書き残す（台本が終わった後に、起こした物が残っていない事を見る。決め94）
            app.write_text('#!/bin/bash\necho $$ > "$APP_PID"\n' + body)
            app.chmod(0o644)
            env = {**os.environ, "APPIMAGE_SMOKE_RUNNER": "", "APPIMAGE_SMOKE_TIMEOUT": str(wait), "APP_PID": str(d / "app.pid")}
            if default_runner:
                # 既定の起こし方（dbus-run-session と xvfb-run）の引数の渡りを、偽の2つで見る。偽の xvfb-run は本物と同じく -a と
                # -s <server の引数> を読んで残りを起こし、server の引数を書き残す（決め94）
                bindir = d / "bin"
                bindir.mkdir()
                (bindir / "dbus-run-session").write_text('#!/bin/bash\n[ "$1" = -- ] && shift\nexec "$@"\n')
                (bindir / "xvfb-run").write_text(
                    '#!/bin/bash\nwhile [ $# -gt 0 ]; do case "$1" in -a) shift;; -s) printf "%s" "$2" > "$SERVER_ARGS"; shift 2;; *) break;; esac; done\n'
                    'exec "$@"\n'
                )
                for f in ("dbus-run-session", "xvfb-run"):
                    (bindir / f).chmod(0o755)
                del env["APPIMAGE_SMOKE_RUNNER"]
                env["PATH"] = f"{bindir}{os.pathsep}{env['PATH']}"
                env["SERVER_ARGS"] = str(d / "server-args.txt")
            r = subprocess.run(["bash", str(TOOLS / "appimage_smoke.sh"), str(app)], capture_output=True, text=True, env=env, timeout=60)
            r.server_args = (d / "server-args.txt").read_text() if (d / "server-args.txt").exists() else None
            r.left = False
            if (d / "app.pid").exists():
                pid = int((d / "app.pid").read_text())
                try:
                    os.kill(pid, 0)
                    r.left = True
                    os.kill(pid, 9)
                except ProcessLookupError:
                    pass
            shutil.rmtree(d)
            return r

        logs = '"$XDG_DATA_HOME/jp.nrsd.c2pa4cosplayer/logs"'
        line = '{"fields":{"message":"main page loaded","elapsed_ms":1234}}'
        ok = run(f"mkdir -p {logs}\necho '{line}' >> {logs}/app.log\nexec sleep 30\n")
        self.assertEqual(ok.returncode, 0, ok.stdout + ok.stderr)
        self.assertIn("appimage smoke ok", ok.stdout)
        # 決め93：起こしてからの秒と、殻の setup からの elapsed_ms を緑の時も注記に（第1章 14.1 の起動の目安の記録）
        self.assertRegex(ok.stdout, r"::notice title=appimage-smoke::.*起こしてから [0-9]+\.[0-9] 秒.*1234 ms")
        self.assertNotIn("::warning", ok.stdout)
        # 10秒を超えれば警告（目安なので落とさない）
        slow = run(f"sleep 11\nmkdir -p {logs}\necho '{line}' >> {logs}/app.log\nexec sleep 30\n", wait=20)
        self.assertEqual(slow.returncode, 0, slow.stdout + slow.stderr)
        self.assertIn("::warning title=appimage-smoke::", slow.stdout)
        # 既定の起こし方：server の引数（"-screen 0 1400x900x24"）が1つの引数のまま xvfb-run に渡り、本体が起きる（f5dba5e5 の
        # 回では既定の値の展開で引用符が外れ、xvfb-run が「0」を起こして落ちた）
        dflt = run(f"mkdir -p {logs}\necho '{line}' >> {logs}/app.log\nexec sleep 30\n", default_runner=True)
        self.assertEqual(dflt.returncode, 0, dflt.stdout + dflt.stderr)
        self.assertEqual(dflt.server_args, "-screen 0 1400x900x24")
        # 起こした物（本体と、xvfb-run・dbus-run-session）は台本が止める。setsid の組の頭が $! でないと残る
        self.assertFalse(ok.left, "直に起こした本体が残った")
        self.assertFalse(dflt.left, "既定の起こし方の本体が残った")
        ng = run('echo "error while loading shared libraries: libfoo.so.1"\nexec sleep 30\n')
        self.assertEqual(ng.returncode, 1, ng.stdout + ng.stderr)
        self.assertIn("::error title=appimage-smoke::", ng.stdout)
        self.assertIn("libfoo.so.1", ng.stdout)

    def test_apt_get_retries_and_notes_the_reason(self):
        # P-10 の段1設計 決め81・82：runner の apt の落ちは出力の末尾を注記に出す（記録は認証が無いと読めない）。update の落ち
        # （使わない置き場の 403）では止めず install に進み、成否は install で決める。install が落ちたら update から3回まで
        def run(fail_updates, fail_installs, args=("libdbus-1-dev", "pkg-config")):
            d = tempfile.mkdtemp()
            bindir, log, state = Path(d) / "bin", Path(d) / "log.txt", Path(d) / "count"
            bindir.mkdir()
            (bindir / "sudo").write_text('#!/bin/bash\nexec "$@"\n')
            (bindir / "apt-get").write_text(
                '#!/bin/bash\necho "ARGS=$* FRONTEND=${DEBIAN_FRONTEND:-}" >> "$LOG"\n'
                'count() { local n; n=$(cat "$STATE.$1" 2>/dev/null || echo 0); echo $((n + 1)) > "$STATE.$1"; echo "$n"; }\n'
                'if [[ " $* " == *" update "* ]] && [ "$(count update)" -lt "$FAIL_UPDATE" ]; then\n'
                '  echo "E: Failed to fetch https://packages.microsoft.com/ubuntu/26.04/prod/dists/resolute/InRelease  403  Forbidden"; exit 100\nfi\n'
                'if [[ " $* " == *" install "* ]] && [ "$(count install)" -lt "$FAIL_INSTALL" ]; then\n'
                '  echo "E: Unable to locate package libdbus-1-dev"; exit 100\nfi\nexit 0\n'
            )
            for f in ("sudo", "apt-get"):
                (bindir / f).chmod(0o755)
            env = {**os.environ, "PATH": f"{bindir}{os.pathsep}{os.environ['PATH']}", "GITHUB_ACTIONS": "true",
                   "APT_GET_WAIT": "0", "LOG": str(log), "STATE": str(state),
                   "FAIL_UPDATE": str(fail_updates), "FAIL_INSTALL": str(fail_installs)}
            r = subprocess.run(["bash", str(TOOLS / "apt_get.sh"), *args], capture_output=True, text=True, env=env)
            calls = log.read_text().splitlines() if log.exists() else []
            shutil.rmtree(d)
            return r, calls

        # 包みの問い（tzdata 等）で止まらないよう、sudo を越えて DEBIAN_FRONTEND を渡す（容器の段も通る。決め90）
        install = "ARGS=-o Acquire::Retries=3 install -y --no-install-recommends libdbus-1-dev pkg-config FRONTEND=noninteractive"
        update = "ARGS=-o Acquire::Retries=3 update FRONTEND=noninteractive"
        # (a) 使わない置き場が毎回 403（5edfcf46 の回の test の job の形）：install に進んで通る。落ちは警告に残る
        r, calls = run(99, 0)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("::warning title=apt-get::apt-get update の 1 回目が落ちた（終了コード 100。入れる段へ進む）", r.stdout)
        self.assertIn("packages.microsoft.com", r.stdout)
        self.assertNotIn("::error", r.stdout)
        self.assertEqual(calls, [update, install])
        # (b) install が毎回落ちる：update からやり直して3回、途中は警告、最後は誤り
        r, calls = run(0, 99)
        self.assertEqual(r.returncode, 1)
        self.assertEqual(r.stdout.count("::warning title=apt-get::apt-get install"), 2)
        self.assertIn("::error title=apt-get::apt-get install の 3 回目が落ちた（終了コード 100）", r.stdout)
        self.assertIn("Unable to locate package", r.stdout)
        self.assertEqual(calls, [update, install] * 3)
        # (c) install が1回落ちて通る
        r, calls = run(0, 1)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertNotIn("::error", r.stdout)
        self.assertEqual(calls, [update, install] * 2)
        # (d) 配る物を組む容器は、入れる前に包みを置き場の最新に上げる（決め91。同梱の部品に最新の修正を入れ、その版の源が置き場にある）
        r, calls = run(0, 0, ("--upgrade", "libdbus-1-dev", "pkg-config"))
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertEqual(calls, [update, "ARGS=-o Acquire::Retries=3 -y dist-upgrade FRONTEND=noninteractive", install])

    def test_lgpl_sources_names_the_built_version(self):
        # P-10 の段1設計 決め91：LGPL の源は組むのに使った版（包みの源の版）を名指しで取る（第9章 6.1 の6）。--check は URI を
        # 引くだけ（CI の dist）。取れなければ止める（違う版の源を黙って置かない）
        def run(args, missing=False, src_lines=True, fail_updates=0):
            d = Path(tempfile.mkdtemp())
            bindir, log, out = d / "bin", d / "log.txt", d / "out"
            bindir.mkdir()
            (d / "sources.list").write_text("deb http://archive.ubuntu.com/ubuntu jammy main\n"
                                            + ("deb-src http://archive.ubuntu.com/ubuntu jammy main\n" if src_lines else ""))
            (d / "libs.txt").write_text("libglib-2.0.so.0\nlibbundled.so.1\n")
            fakes = {
                "dpkg": '#!/bin/bash\n[ "$1" = -S ] || exit 2\n'
                        'case "$2" in libglib-2.0.so.0) echo "libglib2.0-0:amd64: /usr/lib/x86_64-linux-gnu/libglib-2.0.so.0";; *) exit 1;; esac\n',
                # 入れてある包みの源の名と版（置き場の最新 2.72.4-0ubuntu2.9 ではない）
                "dpkg-query": '#!/bin/bash\necho "Q=$*" >> "$LOG"\nprintf "glib2.0 2.72.4-0ubuntu2.6\\n"\n',
                # update は FAIL_UPDATE 回まで落ちる（置き場の同期の途中。2026-12-17 に security.ubuntu.com で実際に出た文）
                "apt-get": '#!/bin/bash\necho "ARGS=$*" >> "$LOG"\n'
                           'if [[ " $* " == *" update "* ]]; then n=$(cat "$LOG.n" 2>/dev/null || echo 0); echo $((n + 1)) > "$LOG.n"\n'
                           '  if [ "$n" -lt "$FAIL_UPDATE" ]; then echo "E: Failed to fetch Sources.gz  File has unexpected size (495441 != 495442). Mirror sync in progress?"; exit 100; fi; exit 0; fi\n'
                           'if [ -n "$MISSING" ]; then echo "E: Can not find version"; exit 100; fi\nexit 0\n',
            }
            for name, body in fakes.items():
                (bindir / name).write_text(body)
                (bindir / name).chmod(0o755)
            env = {**os.environ, "PATH": f"{bindir}{os.pathsep}{os.environ['PATH']}", "LOG": str(log), "GITHUB_ACTIONS": "true",
                   "LGPL_SOURCES_LIST": str(d / "sources.list"), "MISSING": "1" if missing else "",
                   "FAIL_UPDATE": str(fail_updates), "LGPL_WAIT": "0"}
            r = subprocess.run(["bash", str(TOOLS / "lgpl_sources.sh"), *args, str(d / "libs.txt"), str(out)],
                               capture_output=True, text=True, env=env)
            calls = [c for c in log.read_text().splitlines() if c.startswith("ARGS=")] if log.exists() else []
            queried = log.read_text() if log.exists() else ""
            sources = (out / "SOURCES.txt").read_text() if (out / "SOURCES.txt").exists() else ""
            shutil.rmtree(d)
            return r, calls, queried, sources

        get = "ARGS=-o Acquire::Retries=3 source --download-only -qq glib2.0=2.72.4-0ubuntu2.6"
        update = "ARGS=-o Acquire::Retries=3 update -qq"
        r, calls, queried, sources = run([])
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertEqual(calls, [get])
        self.assertIn("${source:Package} ${source:Version}", queried)
        self.assertIn("libglib-2.0.so.0 -> libglib2.0-0 -> source glib2.0 2.72.4-0ubuntu2.6", sources)
        self.assertIn("libbundled.so.1: not from a package", sources)
        r, calls, _, sources = run(["--check"])
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertEqual(calls, ["ARGS=-o Acquire::Retries=3 source --print-uris -qq glib2.0=2.72.4-0ubuntu2.6"])
        self.assertIn("source glib2.0 2.72.4-0ubuntu2.6", sources)
        r, _, _, _ = run([], missing=True)
        self.assertNotEqual(r.returncode, 0, r.stdout + r.stderr)
        # 記録は認証が無いと読めないので、止めた訳を注記に
        self.assertIn("::error title=lgpl-sources::libglib-2.0.so.0 -> libglib2.0-0 -> source glib2.0 2.72.4-0ubuntu2.6", r.stdout)
        # deb-src を足した時の目録の取得：同期の途中の落ちは間を置いて取り直し、3回とも落ちれば apt の文を注記に出して止める
        # （目録が無いまま「置き場に無い」と言わない）
        r, calls, _, _ = run([], src_lines=False, fail_updates=1)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertEqual(calls, [update, update, get])
        r, calls, _, _ = run([], src_lines=False, fail_updates=9)
        self.assertNotEqual(r.returncode, 0)
        self.assertEqual(calls, [update] * 3)
        self.assertIn("::error title=lgpl-sources::apt-get update (deb-src) failed 3 times", r.stdout)
        self.assertIn("Mirror sync in progress?", r.stdout)

    def test_fetch_ossutil_refuses_a_wrong_download(self):
        # P-10 の段1設計 決め65：版と SHA-256 を固定して取る。中身が違えば止め、CI では注記を出す（網には出ない）
        with tempfile.TemporaryDirectory() as d:
            bindir = Path(d) / "bin"
            bindir.mkdir()
            fake = bindir / "curl"
            fake.write_text('#!/bin/bash\nwhile [ $# -gt 0 ]; do [ "$1" = -o ] && { echo not-the-zip > "$2"; exit 0; }; shift; done\nexit 1\n')
            fake.chmod(0o755)
            env = {**os.environ, "PATH": f"{bindir}{os.pathsep}{os.environ['PATH']}", "GITHUB_ACTIONS": "true"}
            r = subprocess.run(["bash", str(TOOLS / "fetch_ossutil.sh"), str(Path(d) / "out")], capture_output=True, text=True, env=env)
            self.assertNotEqual(r.returncode, 0)
            self.assertIn("::error file=tools/fetch_ossutil.sh", r.stdout)
            self.assertFalse((Path(d) / "out" / "ossutil").exists())

    def test_tuf_online_hands_the_online_key_from_the_secret(self):
        # P-12 の段1設計 決め13：CI の機械には online の鍵のファイルが無いので、環境の秘密（base64）から戻して渡す
        with tempfile.TemporaryDirectory() as d:
            tools, bindir, log = Path(d) / "tools", Path(d) / "bin", Path(d) / "log.txt"
            tools.mkdir()
            bindir.mkdir()
            shutil.copy(TOOLS / "tuf_online.sh", tools / "tuf_online.sh")
            (tools / "mirror_sync.sh").write_text("#!/bin/bash\nexit 0\n")
            (tools / "mirror_sync.sh").chmod(0o755)
            fake = bindir / "nrsd-operator"
            fake.write_text('#!/bin/bash\n{ echo "HOME=${NRSD_OPERATOR_HOME:-} ARGS=$*"; for a in "$@"; do [ -f "$a" ] && echo "FILE=$(cat "$a")"; done; } >> "$LOG"\nexit 0\n')
            fake.chmod(0o755)
            base = {**os.environ, "PATH": f"{bindir}{os.pathsep}{os.environ['PATH']}", "LOG": str(log), "NRSD_ONLINE_KEY_PASSWORD": "pw"}
            base.pop("NRSD_OPERATOR_HOME", None)
            env = {**base, "NRSD_ONLINE_KEY_B64": base64.b64encode(b"SECRET-KEY").decode()}
            r = subprocess.run(["bash", str(tools / "tuf_online.sh"), d], capture_output=True, text=True, env=env)
            self.assertEqual(r.returncode, 0, r.stderr)
            lines = log.read_text().splitlines()
            config = next(l for l in lines if " config " in l)
            self.assertIn("--online-key", config)
            self.assertIn("FILE=SECRET-KEY", lines)
            home = config.split(" ", 1)[0].removeprefix("HOME=")
            self.assertTrue(home, "設定の置き場は一時のフォルダー")
            self.assertFalse(Path(home).exists(), "終わりに消す")
            # 秘密が無ければ今の設定の鍵を使う（運営者の PC で手で回す道）
            log.unlink()
            r = subprocess.run(["bash", str(tools / "tuf_online.sh"), d], capture_output=True, text=True, env=base)
            self.assertEqual(r.returncode, 0, r.stderr)
            self.assertNotIn("--online-key", log.read_text())

    def test_shell_syntax(self):
        for s in ["github_settings.sh", "mirror_sync.sh", "tuf_online.sh", "quarterly.sh", "fetch_onnxruntime.sh", "fetch_ossutil.sh"]:
            r = subprocess.run(["bash", "-n", str(TOOLS / s)], capture_output=True, text=True)
            self.assertEqual(r.returncode, 0, s + ": " + r.stderr)

    def test_quarterly_stops_when_the_copy_is_missing(self):
        # 写しの場所に入れなければ止まる（今いる場所で四半期の確かめを流さない。P-12 の段1設計 決め42）。網に出る
        # nrsd-operator は何もしない写しで塞ぎ、空の一時の場所で流す（直す前の形は段を続けるため）
        with tempfile.TemporaryDirectory() as d:
            stub = Path(d) / "bin"
            stub.mkdir()
            (stub / "nrsd-operator").write_text("#!/bin/sh\nexit 1\n", encoding="utf-8")
            (stub / "nrsd-operator").chmod(0o755)
            env = {**os.environ, "PATH": f"{stub}:{os.environ.get('PATH', '')}"}
            r = subprocess.run(["bash", str(TOOLS / "quarterly.sh"), str(Path(d) / "no-such-copy")], cwd=d, capture_output=True, text=True, env=env)
        self.assertNotEqual(r.returncode, 0)
        self.assertNotIn("== 1.", r.stdout)
        self.assertIn("no-such-copy", r.stderr)


class Runbooks(unittest.TestCase):
    def test_sequence_steps_are_in_the_runbooks(self):
        # S-13〜S-15（dev/docs/jp/シーケンス/13_運営.md）に出る副命令と tools/ の道具の名前が、手順書 02〜06 のどれかに出る（P-12 段1設計 8）
        seq = (ROOT / "dev/docs/jp/シーケンス/13_運営.md").read_text(encoding="utf-8")
        main_rs = (ROOT / "dev/src/app-operator/src/main.rs").read_text(encoding="utf-8")
        enum = main_rs[main_rs.find("enum Cmd {"):main_rs.find("fn main()")]
        camel = re.findall(r"^    ([A-Z][A-Za-z]+)(?: \{|,)", enum, flags=re.M)
        subs = {re.sub(r"(?<!^)(?=[A-Z])", "-", c).lower() for c in camel}
        tools = {p.name for p in TOOLS.glob("*.sh")} | {p.name for p in TOOLS.glob("*.py")}
        used = {w for w in re.findall(r"[a-z][a-z0-9_.-]+", seq) if w in subs or w in tools}
        used -= {"dev-bundle"}  # 開発・試験の道具（運営の流れではない）
        self.assertTrue(used, "シーケンスから副命令が読めない")
        # S-13 の原稿の段は 07（四半期）・08（規約）にあるので手順書は全部を見る
        runbooks = "\n".join(p.read_text(encoding="utf-8") for p in (TOOLS / "runbooks").glob("0[2-9]_*.md"))
        missing = sorted(w for w in used if w not in runbooks)
        self.assertEqual(missing, [], "S-13〜S-15 の段の名前が手順書 02〜09 に無い")

    def test_runbooks_use_existing_operator_subcommands(self):
        import re

        main_rs = (ROOT / "dev/src/app-operator/src/main.rs").read_text(encoding="utf-8")
        enum = main_rs[main_rs.find("enum Cmd {"):main_rs.find("fn main()")]
        variants = re.findall(r"^    ([A-Z][A-Za-z]*)\b", enum, re.M)
        subs = {re.sub(r"(?<!^)(?=[A-Z])", "-", v).lower() for v in variants}
        self.assertIn("tuf-release", subs)
        used = set()
        for md in (TOOLS / "runbooks").glob("*.md"):
            used |= set(re.findall(r"nrsd-operator(?: --password-env \S+)? ([a-z][a-z-]*)", md.read_text(encoding="utf-8")))
        for sh in TOOLS.glob("*.sh"):
            used |= set(re.findall(r"nrsd-operator(?: --password-env \S+)? ([a-z][a-z-]*)", sh.read_text(encoding="utf-8")))
        self.assertTrue(used)
        self.assertEqual(used - subs, set(), "手順書にある副命令が CLI に無い")

    def test_readme_index_lists_every_runbook(self):
        index = (TOOLS / "README.md").read_text(encoding="utf-8")
        for md in sorted((TOOLS / "runbooks").glob("*.md")):
            self.assertIn(md.name, index)

    def test_release_runbook_verifies_the_attestation(self):
        # 公開の後にリリースの証明を README と同じ命令で確かめる（第8章 3.5。P-12 の段1設計 決め9）
        text = (TOOLS / "runbooks" / "02_リリース.md").read_text(encoding="utf-8")
        self.assertIn("gh release verify v", text)
        self.assertIn("gh release verify-asset v", text)

    def test_release_runbook_tags_a_commit_whose_ci_check_is_green(self):
        # release の version の job はタグの commit の CI の検査 check が緑の時だけ進む（P-10 の決め70、P-12 の段1設計 決め16）
        text = (TOOLS / "runbooks" / "02_リリース.md").read_text(encoding="utf-8")
        self.assertIn("タグを付ける commit の CI の検査 `check` が緑", text)

    def test_release_runbook_signs_the_tarball_ci_packed(self):
        # macOS の .app.tar.gz は CI が組んだ .app（資格がある時は公証済み）から固める。CI の包みの .app は許しが落ちている
        # （P-12 の段1設計 決め15・決め38）
        text = (TOOLS / "runbooks" / "02_リリース.md").read_text(encoding="utf-8")
        self.assertNotIn("macOS は `nrsd-operator app-tar --app <.app> --out dist/<版>/<名前>.app.tar.gz`", text)
        self.assertIn("CI が組んだ `.app`（資格がある時は公証つき）から固めた `.app.tar.gz`", text)
        # コード署名と公証は資格がある時だけ。初めて署名する前に README の名を替える（T-L5-05 が照らす）
        self.assertIn("資格がある時は Windows・macOS のコード署名と公証を行い", text)
        self.assertIn("README の「4. 公式版の見分け方」の表の2つの行", text)

    def test_mirror_runbook_fetches_the_pinned_ossutil(self):
        # ossutil は CI と同じ版を、版と SHA-256 を固定して取る（P-12 の段1設計 決め14）
        text = (TOOLS / "runbooks" / "03_ミラー.md").read_text(encoding="utf-8")
        self.assertIn("tools/fetch_ossutil.sh", text)

    def test_tuf_online_runbook_places_the_key_file_secret(self):
        # 仕様 DD-11-13：snapshot・timestamp の鍵は CI の環境 tuf-online に置く（P-12 の段1設計 決め13）
        text = (TOOLS / "runbooks" / "04_tuf-online.md").read_text(encoding="utf-8")
        self.assertIn("NRSD_ONLINE_KEY_B64", text)

    def test_runbook_10_lists_every_real_device_check(self):
        # 仕様 第13章 5.1 の「実機で確かめる」の並び（T-L6-08）の1項目に、手順書 10 の表の1行（P-12 の段1設計 決め26）
        spec = next((ROOT / "docs" / "jp" / "design").glob("13_*.md")).read_text(encoding="utf-8")
        line = next(l for l in spec.splitlines() if "実機で確かめる（試験設計書 03 の T-L6-08" in l)
        body = line.split("）：", 1)[1].rstrip("。")
        items, depth, cur = [], 0, ""
        for ch in body:
            if ch in "（(":
                depth += 1
            elif ch in "）)":
                depth -= 1
            if ch == "、" and depth == 0:
                items.append(cur)
                cur = ""
            else:
                cur += ch
        items.append(cur)
        ten = (TOOLS / "runbooks" / "10_試行と受け入れの記録.md").read_text(encoding="utf-8")
        section = ten.split("## 実機だけの確かめ", 1)[1].split("\n## ", 1)[0]
        rows = [l for l in section.splitlines() if l.startswith("|") and not l.startswith("|---") and not l.startswith("|事項|")]
        self.assertEqual(len(rows), len(items), items)

    def test_tools_readme_lists_every_tool(self):
        # 道具を足したら一覧（tools/README.md）にも出す（P-12 の段1設計 決め24）
        readme = (TOOLS / "README.md").read_text(encoding="utf-8")
        tools = sorted(p.name for p in TOOLS.iterdir() if p.is_file() and p.suffix in (".py", ".sh", ".bat", ".ps1"))
        self.assertTrue(tools)
        self.assertEqual([t for t in tools if f"`{t}`" not in readme], [], "tools/README.md に無い道具")

    def test_tools_readme_names_the_calling_workflows(self):
        # CI が呼ぶ道具の表の「呼ぶ workflow」の欄に、その道具を引く workflow が全部出る（P-12 の段1設計 決め24）
        readme = (TOOLS / "README.md").read_text(encoding="utf-8")
        use = {}
        for p in sorted((ROOT / ".github" / "workflows").glob("*.yml")):
            text = p.read_text(encoding="utf-8")
            for name in set(re.findall(r"tools/([a-z0-9_]+\.(?:py|sh|bat|ps1))", text)):
                use.setdefault(name, set()).add(p.stem)
        self.assertTrue(use)
        bad = []
        for line in readme.splitlines():
            if not line.startswith("| `"):
                continue
            cells = [c.strip() for c in line.strip("|").split("|")]
            for name in re.findall(r"`([a-z0-9_]+\.(?:py|sh|bat|ps1))`", cells[0]):
                bad += [f"{name}: {w}" for w in sorted(use.get(name, set())) if w not in cells[-1]]
        self.assertEqual(bad, [], "呼ぶ workflow の欄に無い workflow")

    def test_runbook_10_names_the_places_the_tools_read(self):
        # 指摘の電子メールアドレスは refbuild が security.txt を作る元、OpenPGP の鍵は security.txt の Encryption の道
        # （refbuild の sources.rs の SecurityCfg、赤の試験の道。P-12 の段1設計 決め23）
        ten = (TOOLS / "runbooks" / "10_試行と受け入れの記録.md").read_text(encoding="utf-8")
        self.assertIn("`site/src/security.yaml` の `contact_email`", ten)
        self.assertIn("`site/.well-known/openpgp-key.txt`", ten)
        self.assertNotIn("site/src/.well-known/", ten)
        # macOS の署名の身元は設定でなく release の秘密（P-9 の段1設計 1。P-12 の決め25）
        self.assertIn("`APPLE_SIGNING_IDENTITY`", ten)
        self.assertNotIn("`signingIdentity`・`providerShortName`、", ten)

    def test_runbooks_cover_the_openpgp_key(self):
        # 指摘の暗号化の OpenPGP の鍵：置かれた時の確かめ、四半期の期限、事故の分岐（P-12 の段1設計 決め35）。
        # security.txt は鍵の URL だけで指紋の行が無い（refbuild の pages.rs）ので、指紋で比べる確かめは行えない
        ten = (TOOLS / "runbooks" / "10_試行と受け入れの記録.md").read_text(encoding="utf-8")
        row = next(l for l in ten.splitlines() if l.startswith("|OpenPGP の鍵|"))
        self.assertIn("`python3 tools/openpgp_key_check.py`", row)
        self.assertNotIn("指紋が security.txt と一致", row)
        # security.txt の電子署名（第8章 3.3 の表、RFC 9116 の 2.3。P-12 の段1設計 決め36）
        self.assertIn("07 の署名の並び", row)
        self.assertIn("`refbuild::tests::security_txt_is_signed`", row)
        seven = (TOOLS / "runbooks" / "07_四半期の追従.md").read_text(encoding="utf-8")
        self.assertIn("`python3 tools/openpgp_key_check.py`", seven)
        self.assertIn("--quick-set-expire", seven)
        self.assertIn(
            "`gpg --clearsign --local-user <指紋> --output site/src/security.txt.asc site/.well-known/security.txt`", seven
        )
        five = (TOOLS / "runbooks" / "05_鍵の事故.md").read_text(encoding="utf-8")
        self.assertIn("`python3 tools/openpgp_key_check.py`", five)
        self.assertIn("openpgp-revocs.d", five)
        self.assertIn("07 の署名の並び", five)
        # macOS の自己署名の証明書の事故（第11章 8.3、第13章 H-57。P-12 の段1設計 決め40）
        self.assertIn("macOS の自己署名の証明書", five)
        self.assertIn("`tools/macos_self_signed_cert.sh`", five)
        self.assertIn("H-57", five)

    def test_runbook_10_signer_rows_check_the_names(self):
        # 署名の名を README の値と照らす（T-L5-05。P-9 の段1設計 決め48、P-12 の段1設計 決め37）。署名の資格は任意で、README の
        # 【未記入】は「—」に替えたので消える赤は無い（第9章 DD-9-1。P-12 の段1設計 決め38）
        ten = (TOOLS / "runbooks" / "10_試行と受け入れの記録.md").read_text(encoding="utf-8")
        rows = {l.split("|")[1]: l for l in ten.splitlines() if l.startswith("|")}
        mac = rows["Developer ID のチーム名（macOS）"]
        win = rows["Artifact Signing の資格（Windows）"]
        for row in (mac, win):
            self.assertIn("T-L5-05", row)
            self.assertIn("README の値", row)
            self.assertIn("任意", row)
        self.assertNotIn("no_unfilled_markers_in_readme_and_security", mac)
        selfsigned = rows["macOS の自己署名の証明書（任意・無料）"]
        self.assertIn("`tools/macos_self_signed_cert.sh`", selfsigned)
        self.assertIn("self-signed", selfsigned)

    def test_runbook_01_tells_how_to_make_the_self_signed_certificate(self):
        # macOS の自己署名の証明書（任意・無料。第9章 3.1）の作り方と置く秘密（P-12 の段2設計 (410) の項2）
        one = (TOOLS / "runbooks" / "01_GitHub_の設定.md").read_text(encoding="utf-8")
        self.assertIn("`tools/macos_self_signed_cert.sh <置き場> \"NRSD c2pa4cosplayer self-signed\"`", one)
        for n in ("NRSD_MACOS_SELF_SIGNED_P12", "NRSD_MACOS_SELF_SIGNED_PASSWORD", "NRSD_MACOS_SELF_SIGNED_IDENTITY"):
            self.assertIn(f"`{n}`", one)
        # 資格は使うと決めた時だけ置き、組の一部だけだと release が止まる
        self.assertIn("使うと決めた時だけ", one)
        self.assertIn("組の一部だけ", one)
        # 環境 release の配備の許しはタグ v* と主の枝（プレビュー版を手で起こす。第11章 8.3。P-12 の段1設計 決め39）
        self.assertIn("deployment branches and tags は、タグ `v*` と枝 `main`", one)
        # tuf-online（online の鍵）は主の枝だけ（P-12 の段1設計 決め41）
        self.assertIn("`tuf-online` の deployment branches and tags は枝 `main` だけ", one)
        self.assertNotIn("deployment branches は tags `v*` だけ", one)
        # 秘密の並びの頭も、環境 release を使う CI に主の枝から起こすプレビュー版を含める（P-12 の段1設計 決め43）
        self.assertIn("environment `release`（`v*` のタグの正式版の CI と、主の枝から手で起こすプレビュー版の CI が使う）", one)

    def test_install_images_have_a_way_to_take_them(self):
        # README の入れ方の画像の名・写す画面・条件（法務調査 L-35）を手順書 02 の節に置き、10 の行が引く（P-12 の段1設計 決め44）
        two = next((TOOLS / "runbooks").glob("02_*.md")).read_text(encoding="utf-8")
        ten = next((TOOLS / "runbooks").glob("10_*.md")).read_text(encoding="utf-8")
        self.assertIn("\n## 入れ方の画像", two)
        section = two[two.index("\n## 入れ方の画像"):]
        section = section[: section.index("\n## ", 1)]
        readme = (ROOT / "README.md").read_text(encoding="utf-8")
        for name in sorted(set(re.findall(r"docs/jp/install/([a-z0-9-]+\.png)", readme))):
            self.assertIn(f"`{name}`", section)
        for word in ("L-35", "切り抜き", "大きさの変更だけ", "Insider", "Used with permission from Microsoft.", "readme_links_and_images_exist"):
            self.assertIn(word, section)
        row = next(line for line in ten.splitlines() if line.startswith("|入れ方の画像|"))
        self.assertIn("02 の「入れ方の画像」", row)

    def test_reviewer_field_is_said_to_be_public(self):
        # 前書きの reviewed_by は公開リポジトリと参照情報の包みに載るので、同意を得た表記にする（P-12 の段1設計 決め45）
        for name in ("07_*.md", "08_*.md", "10_*.md"):
            text = next((TOOLS / "runbooks").glob(name)).read_text(encoding="utf-8")
            lines = [line for line in text.splitlines() if "reviewed_by" in line]
            self.assertTrue(lines, name)
            self.assertTrue(all("同意を得た表記" in line for line in lines), (name, lines))

    def test_runbooks_cite_existing_tool_flags(self):
        # 手順書・README・SECURITY.md が引く道具の `--名` は、その道具の源に在る（P-12 の段1設計 決め22）
        docs = sorted((TOOLS / "runbooks").glob("*.md")) + [ROOT / "README.md", TOOLS / "README.md", ROOT / "SECURITY.md"]
        pat = re.compile(r"(?<![A-Za-z0-9_/.-])(?:tools/)?([a-z][a-z0-9_]+\.(?:sh|py))((?:[ \t]+(?:--[a-z0-9-]+|[^\s`|（）、。]+))*)")
        bad = []
        for d in docs:
            for line in d.read_text(encoding="utf-8").splitlines():
                for m in pat.finditer(line):
                    tool = TOOLS / m.group(1)
                    for flag in re.findall(r"--[a-z0-9][a-z0-9-]*", m.group(2)):
                        if not tool.is_file() or flag not in tool.read_text(encoding="utf-8"):
                            bad.append(f"{d.name}: {m.group(1)} {flag}")
        self.assertEqual(sorted(set(bad)), [], "道具に無い引数を引いている")

    def test_runbook_01_lists_every_workflow_secret(self):
        # workflow が引く秘密（GITHUB_TOKEN を除く）は全部、手順書 01 の置き場の一覧に出る。名の境で照らす
        # （APPLE_API_KEY は APPLE_API_KEY_BASE64 の頭）。P-12 の段1設計 決め21
        one = (TOOLS / "runbooks" / "01_GitHub_の設定.md").read_text(encoding="utf-8")
        names = set()
        for p in (ROOT / ".github" / "workflows").glob("*.yml"):
            names |= set(re.findall(r"secrets\.([A-Z0-9_]+)", p.read_text(encoding="utf-8")))
        names.discard("GITHUB_TOKEN")
        missing = [n for n in sorted(names) if not re.search(r"(?<![A-Z0-9_])" + n + r"(?![A-Z0-9_])", one)]
        self.assertTrue(names)
        self.assertEqual(missing, [], "手順書 01 に無い workflow の秘密")

    def test_runbooks_cover_the_scorecard_pull_request(self):
        # PR を作る許しの確かめ（手順書 01）と、bot の PR の CI の承認（手順書 07。P-12 の段1設計 決め12）
        one = (TOOLS / "runbooks" / "01_GitHub_の設定.md").read_text(encoding="utf-8")
        self.assertIn("gh api /repos/<owner/repo>/actions/permissions/workflow", one)
        seven = (TOOLS / "runbooks" / "07_四半期の追従.md").read_text(encoding="utf-8")
        self.assertIn("承認", seven)

    def test_release_runbook_sets_the_version_the_tag_check_reads(self):
        # release.yml の version の job（release_version.py）はタグ ＝ tauri.conf.json の version を求める（P-12 の段1設計 決め11）
        text = (TOOLS / "runbooks" / "02_リリース.md").read_text(encoding="utf-8")
        self.assertIn("`dev/src/app-tauri/tauri.conf.json` の `version`", text)
        self.assertIn("python3 tools/release_version.py --tag v<版>", text)

    def test_release_runbook_orders_reference_form_changes(self):
        # 参照情報の形を変えた版は、新しい版を出す → 両方の形に合う包みで最低限の版を上げる → 新しい形の包み、の順
        # （古い版のアプリは形の合わない包みを丸ごと拒む。core-ref の取り込みの形の確かめ。P-12 の段1設計 決め10 の改め）
        text = (TOOLS / "runbooks" / "02_リリース.md").read_text(encoding="utf-8")
        self.assertIn("参照情報の形を変えた版", text)
        self.assertIn("両方の形に合う包み", text)
        self.assertIn("新しい形の包み", text)

    def test_release_runbook_publishes_the_preview_where_its_guide_points(self):
        # プレビュー版の配布物は案内の URL の先（GitHub の prerelease とミラー）に置く（第9章 5.1。P-12 の段1設計 決め17・18）
        text = (TOOLS / "runbooks" / "02_リリース.md").read_text(encoding="utf-8")
        preview = text.split("## プレビュー版", 1)[1].split("\n## ", 1)[0]
        self.assertIn("prerelease", preview)
        self.assertIn("site/update/mirror/preview/latest.json", preview)
        self.assertNotIn("ミラー・README には置かない", preview)

    def test_release_runbook_gives_the_update_json_bases_as_directories(self):
        # 案内の URL は基に配布物の名を join する。段12 に値の形を書く（P-12 の段1設計 決め19、app-operator の決め31）
        text = (TOOLS / "runbooks" / "02_リリース.md").read_text(encoding="utf-8")
        step = next(l for l in text.splitlines() if l.startswith("12. "))
        self.assertIn("--github-base https://github.com/<owner/repo>/releases/download/v<版>/", step)
        self.assertIn("--mirror-base https://<bucket>.<endpoint>/release/<版>/", step)

    def test_runbooks_re_sign_targets_and_release_before_they_expire(self):
        # targets と委任 release は期限（6か月）の前に5か月ごと、期限の30日前からは CI が知らせる（第1章 18.1。P-12 の段1設計 決め20）
        zero = (TOOLS / "runbooks" / "00_体制と頻度.md").read_text(encoding="utf-8")
        rows = zero.splitlines()
        five = next(l for l in rows if l.startswith("| 5か月ごと"))
        self.assertIn("nrsd-operator tuf-targets --token-pub", five)
        self.assertIn("nrsd-operator tuf-release --version <今の正式版>", five)
        yearly = next(l for l in rows if l.startswith("| 年1回"))
        self.assertNotIn("targets（180日）", yearly)
        four = (TOOLS / "runbooks" / "04_tuf-online.md").read_text(encoding="utf-8")
        self.assertIn("tools/tuf_expiry.py", four)
        fivebook = (TOOLS / "runbooks" / "05_鍵の事故.md").read_text(encoding="utf-8")
        self.assertNotIn("targets（180日）の残り", fivebook)

    def test_runbooks_cite_the_release_steps_by_their_current_numbers(self):
        # 手順書 03・06 が引く 02 の段の番号を、02 の段の中身と結ぶ（02 に段が足されて番号がずれたら赤。P-12 の段1設計 決め18）
        two = (TOOLS / "runbooks" / "02_リリース.md").read_text(encoding="utf-8")
        for head in ("9. ミラーへ写す", "11. README の区画", "12. 更新の案内", "14. 参照情報の「最低限の版」"):
            self.assertIn("\n" + head, two)
        six = (TOOLS / "runbooks" / "06_誤りのある版.md").read_text(encoding="utf-8")
        self.assertIn("（GitHub 用とミラー用。02 の12）", six)
        self.assertIn("直した版に上げる（02 の14）", six)
        self.assertIn("直した版で書き換える（02 の11）", six)
        three = (TOOLS / "runbooks" / "03_ミラー.md").read_text(encoding="utf-8")
        self.assertIn("## 写す（リリースごと。02 の9・12）", three)
        self.assertIn("`tools/readme_dist.py --mirror-base` に渡す（02 の11）", three)
        self.assertIn("新しい置き場にして出し直す（02 の12）", three)
        # ミラーに残すプレビュー版は、プレビュー版の案内が指す最新の1つだけ（第9章 5.1）
        self.assertIn("プレビュー版の案内が指す最新の1つだけ残し", three)


class TufExpiry(unittest.TestCase):
    """TUF の役割の期限の確かめ（tools/tuf_expiry.py。第9章 4.3、P-10 の段1設計 決め74）。"""

    NOW = "2027-01-01T00:00:00Z"

    def run_tool(self, d, days=30):
        return subprocess.run(
            [sys.executable, str(TOOLS / "tuf_expiry.py"), "--tuf", str(d), "--days", str(days), "--now", self.NOW],
            capture_output=True,
            text=True,
            encoding="utf-8",
        )

    def write(self, d, name, expires):
        import json

        body = {"signed": {"_type": "x", "version": 1, "expires": expires}, "signatures": []}
        (d / name).write_text(json.dumps(body), encoding="utf-8")

    def errors(self, r):
        return [l for l in r.stdout.splitlines() if l.startswith("::error")]

    def test_fails_only_for_the_latest_role_within_the_margin(self):
        with tempfile.TemporaryDirectory() as t:
            d = Path(t)
            self.write(d, "1.root.json", "2027-01-10T00:00:00Z")  # 古い版は見ない
            self.write(d, "2.root.json", "2028-01-01T00:00:00Z")
            self.write(d, "3.targets.json", "2027-01-20T00:00:00Z")  # 残り19日
            self.write(d, "5.reference.json", "2027-04-01T00:00:00Z")
            self.write(d, "4.release.json", "2027-06-01T00:00:00Z")
            self.write(d, "7.snapshot.json", "2027-01-02T00:00:00Z")  # snapshot・timestamp は見ない
            self.write(d, "timestamp.json", "2027-01-02T00:00:00Z")
            r = self.run_tool(d)
            self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
            errs = self.errors(r)
            self.assertEqual(len(errs), 1, errs)
            self.assertIn("targets", errs[0])
            self.assertIn("19", errs[0])

    def test_passes_when_every_role_has_margin(self):
        with tempfile.TemporaryDirectory() as t:
            d = Path(t)
            for name in ("1.root.json", "1.targets.json", "1.reference.json", "1.release.json"):
                self.write(d, name, "2027-06-01T00:00:00Z")
            r = self.run_tool(d)
            self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
            self.assertEqual(self.errors(r), [])

    def test_no_role_files_yet_is_not_an_error(self):
        # 初回の tuf-init の前
        with tempfile.TemporaryDirectory() as t:
            r = self.run_tool(Path(t))
            self.assertEqual(r.returncode, 0, r.stdout + r.stderr)

    def test_unreadable_role_file_fails(self):
        with tempfile.TemporaryDirectory() as t:
            d = Path(t)
            (d / "1.release.json").write_text("{", encoding="utf-8")
            r = self.run_tool(d)
            self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
            self.assertTrue(self.errors(r))


class OpenpgpKeyCheck(unittest.TestCase):
    """指摘の暗号化の OpenPGP の鍵の確かめ（tools/openpgp_key_check.py。RFC 9116 の 2.5.4、P-12 の段1設計 決め35）。

    鍵は試験の一時の homedir で gpg が作る（利用者の鍵束に触らない。名は RFC 2606 の予約の example.invalid）。
    """

    @classmethod
    def setUpClass(cls):
        cls.home = tempfile.mkdtemp(prefix="nrsd-openpgp-")
        cls.out = Path(tempfile.mkdtemp(prefix="nrsd-openpgp-out-"))
        cls.good = cls.make("Good <good@example.invalid>", "future-default", "default", "2y")
        cls.sign_only = cls.make("Sign <sign@example.invalid>", "ed25519", "sign", "2y")
        cls.short = cls.make("Short <short@example.invalid>", "future-default", "default", "30d")
        cls.old = cls.make("Old <old@example.invalid>", "future-default", "default", "2y")
        # security.txt の電子署名（RFC 9116 の 2.3。P-12 の段1設計 決め36）。古い鍵の署名は取り消す前に作る
        body = cls.out / "body.txt"
        body.write_text("Contact: mailto:security@example.invalid\nExpires: 2030-01-01T00:00:00.000Z\n", encoding="utf-8")
        cls.signed = {}
        for name, fpr in (("good", cls.good), ("short", cls.short), ("old", cls.old)):
            cls.signed[name] = cls.out / f"security-{name}.txt"
            cls.signed[name].write_bytes(cls.gpg("--clearsign", "--local-user", fpr, "--output", "-", str(body)))
        # 作った時の取り消しの証明書は行頭に ':' があり、消してから取り込む（手順書 05）
        rev = Path(cls.home, "openpgp-revocs.d", cls.old + ".rev").read_text(encoding="utf-8")
        (cls.out / "old.rev").write_text(rev.replace(":-----BEGIN", "-----BEGIN"), encoding="utf-8")
        cls.gpg("--import", str(cls.out / "old.rev"))

    @classmethod
    def tearDownClass(cls):
        subprocess.run(["gpgconf", "--homedir", cls.home, "--kill", "all"], capture_output=True)
        shutil.rmtree(cls.home, ignore_errors=True)
        shutil.rmtree(cls.out, ignore_errors=True)

    @classmethod
    def gpg(cls, *args):
        r = subprocess.run(
            ["gpg", "--homedir", cls.home, "--batch", "--no-tty", "--pinentry-mode", "loopback", "--passphrase", "", *args],
            capture_output=True,
        )
        if r.returncode != 0:
            raise AssertionError(f"gpg {' '.join(args)}: {r.stderr.decode('utf-8', 'replace')}")
        return r.stdout

    @classmethod
    def make(cls, uid, algo, usage, expire):
        cls.gpg("--quick-generate-key", uid, algo, usage, expire)
        listing = cls.gpg("--with-colons", "--list-keys", "=" + uid).decode("utf-8")
        return next(l.split(":")[9] for l in listing.splitlines() if l.startswith("fpr:"))

    def export(self, name, *fprs, secret=False, armor=True):
        p = self.out / name
        p.write_bytes(self.gpg(*(["--armor"] if armor else []), "--export-secret-keys" if secret else "--export", *fprs))
        return p

    def run_tool(self, key, days=365, txt=None):
        until = dt.datetime.now(dt.timezone.utc) + dt.timedelta(days=days)
        sec = self.out / f"security-{days}.yaml"
        sec.write_text(f"expires: '{until.strftime('%Y-%m-%dT%H:%M:%S.000Z')}'\n", encoding="utf-8")
        txt = txt or self.signed["good"]
        return subprocess.run(
            [sys.executable, str(TOOLS / "openpgp_key_check.py"), "--key", str(key), "--security", str(sec)]
            + ["--security-txt", str(txt)],
            capture_output=True,
            text=True,
            encoding="utf-8",
        )

    def test_public_key_passes(self):
        r = self.run_tool(self.export("good.asc", self.good))
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn(self.good, r.stdout)

    def test_secret_key_export_fails(self):
        r = self.run_tool(self.export("secret.asc", self.good, secret=True))
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("秘密鍵", r.stdout)

    def test_binary_export_fails(self):
        r = self.run_tool(self.export("good.gpg", self.good, armor=False))
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)

    def test_key_without_encryption_fails(self):
        r = self.run_tool(self.export("sign.asc", self.sign_only))
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("暗号化", r.stdout)

    def test_key_expiring_before_security_txt_fails(self):
        key = self.export("short.asc", self.short)
        r = self.run_tool(key, days=365)
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("期限", r.stdout)
        r = self.run_tool(key, days=10, txt=self.signed["short"])
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)

    def test_revoked_key_alone_fails(self):
        r = self.run_tool(self.export("old.asc", self.old))
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("取り消", r.stdout)

    def test_revoked_and_new_key_pass(self):
        # 手順書 05：取り消した古い鍵と新しい鍵を1つのファイルに置く
        r = self.run_tool(self.export("both.asc", self.old, self.good))
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn(self.good, r.stdout)

    def test_unsigned_security_txt_fails(self):
        r = self.run_tool(self.export("good.asc", self.good), txt=self.out / "body.txt")
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("電子署名が無い", r.stdout)

    def test_signature_by_a_key_outside_the_file_fails(self):
        # 良い鍵の署名を、短い鍵だけのファイルで確かめる（鍵が無い：ERRSIG）
        r = self.run_tool(self.export("short.asc", self.short), days=10)
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("ERRSIG", r.stdout)

    def test_tampered_security_txt_fails(self):
        text = self.signed["good"].read_text(encoding="utf-8")
        tampered = self.out / "tampered.txt"
        tampered.write_text(text.replace("security@example.invalid", "attacker@example.invalid"), encoding="utf-8")
        r = self.run_tool(self.export("good.asc", self.good), txt=tampered)
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("BADSIG", r.stdout)

    def test_signature_by_a_key_expiring_before_security_txt_fails(self):
        # 鍵のファイルに使える鍵が在っても、署名した鍵（短い鍵）の期限が Expires より前なら落ちる
        r = self.run_tool(self.export("good-short.asc", self.good, self.short), txt=self.signed["short"])
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("使える鍵でない", r.stdout)

    def test_signature_by_the_revoked_key_fails(self):
        # 手順書 05：鍵を入れ替えたら、取り消した鍵の署名を新しい鍵で付け直す
        r = self.run_tool(self.export("both.asc", self.old, self.good), txt=self.signed["old"])
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("REVKEYSIG", r.stdout)

    def test_repo_key_passes_when_present(self):
        # 鍵の無い間の赤は refbuild の security_txt_contact_is_filled_and_openpgp_key_exists（設計どおりの赤）
        if not (ROOT / "site" / ".well-known" / "openpgp-key.txt").is_file():
            return
        r = subprocess.run(
            [sys.executable, str(TOOLS / "openpgp_key_check.py")], capture_output=True, text=True, encoding="utf-8"
        )
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)


class ReferenceTerms(unittest.TestCase):
    def test_terms_name_only_the_system_in_the_user_agent(self):
        # 外への要求は全部アプリの取得で、User-Agent は本システムの名と版。殻の更新の部品は端末の外へ出ない
        # （第9章 4.1・4.3、第12章 5.2。P-7 の段1設計 決め21）
        for lang, system, updater in (
            ("ja", "本システムの名前と版", "更新の部品"),
            ("en", "System's name and version", "updater component"),
            ("zh", "本系统的名称与版本", "更新组件"),
        ):
            text = (ROOT / "reference" / "src" / "terms" / f"{lang}.md").read_text(encoding="utf-8")
            row = next(l for l in text.splitlines() if "User-Agent" in l)
            self.assertIn(system, row, lang)
            self.assertNotIn(updater, row, lang)


if __name__ == "__main__":
    sys.exit(unittest.main())


class ExtensionCompat(unittest.TestCase):
    # 拡張が書く値（版・software の名・WACZ の版）と互換の表 dev/compat.yaml の行を結ぶ（core-case の check_compat が
    # 表に無い出力を CAS-003・CAS-004 で断る。P-14 の段1設計 決め20）
    EXT = ROOT / "extension"

    def problems(self, version, package_version, changelog, rows, software, wacz):
        out = []
        if version != package_version:
            out.append(f"manifest {version} と package.json {package_version}")
        if not re.search(r"^## \[" + re.escape(version) + r"\]", changelog, re.M):
            out.append(f"CHANGELOG.md に ## [{version}] が無い")
        major = int(version.split(".")[0])
        if not any(
            r.get("extension_major") == major and r.get("software") == software and str(r.get("wacz_version")) == wacz
            for r in rows
        ):
            out.append(f"compat.yaml に {software} {major} / WACZ {wacz} の行が無い")
        return out

    def test_manifest_version_has_a_changelog_section_and_a_compat_row(self):
        import yaml

        manifest = json.loads((self.EXT / "manifest.json").read_text(encoding="utf-8"))
        package = json.loads((self.EXT / "package.json").read_text(encoding="utf-8"))
        changelog = (self.EXT / "CHANGELOG.md").read_text(encoding="utf-8")
        rows = yaml.safe_load((ROOT / "dev" / "compat.yaml").read_text(encoding="utf-8"))
        m = re.search(r"'([a-z-]+)/' \+ VERSION", (self.EXT / "background.js").read_text(encoding="utf-8"))
        w = re.search(r"const WACZ_VERSION = '([0-9.]+)'", (self.EXT / "lib" / "wacz.js").read_text(encoding="utf-8"))
        self.assertTrue(m and w, "software の名と WACZ_VERSION の字")
        args = (package["version"], changelog, rows, m.group(1), w.group(1))
        self.assertEqual(self.problems(manifest["version"], *args), [])
        # 主の版を上げて表の行を足し忘れた形は赤になる
        bumped = self.problems("2.0.0", "2.0.0", changelog + "\n## [2.0.0] - 2027-01-01\n", rows, m.group(1), w.group(1))
        self.assertEqual(len(bumped), 1, bumped)


class TufConsistency(unittest.TestCase):
    # 公開する TUF の targets と、包み・配布物の一致（第11章 8.1。P-10 の段1設計 決め78）
    def role(self, targets):
        return json.dumps({"signed": {"_type": "targets", "version": 1, "targets": targets}, "signatures": []})

    def make(self, d):
        import hashlib

        site = Path(d) / "site"
        (site / "reference" / "1").mkdir(parents=True)
        (site / "tuf").mkdir()
        body = b"index"
        (site / "reference" / "1" / "index.json").write_bytes(body)
        ref = {"reference/1/index.json": {"length": len(body), "hashes": {"sha256": hashlib.sha256(body).hexdigest()}}}
        (site / "tuf" / "1.reference.json").write_text(self.role(ref), encoding="utf-8")
        rel = {"dist/app.exe": {"length": 3, "hashes": {"sha256": "a" * 64}, "custom": {"version": "2026.12.1"}}}
        (site / "tuf" / "2.release.json").write_text(self.role(rel), encoding="utf-8")
        (site / "tuf" / "1.release.json").write_text(self.role({}), encoding="utf-8")  # 古い版は見ない
        sums = Path(d) / "sums"
        (sums / "2026.12.1").mkdir(parents=True)
        (sums / "2026.12.1" / "SHA256SUMS").write_text("a" * 64 + "  app.exe\n" + "b" * 64 + "  SBOM.json\n", encoding="utf-8")
        return site, sums

    def run_tool(self, site, sums):
        r = subprocess.run(
            [sys.executable, str(TOOLS / "tuf_consistency.py"), "--site", str(site), "--repo", "o/r", "--sums-dir", str(sums)],
            capture_output=True, text=True, env={**os.environ, "GITHUB_ACTIONS": "true"},
        )
        return r.returncode, r.stdout + r.stderr

    def test_matches_and_mismatches(self):
        with tempfile.TemporaryDirectory() as d:
            site, sums = self.make(d)
            self.assertEqual(self.run_tool(site, sums)[0], 0)
            (site / "reference" / "1" / "index.json").write_bytes(b"changed")
            rc, out = self.run_tool(site, sums)
            self.assertEqual(rc, 1)
            self.assertIn("reference/1/index.json", out)
            self.assertIn("::error", out)
        with tempfile.TemporaryDirectory() as d:
            site, sums = self.make(d)
            (sums / "2026.12.1" / "SHA256SUMS").write_text("b" * 64 + "  SBOM.json\n", encoding="utf-8")
            rc, out = self.run_tool(site, sums)
            self.assertEqual(rc, 1)
            self.assertIn("dist/app.exe", out)

    def test_nothing_to_check_before_the_operator_signs(self):
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / "site" / "tuf").mkdir(parents=True)
            self.assertEqual(self.run_tool(Path(d) / "site", Path(d) / "sums")[0], 0)

    def test_unreadable_release_sums_say_why(self):
        # P-10 の段1設計 決め115 (d)：網から読めないリリースの SHA256SUMS は、訳（HTTP の番号か網の誤り）を添えて外れにする
        import urllib.error

        def missing(req, timeout):
            raise urllib.error.HTTPError(req.full_url, 404, "Not Found", None, None)

        tc = load("tuf_consistency")
        with tempfile.TemporaryDirectory() as d:
            site, _sums = self.make(d)
            with mock.patch("urllib.request.urlopen", missing), mock.patch("time.sleep", lambda s: None):
                bad, any_role = tc.problems(site, "o/r")
        self.assertTrue(any_role)
        self.assertTrue(any("SHA256SUMS of v2026.12.1 could not be read (HTTP 404)" in b for b in bad), bad)


class BundleAssets(unittest.TestCase):
    # 同梱の包みと root を公開ページの源から写す（第8章 3.4・第9章 4.3。P-9 の段1設計 決め32）
    def site(self, root):
        s = Path(root) / "site"
        for v in ("1", "2"):
            d = s / "reference" / v
            (d / "texts").mkdir(parents=True)
            (d / "index.json").write_text('{"v": %s}' % v, encoding="utf-8")
            (d / "texts" / "a.md").write_text("a" + v, encoding="utf-8")
        (s / "reference" / "latest.json").write_text("{}", encoding="utf-8")
        t = s / "tuf"
        t.mkdir()
        for n in ("1.root.json", "2.root.json", "3.targets.json", "timestamp.json"):
            (t / n).write_text(n, encoding="utf-8")
        (t / "notes.txt").write_text("x", encoding="utf-8")
        return s

    def stale_assets(self, root):
        # 開発機の dev-bundle の跡（試験用の root）と、Git の .gitkeep
        a = Path(root) / "assets"
        (a / "reference" / "reference" / "9").mkdir(parents=True)
        (a / "reference" / "tuf").mkdir(parents=True)
        (a / "reference" / "tuf" / "1.root.json").write_text("dev", encoding="utf-8")
        (a / "reference" / ".gitkeep").write_text("", encoding="utf-8")
        (a / "tuf").mkdir()
        (a / "tuf" / "root.json").write_text("dev", encoding="utf-8")
        return a

    def test_copies_the_newest_bundle_and_the_tuf_metadata(self):
        ba = load("bundle_assets")
        with tempfile.TemporaryDirectory() as d:
            s = self.site(d)
            a = self.stale_assets(d)
            self.assertEqual(ba.bundle(s, a, None), 2)
            ref = a / "reference"
            self.assertEqual(sorted(p.name for p in (ref / "reference").iterdir()), ["2"])
            self.assertEqual((ref / "reference" / "2" / "texts" / "a.md").read_text(encoding="utf-8"), "a2")
            self.assertEqual(
                sorted(p.name for p in (ref / "tuf").iterdir()),
                ["1.root.json", "2.root.json", "3.targets.json", "timestamp.json"],
            )
            self.assertEqual((ref / "tuf" / "1.root.json").read_text(encoding="utf-8"), "1.root.json")
            self.assertEqual((a / "tuf" / "root.json").read_text(encoding="utf-8"), "1.root.json")
            self.assertTrue((ref / ".gitkeep").is_file())

    def test_refuses_without_the_root_or_a_bundle(self):
        ba = load("bundle_assets")
        for broken in ("root", "index"):
            with tempfile.TemporaryDirectory() as d:
                s = self.site(d)
                if broken == "root":
                    (s / "tuf" / "1.root.json").unlink()
                else:
                    (s / "reference" / "2" / "index.json").unlink()
                with mock.patch("sys.stderr"), self.assertRaises(SystemExit) as e:
                    ba.bundle(s, Path(d) / "assets", None)
                self.assertEqual(e.exception.code, 2, broken)

    def test_zip_is_the_same_bytes_from_the_same_site(self):
        ba = load("bundle_assets")
        with tempfile.TemporaryDirectory() as d:
            s = self.site(d)
            a = Path(d) / "assets"
            z1, z2 = Path(d) / "1.zip", Path(d) / "2.zip"
            ba.bundle(s, a, z1)
            os.utime(s / "reference" / "2" / "index.json", (1, 1))
            ba.bundle(s, a, z2)
            self.assertEqual(z1.read_bytes(), z2.read_bytes())
            import zipfile

            names = zipfile.ZipFile(z1).namelist()
            self.assertEqual(names, sorted(names))
            self.assertIn("root.json", names)
            self.assertIn("reference/2/texts/a.md", names)
            self.assertIn("tuf/3.targets.json", names)
            self.assertFalse(any(n.startswith("reference/1/") for n in names))


class PixelDiff(unittest.TestCase):
    """T-L5-06 の道具（tools/pixel_diff.py）。Pillow は CI の test の job が入れる。"""

    def setUp(self):
        try:
            import PIL  # noqa: F401
        except ImportError:
            self.skipTest("Pillow が無い")

    def test_max_diff_and_limit(self):
        from PIL import Image

        pd = load("pixel_diff")
        a = Image.new("RGB", (4, 3), (10, 20, 30))
        b = Image.new("RGB", (4, 3), (10, 20, 30))
        b.putpixel((1, 1), (12, 20, 30))
        self.assertEqual(pd.max_diff(a, b), 2)
        self.assertIsNone(pd.max_diff(a, Image.new("RGB", (3, 3))))
        # CI の試験の job は GITHUB_ACTIONS=true で流れるので、注記をその job に漏らさない（P-10 の決め46）
        with tempfile.TemporaryDirectory() as d, mock.patch.dict(os.environ):
            os.environ.pop("GITHUB_ACTIONS", None)
            pa, pb = f"{d}/a.png", f"{d}/b.png"
            a.save(pa)
            b.save(pb)
            self.assertEqual(pd.main(["--max", "2", pa, pb]), 0)
            self.assertEqual(pd.main(["--max", "1", pa, pb]), 1)

    def test_pixel_diff_allows_a_share_of_pixels_over_a_bound(self):
        # P-10 の決め50：成分の差の最大と、差が L を超える画素の割合の上限で許す（WPT の reftest の fuzzy と同じ形）
        from PIL import Image

        a = Image.new("RGB", (4, 3), (10, 20, 30))
        b = Image.new("RGB", (4, 3), (10, 20, 30))
        b.putpixel((0, 0), (12, 20, 30))
        with tempfile.TemporaryDirectory() as d, mock.patch.dict(os.environ):
            os.environ.pop("GITHUB_ACTIONS", None)
            pa, pb = f"{d}/a.png", f"{d}/b.png"
            a.save(pa)
            b.save(pb)
            pd = load("pixel_diff")
            self.assertEqual(pd.main(["--max", "2", "--over", "1", "--share", "0.1", pa, pb]), 0, "12画素の1つ（8.3%）は10%以下")
            self.assertEqual(pd.main(["--max", "2", "--over", "1", "--share", "0.05", pa, pb]), 1, "5%を超える")
            self.assertEqual(pd.main(["--max", "1", "--over", "1", "--share", "0.1", pa, pb]), 1, "最大は2で1を超える")

    def test_pixel_diff_annotates_pairs_over_the_limit(self):
        # P-10 の決め46：GitHub Actions の中では、限りを超えた組ごとに差の最大値・超えた画素の数・初めの位置を注記に
        from PIL import Image

        a = Image.new("RGB", (4, 3), (10, 20, 30))
        b = Image.new("RGB", (4, 3), (10, 20, 30))
        b.putpixel((2, 1), (10, 23, 30))
        env = {**os.environ, "GITHUB_ACTIONS": "true"}
        with tempfile.TemporaryDirectory() as d:
            pa, pb = f"{d}/delivery_000.png", f"{d}/b.png"
            a.save(pa)
            b.save(pb)
            r = subprocess.run([sys.executable, str(TOOLS / "pixel_diff.py"), "--max", "1", pa, pb], capture_output=True, text=True, env=env)
            self.assertEqual(r.returncode, 1)
            notes = [line for line in r.stdout.splitlines() if line.startswith("::error ")]
            self.assertEqual(len(notes), 1, r.stdout)
            self.assertIn("PIXEL DIFF delivery_000.png vs b.png", notes[0])
            self.assertIn("max diff 3", notes[0])
            self.assertIn("1 pixels over 1", notes[0])
            self.assertIn("first at (2, 1)", notes[0])
            r = subprocess.run([sys.executable, str(TOOLS / "pixel_diff.py"), "--max", "1", pa, pa], capture_output=True, text=True, env=env)
            self.assertEqual(r.returncode, 0)
            self.assertNotIn("::error", r.stdout)


@unittest.skipUnless(shutil.which("openssl") and shutil.which("bash"), "openssl か bash が無い")
class MacosSelfSignedCert(unittest.TestCase):
    """macOS の自己署名の証明書の台本（tools/macos_self_signed_cert.sh。第9章 3.1。P-12 の段1設計 決め38、段2設計 (410) の項1・6）。"""

    NAME = "NRSD c2pa4cosplayer self-signed"

    def run_script(self, *args):
        return subprocess.run(["bash", str(TOOLS / "macos_self_signed_cert.sh"), *args], capture_output=True, text=True)

    def test_makes_a_code_signing_certificate_in_a_p12_the_keychain_reads(self):
        with tempfile.TemporaryDirectory() as d:
            out = Path(d) / "cert"
            r = self.run_script(str(out), self.NAME)
            self.assertEqual(r.returncode, 0, r.stderr)
            self.assertEqual(sorted(p.name for p in out.iterdir()), ["cert.p12", "cert.pem", "password.txt"])
            # 秘密の物は持ち主だけが読める。PEM の秘密鍵は残さない
            for name in ("cert.p12", "password.txt"):
                self.assertEqual((out / name).stat().st_mode & 0o077, 0, name)
            self.assertNotIn(b"PRIVATE KEY", (out / "cert.pem").read_bytes())
            text = subprocess.run(["openssl", "x509", "-in", str(out / "cert.pem"), "-noout", "-text"], capture_output=True, text=True, check=True).stdout
            self.assertRegex(text, r"CN\s*=\s*NRSD c2pa4cosplayer self-signed")
            self.assertIn("Code Signing", text)
            self.assertIn("Digital Signature", text)
            self.assertIn("CA:FALSE", text)
            # macOS の鍵束が読む形（3DES と SHA-1 の MAC。段1設計 決め38 の OY3）
            info = subprocess.run(
                ["openssl", "pkcs12", "-in", str(out / "cert.p12"), "-info", "-noout", "-passin", f"file:{out / 'password.txt'}"],
                capture_output=True, text=True,
            )
            self.assertEqual(info.returncode, 0, info.stderr)
            both = info.stdout + info.stderr
            self.assertIn("pbeWithSHA1And3-KeyTripleDES-CBC", both)
            self.assertIn("MAC: sha1", both)
            # 置く秘密の名と身元の名を示す
            for n in ("NRSD_MACOS_SELF_SIGNED_P12", "NRSD_MACOS_SELF_SIGNED_PASSWORD", "NRSD_MACOS_SELF_SIGNED_IDENTITY", self.NAME):
                self.assertIn(n, r.stdout)
            self.assertIn("sha256 fingerprint", r.stdout.lower())

    def test_refuses_a_used_place_and_odd_names(self):
        with tempfile.TemporaryDirectory() as d:
            used = Path(d) / "used"
            used.mkdir()
            (used / "keep.txt").write_text("x", encoding="utf-8")
            r = self.run_script(str(used), self.NAME)
            self.assertNotEqual(r.returncode, 0)
            self.assertEqual(sorted(p.name for p in used.iterdir()), ["keep.txt"])
            r = self.run_script(str(Path(d) / "odd"), "a/b=c")
            self.assertNotEqual(r.returncode, 0)
            self.assertFalse((Path(d) / "odd").exists())
            r = self.run_script(str(Path(d) / "noname"))
            self.assertNotEqual(r.returncode, 0)
            self.assertFalse((Path(d) / "noname").exists())
