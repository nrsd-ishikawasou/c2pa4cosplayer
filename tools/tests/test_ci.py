# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""P-10 骨格と CI の試験（段1設計 14）。workflow の形、deny.toml、dependabot、CHANGELOG、XLIFF の往復、文言の平易さ、known_red、release_version。
repo-check の `tools_unit_tests_pass`（cargo test）からも回る。PyYAML が要る。"""
import contextlib
import importlib.util
import io
import json
import os
import re
import struct
import subprocess
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path
from unittest import mock

import yaml

ROOT = Path(__file__).resolve().parents[2]
WF = ROOT / ".github" / "workflows"
SHA_RE = re.compile(r"^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+(/[A-Za-z0-9_./-]+)?@[0-9a-f]{40}$")


def load(name):
    spec = importlib.util.spec_from_file_location(name, ROOT / "tools" / f"{name}.py")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def workflows():
    out = {}
    for p in sorted(WF.glob("*.yml")):
        out[p.name] = yaml.safe_load(p.read_text(encoding="utf-8"))
    return out


def steps_of(job):
    return job.get("steps", [])


class Workflows(unittest.TestCase):
    def test_the_eight_workflows_exist_and_parse(self):
        names = set(workflows())
        self.assertEqual(
            names,
            {"ci.yml", "release.yml", "pages.yml", "scorecard.yml", "codeql.yml", "preview.yml", "perf.yml", "install-shots.yml"},
        )

    def test_install_shots_takes_the_macos_images_with_the_tool(self):
        # README の macOS の入れ方の画像は、道具か workflow を変えた push と手で起こした時だけ、macOS の runner で
        # アドホックの DMG を組み、道具で撮って成果物に上げる（P-12 の段1設計 決め49）
        wf = workflows()["install-shots.yml"]
        on = wf.get(True) or wf.get("on")
        self.assertEqual(
            sorted(on["push"]["paths"]), [".github/workflows/install-shots.yml", "tools/install_shots_macos.sh"]
        )
        self.assertIn("workflow_dispatch", on)
        job = wf["jobs"]["macos"]
        self.assertEqual(job["runs-on"], "macos-latest")
        runs = [str(st.get("run", "")) for st in steps_of(job)]
        self.assertTrue(any("--config tauri.macos-adhoc.conf.json" in r for r in runs), runs)
        self.assertTrue(any("tools/install_shots_macos.sh" in r for r in runs), runs)
        up = [st for st in steps_of(job) if str(st.get("uses", "")).startswith("actions/upload-artifact@")]
        self.assertEqual(len(up), 1)
        self.assertEqual(up[0]["with"]["name"], "install-shots-macos")
        self.assertEqual(up[0].get("if"), "always()")

    def test_ci_has_the_test_levels_jobs(self):
        # 第11章 8.1「試験の段」：L2 shell、L4 e2e（Linux の容器と Windows）、L5 dist、T-L5-06 pixels
        ci = workflows()["ci.yml"]
        jobs = ci["jobs"]
        for j in ("shell", "e2e", "dist", "pixels", "pixels-compare"):
            self.assertIn(j, jobs)
        self.assertEqual(jobs["shell"]["container"], "ubuntu:22.04")
        names = [m["name"] for m in jobs["e2e"]["strategy"]["matrix"]["include"]]
        self.assertEqual(names, ["linux", "windows"])
        e2e_runs = "\n".join(str(st.get("run", "")) for st in jobs["e2e"]["steps"])
        self.assertIn("tauri-driver@2.0.6", e2e_runs)
        self.assertIn("xvfb-run", e2e_runs)
        self.assertIn("dev-bundle", e2e_runs)
        dist_runs = "\n".join(str(st.get("run", "")) for st in jobs["dist"]["steps"])
        # 資格が無い時の形で組む（P-10 の段1設計 決め109 の (e)。重ねと形の全部は SigningMode の試験が見る）
        self.assertIn("tauri.windows-unsigned.conf.json", dist_runs)
        self.assertIn("C2PA4COSPLAYER_DIST", dist_runs)
        self.assertIn("APPIMAGE_EXTRACT_AND_RUN=1", dist_runs)
        self.assertIn("known_red.py dist-test.log dist-e2e.log", dist_runs)
        # 署名の試験（T-L5-05）は一覧に無く、CI の dist でも資格の無い形の判定で流れる（飛ばす印は無くした。P-10 の段1設計
        # 決め79・決め109）
        release = workflows()["release.yml"]["jobs"]
        real = [st for j in release.values() for st in j.get("steps", []) if st.get("name") == "real artifacts"]
        self.assertTrue(real)
        # T-L5-08 の依りの一覧の埋め込みは、cargo auditable で組む release・preview の実物の試験だけが印を置き、CI の dist
        # （auditable で組まない）は置かない（P-9 の段1設計 決め46）
        self.assertIn("C2PA4COSPLAYER_DIST_AUDITABLE=1", "\n".join(str(st.get("run", "")) for st in real))
        preview = workflows()["preview.yml"]["jobs"]
        preview_real = [st for j in preview.values() for st in j.get("steps", []) if st.get("name") == "real artifacts"]
        self.assertTrue(preview_real)
        self.assertIn("C2PA4COSPLAYER_DIST_AUDITABLE=1", "\n".join(str(st.get("run", "")) for st in preview_real))
        self.assertNotIn("C2PA4COSPLAYER_DIST_AUDITABLE", dist_runs)
        self.assertNotIn("test_t_l5_05", (ROOT / "tools" / "known_red.txt").read_text(encoding="utf-8"))
        t_dist = (ROOT / "tools" / "tests" / "test_dist.py").read_text(encoding="utf-8")
        body = t_dist.split("def test_t_l5_05_signatures_present", 1)[1].split("\n    def ", 1)[0]
        self.assertIn('signing_mode("windows")', body)
        self.assertIn('signing_mode("macos")', body)
        self.assertNotIn("DIST_UNSIGNED", body)
        self.assertEqual(sorted(jobs["pixels"]["strategy"]["matrix"]["os"]), ["macos-latest", "ubuntu-latest", "windows-latest"])
        # 層の種類・フォント・絵文字の見本の札も同じ置き場に書いて比べる（core-render の段1設計 決め23）。札の試験は seq_04 と
        # 別の命令で流す（試験の名の絞りは選んだ全部の試験の物に掛かる）
        out = [st for st in jobs["pixels"]["steps"] if "NRSD_PIXELS_OUT" in str(st.get("env", ""))]
        self.assertEqual(len(out), 1)
        self.assertIn("-p core-render --lib render_cards_for_pixels", out[0]["run"])
        self.assertNotIn("--test seq_04 -p core-render", out[0]["run"])
        # 第1章 14.2 の5 の許し方（P-10 の段1設計 決め50）
        self.assertIn("pixel_diff.py --max 2 --over 1 --share 0.001", "\n".join(str(st.get("run", "")) for st in jobs["pixels-compare"]["steps"]))
        for j in ("shell", "e2e", "dist", "pixels-compare"):
            self.assertIn(j, jobs["check"]["needs"])

    def test_preview_builds_three_os_with_the_preview_overlay(self):
        pv = workflows()["preview.yml"]
        self.assertIn("version", pv[True]["workflow_dispatch"]["inputs"])
        build = pv["jobs"]["build"]
        self.assertEqual(build["environment"], "release")
        self.assertEqual([m["name"] for m in build["strategy"]["matrix"]["include"]], ["windows", "macos", "linux"])
        runs = "\n".join(str(st.get("run", "")) for st in build["steps"])
        self.assertIn("--config tauri.preview.conf.json", runs)
        self.assertIn("inputs.version", runs)
        self.assertNotIn("attest", str(build.get("permissions", {})))

    def test_preview_runs_the_release_checks_that_reach_participants(self):
        """プレビュー版は試行の参加者に渡す配布（第9章 5.1）なので、CI の門・配布物の試験・minos・LGPL の段は release と同じ道具で
        （部品表・出どころの証明・同梱の包みの写しは正式版だけ）。P-10 の段1設計 決め80。"""
        pv = workflows()["preview.yml"]
        guard = pv["jobs"]["guard"]
        self.assertIn("release_ci_gate.py", "\n".join(str(st.get("run", "")) for st in steps_of(guard)))
        # 資格の環境 release に入るのは主の枝から起こした時だけ（第11章 8.3。P-10 の段1設計 決め112）
        self.assertIn('"$GITHUB_REF" = "refs/heads/${{ github.event.repository.default_branch }}"', "\n".join(str(st.get("run", "")) for st in steps_of(guard)))
        self.assertEqual(guard.get("permissions", {}).get("checks"), "read")
        runs = "\n".join(str(st.get("run", "")) for st in steps_of(pv["jobs"]["build"]))
        for tool in (
            "python3 -m unittest tools.tests.test_dist",
            "known_red.py dist-test.log",
            "check_macos_minos.sh",
            "appimage_runtime_hash.sh",
            "appimage_libs.sh",
            "lgpl_sources.sh",
            "--appimage-libs",
            "python3-pip",
        ):
            self.assertIn(tool, runs, tool)
        self.assertNotIn("C2PA4COSPLAYER_DIST_UNSIGNED", runs)

    def test_preview_drafts_a_prerelease_that_is_not_latest(self):
        """第9章 5.1：プレビュー版の配布物は更新の案内の URL の先として GitHub のリリースに置く（prerelease、最新にしない）。P-10 の決め73。"""
        pv = workflows()["preview.yml"]
        draft = pv["jobs"]["draft"]
        self.assertEqual(draft["needs"], "build")
        self.assertEqual(draft["permissions"], {"contents": "write"})
        runs = "\n".join(str(st.get("run", "")) for st in steps_of(draft))
        self.assertIn("SHA256SUMS", runs)
        gh = next(st for st in steps_of(draft) if st.get("uses", "").startswith("softprops/action-gh-release@"))
        w = gh["with"]
        self.assertIs(w["draft"], True)
        self.assertIs(w["prerelease"], True)
        self.assertIn(str(w["make_latest"]).lower(), ("false",))
        self.assertEqual(w["tag_name"], "v${{ inputs.version }}")
        self.assertEqual(w["target_commitish"], "${{ github.sha }}")
        self.assertEqual(w["files"], "dist/${{ inputs.version }}/*")
        self.assertIs(w["fail_on_unmatched_files"], True)
        # 頭の説明は、設定が版だけで案内の道をアプリが決める形（P-9 の決め30）
        head = (WF / "preview.yml").read_text(encoding="utf-8").split("name: preview", 1)[0]
        self.assertNotIn("tauri.preview.conf.json の別の URL", head)

    def test_every_apt_goes_through_the_retrying_script(self):
        """apt は全部 tools/apt_get.sh を通す（落ちた訳を注記に出し3回まで試す）。runner の上は checkout の後に tools/ から、
        容器（git が無く checkout の前に入れる）は API で回の commit から取った写しを /tmp から（P-10 の段1設計 決め81・90）。"""
        fetch = "github.rest.repos.getContent"
        direct = re.compile(r"(?m)^\s*(?:DEBIAN_FRONTEND=\S+\s+)?apt-get\s+(?:update|install)\b")
        tmp_uses = 0
        for name, wf in workflows().items():
            for job_name, job in wf.get("jobs", {}).items():
                steps = job.get("steps", [])
                runs = "\n".join(str(st.get("run", "")) for st in steps)
                if job.get("container"):
                    self.assertIn("/tmp/apt_get.sh", runs, f"{name} {job_name}：容器の job の apt も台本を通す")
                for i, st in enumerate(steps):
                    run = str(st.get("run", ""))
                    self.assertNotIn("sudo apt-get", run, f"{name} {job_name}")
                    self.assertIsNone(direct.search(run), f"{name} {job_name}：直の apt-get")
                    if "/tmp/apt_get.sh" in run:
                        tmp_uses += 1
                        self.assertTrue(job.get("container"), f"{name} {job_name}")
                        got = [s for s in steps[:i] if fetch in str((s.get("with") or {}).get("script", ""))]
                        self.assertTrue(got, f"{name} {job_name}：台本を取る段が前に無い")
                        self.assertTrue(str(got[-1]["uses"]).startswith("actions/github-script@"), f"{name} {job_name}")
                        self.assertIn("'tools/apt_get.sh'", got[-1]["with"]["script"])
                        self.assertIn("ref: context.sha", got[-1]["with"]["script"])
                        self.assertIn("'/tmp/apt_get.sh'", got[-1]["with"]["script"])
                        self.assertEqual(got[-1].get("if"), st.get("if"), f"{name} {job_name}：取る段と入れる段の条件")
                        checkout = [k for k, s in enumerate(steps) if str(s.get("uses", "")).startswith("actions/checkout@")]
                        self.assertTrue(checkout and checkout[0] > i, f"{name} {job_name}：checkout（git）は apt の後")
                    elif "apt_get.sh" in run:
                        self.assertFalse(job.get("container"), f"{name} {job_name}")
                        # 24.04 の runner で AppImage を起こす job だけは画面の部品（決め88）
                        want = "tools/apt_get.sh --no-upgrade xvfb xauth dbus" if job_name == "appimage-2404" else "tools/apt_get.sh libdbus-1-dev pkg-config"
                        self.assertIn(want, run, f"{name} {job_name}")
        uses = sum(str(st.get("run", "")).count("tools/apt_get.sh") for wf in workflows().values()
                   for job in wf.get("jobs", {}).values() for st in job.get("steps", []))
        self.assertEqual(uses, 6)
        # ci.yml の6つの容器の job（build・reproducible・shell・cpu-baseline・e2e・dist）と release・preview の build
        self.assertEqual(tmp_uses, 8)

    def test_verapdf_image_is_pinned(self):
        # P-10 の段1設計 決め95：PDF/A・PDF/UA の検証の像は、版の札と digest で固定する（`latest` は検証の規則の更新で、こちらが
        # 何も変えずに判定が変わり得る）。上げる時は札と digest を一緒に替える
        text = (ROOT / "tools" / "verapdf_check.sh").read_text(encoding="utf-8")
        self.assertRegex(text, r'IMG="\$\{VERAPDF_IMAGE:-verapdf/cli:v\d+\.\d+\.\d+@sha256:[0-9a-f]{64}\}"')
        self.assertNotIn("verapdf/cli:latest", text)

    def test_flatpak_metainfo_and_desktop_are_validated(self):
        # P-9 の段1設計 決め42：Flathub に出す metainfo と desktop を、AppStream の参照の道具（strict）と desktop-file-validate で
        # 毎回確かめる（Flathub の CI が出す時に初めて落ちる形にしない）
        steps = steps_of(workflows()["ci.yml"]["jobs"]["test"])
        runs = "\n".join(str(s.get("run", "")) for s in steps)
        self.assertIn("tools/apt_get.sh libdbus-1-dev pkg-config appstream desktop-file-utils libegl1 libgl1", runs)
        self.assertIn("appstreamcli validate --no-net --strict dev/flatpak/jp.nrsd.c2pa4cosplayer.metainfo.xml", runs)
        self.assertIn("desktop-file-validate dev/flatpak/jp.nrsd.c2pa4cosplayer.desktop", runs)

    def test_colr_glyphs_are_compared_with_skia(self):
        # core-render の段1設計 決め27：test の job は COLRv1 の全字の描画を書き出し、Skia（blackrenderer）と見比べる
        steps = steps_of(workflows()["ci.yml"]["jobs"]["test"])
        runs = [str(s.get("run", "")) for s in steps]
        cargo = [k for k, r in enumerate(runs) if "cargo test" in r and "--workspace" in r]
        self.assertEqual(len(cargo), 1)
        self.assertEqual((steps[cargo[0]].get("env") or {}).get("NRSD_COLR_OUT"), "${{ runner.temp }}/colr.bin")
        cmp = [k for k, r in enumerate(runs) if "tools/colr_compare.py" in r]
        self.assertEqual(len(cmp), 1)
        self.assertGreater(cmp[0], cargo[0])
        self.assertIn('"$RUNNER_TEMP/colr.bin"', runs[cmp[0]])
        pip = "\n".join(r for r in runs if "pip install" in r)
        for p in ("skia-python==144.1", "blackrenderer==0.8.2", "fonttools==4.69.1", "uharfbuzz==0.57.0", "numpy==2.5.5"):
            self.assertIn(p, pip)
        # skia-python の本体は系の libEGL・libGL を読む（ldd。同梱しない）。runner の像に頼らず入れる
        apt = "\n".join(r for r in runs if "tools/apt_get.sh" in r)
        self.assertIn("libegl1 libgl1", apt)

    def test_distributable_containers_upgrade_and_ci_checks_lgpl_sources(self):
        # 決め91：配る物を組む容器（ci の dist、release・preview の build）は入れる前に包みを置き場の最新に上げる（同梱の部品に最新の
        # 修正、その版の源が置き場にある）。CI の dist は、組んだ AppImage の同梱の部品の一覧と LGPL の源の版を release と同じ道具で
        # 毎回見る（源は落とさず URI を引くだけ）
        wfs = workflows()
        for wf, job in (("ci.yml", "dist"), ("release.yml", "build"), ("preview.yml", "build")):
            apt = [str(s.get("run", "")) for s in steps_of(wfs[wf]["jobs"][job]) if "/tmp/apt_get.sh" in str(s.get("run", ""))]
            self.assertEqual(len(apt), 1, f"{wf} {job}")
            self.assertIn("/tmp/apt_get.sh --upgrade", apt[0], f"{wf} {job}")
        dist = steps_of(wfs["ci.yml"]["jobs"]["dist"])
        lg = [s for s in dist if "lgpl_sources.sh --check" in str(s.get("run", ""))]
        self.assertEqual(len(lg), 1)
        self.assertIn("tools/appimage_libs.sh", lg[0]["run"])
        self.assertEqual(lg[0].get("if"), "matrix.name == 'linux'")
        built = [k for k, s in enumerate(dist) if "collect_dist.sh" in str(s.get("run", ""))]
        self.assertTrue(built and built[0] < dist.index(lg[0]), "AppImage を組んで集めた後")
        # 実行部（type2-runtime）のハッシュは組んだ AppImage から（tauri のキャッシュに無い。P-9 の段1設計 決め41）。CI の dist も毎回
        self.assertIn("tools/appimage_runtime_hash.sh --appimage dist/*.AppImage", lg[0]["run"])
        for wf in ("release.yml", "preview.yml"):
            runs = "\n".join(str(s.get("run", "")) for s in steps_of(wfs[wf]["jobs"]["build"]))
            self.assertIn('tools/appimage_runtime_hash.sh --appimage "dist/$V"/*.AppImage >', runs, wf)

    def test_appimage_starts_on_ubuntu_2404(self):
        # 決め88：T-L5-03 の 24.04。dist の Linux の AppImage を ubuntu-24.04 の runner で FUSE で付けて起こし、画面の読み終わりの
        # 記録を待つ（容器の WebKitWebDriver と同梱の WebKitGTK の版が違うので WebDriver を使わない）
        jobs = workflows()["ci.yml"]["jobs"]
        job = jobs["appimage-2404"]
        self.assertEqual(job.get("runs-on"), "ubuntu-24.04")
        self.assertEqual(job.get("needs"), "dist")
        # dist が赤でも走るが、dist が飛ばされた時（包みが1つも無い）は飛ばす（P-10 の段1設計 決め106・決め110）
        self.assertEqual(job.get("if"), "${{ !cancelled() && needs.dist.result != 'skipped' }}")
        self.assertIsNone(job.get("container"))
        steps = steps_of(job)
        dl = [s for s in steps if str(s.get("uses", "")).startswith("actions/download-artifact@")]
        self.assertEqual(len(dl), 1)
        self.assertEqual(dl[0]["with"]["name"], "dist-linux-unsigned")
        runs = [str(s.get("run", "")) for s in steps]
        self.assertTrue(any(r.startswith("tools/appimage_smoke.sh ") for r in runs), runs)
        self.assertNotIn("APPIMAGE_EXTRACT_AND_RUN", "\n".join(runs))
        # 決め97：起こす前に、AppImage が同梱せず机に求める共有の部品（tools/appimage_host_libs.txt）のうち無い物を入れる
        # （b8e0cd79 の回で 24.04 の runner に libEGL.so.1 が無く本体が起きなかった）。入れてある包みは上げない
        apt = [k for k, r in enumerate(runs) if "tools/apt_get.sh" in r]
        smoke = [k for k, r in enumerate(runs) if r.startswith("tools/appimage_smoke.sh ")]
        self.assertEqual(len(apt), 1, runs)
        self.assertIn("tools/appimage_host_libs.txt", runs[apt[0]])
        self.assertIn("--no-upgrade", runs[apt[0]])
        self.assertLess(apt[0], smoke[0])
        self.assertIn("appimage-2404", jobs["check"]["needs"])
        # 決め106：dist の e2e が赤でも、組めた配布物を上げる（上げないと 24.04 の起動の確かめが包みの無い赤に巻き込まれる。
        # 383bbd3c の回）
        up = [s for s in steps_of(jobs["dist"]) if str(s.get("uses", "")).startswith("actions/upload-artifact@")]
        self.assertEqual(len(up), 1)
        self.assertEqual(up[0]["with"]["name"], "dist-${{ matrix.name }}-unsigned")
        self.assertEqual(up[0].get("if"), "${{ !cancelled() }}")

    def test_every_action_is_pinned_to_a_full_commit_with_a_version_note(self):
        """第11章 8.1「Actions の固定」：版の名前ではなくコミットの番号（完全な長さ）。横に版の注記。"""
        for name, wf in workflows().items():
            text = (WF / name).read_text(encoding="utf-8")
            for job_name, job in wf["jobs"].items():
                for st in steps_of(job):
                    uses = st.get("uses")
                    if not uses:
                        continue
                    self.assertRegex(uses, SHA_RE, f"{name}:{job_name}: {uses}")
                    line = next(l for l in text.splitlines() if uses in l)
                    self.assertRegex(line, r"#\s*(v\d|master|main)", f"{name}: 版の注記が無い: {line.strip()}")

    def test_top_level_permissions_are_read_only(self):
        for name, wf in workflows().items():
            self.assertEqual(wf.get("permissions"), {"contents": "read"}, name)

    def test_no_dangerous_triggers_or_expressions(self):
        """pull_request_target を使わない。run の中に信用できない入力（title・body 等）の式を入れない（Scorecard の Dangerous-Workflow）。"""
        bad = re.compile(r"\$\{\{\s*github\.event\.(issue|pull_request|comment|review|head_commit|commits)[^}]*\.(title|body|message|ref|label|name)")
        for name, wf in workflows().items():
            self.assertNotIn("pull_request_target", wf.get("on", wf.get(True, {})), name)
            for job in wf["jobs"].values():
                for st in steps_of(job):
                    run = st.get("run") or ""
                    self.assertIsNone(bad.search(run), f"{name}: {run[:60]}")

    def test_secrets_only_in_release_and_tuf_online_environments(self):
        """第11章 8.3：秘密は release の環境と tuf-online の環境だけ。GITHUB_TOKEN は除く。"""
        for name, wf in workflows().items():
            for job_name, job in wf["jobs"].items():
                text = yaml.safe_dump(job)
                uses_secret = re.search(r"secrets\.(?!GITHUB_TOKEN)", text)
                env = job.get("environment")
                env_name = env.get("name") if isinstance(env, dict) else env
                if uses_secret:
                    self.assertIn(env_name, ("release", "tuf-online"), f"{name}:{job_name} は環境の外で秘密を使う")

    def test_l4_and_l5_jobs_wait_for_the_test_job(self):
        # 試験の設計書 01 の「中断と再開」：test（L0〜L3）が赤の間は L4（e2e）・L5（dist、pixels の T-L5-06、
        # reproducible の T-L5-07）を回さない（P-10 の段1設計 決め105）
        jobs = workflows()["ci.yml"]["jobs"]
        for j in ("e2e", "dist", "pixels", "reproducible"):
            needs = jobs[j].get("needs")
            self.assertIn("test", [needs] if isinstance(needs, str) else (needs or []), j)

    def test_ci_has_the_aggregating_check_job_that_waits_for_everything(self):
        ci = workflows()["ci.yml"]
        jobs = ci["jobs"]
        self.assertIn("check", jobs, "ruleset の required status check の名前（tools/github_settings.sh）")
        needs = set(jobs["check"]["needs"])
        others = {j for j in jobs if j not in ("check", "reproducible", "pixels")}
        self.assertEqual(needs, others, "check は他の全部の job（reproducible・pixels は compare 経由）を待つ")
        self.assertEqual(jobs["check"].get("if"), "always()")
        # 第11章 8.1 の表の段
        for j in ("fmt", "lint", "deps", "test", "site", "i18n", "pdf", "build", "reproducible"):
            self.assertIn(j, jobs, j)
        self.assertEqual(ci["concurrency"]["cancel-in-progress"], True)

    def test_ci_runs_known_red_after_the_workspace_tests(self):
        ci = workflows()["ci.yml"]
        runs = "\n".join(st.get("run") or "" for st in steps_of(ci["jobs"]["test"]))
        self.assertIn("--workspace --no-fail-fast", runs)
        self.assertIn("tools/known_red.py", runs)
        self.assertIn("refbuild -- check", "\n".join(st.get("run") or "" for st in steps_of(ci["jobs"]["site"])))

    def test_linux_builds_in_the_ubuntu_22_04_container(self):
        """第11章 8.2：Linux は Ubuntu 22.04 の環境でビルドする。"""
        for name in ("ci.yml", "release.yml"):
            wf = workflows()[name]
            build = wf["jobs"]["build"]
            self.assertIn("ubuntu:22.04", str(build.get("container")), name)
        self.assertEqual(workflows()["ci.yml"]["jobs"]["reproducible"]["container"], "ubuntu:22.04")

    def test_release_runs_on_version_tags_with_the_release_environment_and_attestations(self):
        rel = workflows()["release.yml"]
        on = rel.get("on", rel.get(True))
        # プレビュー版のタグ（下書きの prerelease を公開した時にできる）では正式版の流れを起こさない（P-10 の段1設計 決め73）
        self.assertEqual(on["push"]["tags"], ["v*", "!v*-preview.*"])
        build = rel["jobs"]["build"]
        self.assertEqual(build["environment"], "release")
        self.assertEqual(build["permissions"].get("attestations"), "write")
        uses = [st.get("uses", "") for st in steps_of(build)]
        self.assertTrue(any(u.startswith("actions/attest-build-provenance@") for u in uses))
        self.assertTrue(any(u.startswith("azure/login@") for u in uses), "Windows の Artifact Signing は OIDC")
        self.assertTrue(any(u.startswith("apple-actions/import-codesign-certs@") for u in uses))
        runs = "\n".join(st.get("run") or "" for st in steps_of(build))
        self.assertIn("cargo_auditable_runner.sh", runs)
        self.assertIn("Microsoft.ArtifactSigning.Client", runs)
        self.assertIn("check_dist_size.sh", runs)
        self.assertIn("lgpl_sources.sh", runs)
        self.assertIn("cargo cyclonedx", runs)
        self.assertIn("build_licenses.py", runs)
        draft = rel["jobs"]["draft"]
        gh = next(st for st in steps_of(draft) if st.get("uses", "").startswith("softprops/action-gh-release@"))
        self.assertTrue(gh["with"]["draft"])

    def test_pages_checks_the_tuf_role_expiry_after_deploy(self):
        """第9章 4.3・第1章 18.1：役割の期限を deploy の後に見る（落ちても timestamp の公開は済んでいる）。P-10 の決め74。"""
        pg = workflows()["pages.yml"]
        job = pg["jobs"]["expiry"]
        self.assertEqual(job["needs"], "deploy")
        runs = "\n".join(str(st.get("run", "")) for st in steps_of(job))
        self.assertIn("python3 tools/tuf_expiry.py --tuf site/tuf --days 30", runs)
        self.assertTrue((ROOT / "tools" / "tuf_expiry.py").is_file())

    def test_pages_separates_tuf_online_from_the_pages_environment(self):
        pg = workflows()["pages.yml"]
        self.assertEqual(pg["jobs"]["tuf"]["environment"], "tuf-online")
        # online の鍵の環境に入るのは主の枝だけ（手の起動でほかの枝を選んでも走らない。第11章 8.3。P-10 の段1設計 決め113）
        self.assertEqual(pg["jobs"]["tuf"].get("if"), "github.ref == 'refs/heads/main'")
        self.assertEqual(pg["jobs"]["deploy"]["environment"]["name"], "github-pages")
        self.assertEqual(pg["jobs"]["deploy"]["needs"], "tuf")
        on = pg.get("on", pg.get(True))
        self.assertIn("schedule", on, "3日ごと（timestamp の期限 7 日の半分）")
        self.assertIn("*/3", on["schedule"][0]["cron"])
        # 頁の包みに隠しファイル（RFC 9116 の .well-known/security.txt）を入れる（決め66。v4 は dotfile を外す）
        up = next(s for s in steps_of(pg["jobs"]["tuf"]) if str(s.get("uses", "")).startswith("actions/upload-pages-artifact@"))
        self.assertIs(up["with"].get("include-hidden-files"), True)
        self.assertTrue((ROOT / "site/.well-known/security.txt").is_file())
        # online の鍵のファイルは環境の秘密から渡す（P-10 の段1設計 決め64、P-12 の決め13）
        st = next(s for s in steps_of(pg["jobs"]["tuf"]) if "tuf_online.sh" in str(s.get("run", "")))
        self.assertEqual(st["env"].get("NRSD_ONLINE_KEY_B64"), "${{ secrets.NRSD_ONLINE_KEY_B64 }}")

    def test_scorecard_publishes_and_writes_the_site_source(self):
        sc = workflows()["scorecard.yml"]
        st = next(s for s in steps_of(sc["jobs"]["scorecard"]) if s.get("uses", "").startswith("ossf/scorecard-action@"))
        self.assertTrue(st["with"]["publish_results"])
        runs = "\n".join(s.get("run") or "" for s in steps_of(sc["jobs"]["publish"]))
        self.assertIn("scorecard_fetch.py", runs)
        self.assertIn("refbuild -- build", runs)

    def test_workflow_cargo_run_picks_one_binary(self):
        """workflow の `cargo run` は動かす実行物を決められる（P-10 の段1設計 決め20）：`--bin` が無ければ、`-p` の crate の
        実行物が1つか `default_run` がある。実行物は Cargo 自身の答え（`src/bin/*.rs` の自動の拾いを含む）で数える。"""
        out = subprocess.run(
            ["cargo", "metadata", "--no-deps", "--offline", "--format-version", "1"],
            cwd=ROOT / "dev" / "src", check=True, capture_output=True, text=True,
        ).stdout
        pkgs = {p["name"]: p for p in json.loads(out)["packages"]}
        bad = []
        for wf in sorted(WF.glob("*.yml")):
            for n, line in enumerate(wf.read_text(encoding="utf-8").splitlines(), 1):
                if "cargo run" not in line or "--bin" in line:
                    continue
                m = re.search(r"(?:-p|--package)\s+([\w-]+)", line)
                if not m:
                    bad.append(f"{wf.name}:{n} 名指しが無い")
                    continue
                p = pkgs.get(m.group(1))
                bins = [t["name"] for t in p["targets"] if "bin" in t["kind"]] if p else []
                if p is None or (len(bins) > 1 and not p.get("default_run")):
                    bad.append(f"{wf.name}:{n} {m.group(1)} {bins}")
        self.assertEqual(bad, [])

    # 第11章 7.1 と「版を固定し、上げる時に試す」（P-10 の段1設計 決め21）
    PINNED_TOOLS = {"tauri-cli": "2.11.5", "tauri-driver": "2.0.6", "cargo-about": "0.9.2",
                    "cargo-auditable": "0.7.8", "cargo-cyclonedx": "0.5.10"}

    def test_cargo_install_tools_are_pinned(self):
        """workflow と README の自分で組む手順の `cargo install` は、`--path` の物を除き、全部の道具を `<名>@<X.Y.Z>` で
        入れ、同じ道具はどこでも同じ版（P-10 の段1設計 決め21、段2設計 PE7）。"""
        seen, bad = {}, []
        for f in sorted(WF.glob("*.yml")) + [ROOT / "README.md"]:
            for n, line in enumerate(f.read_text(encoding="utf-8").splitlines(), 1):
                for m in re.finditer(r"cargo install\s+([^&;`|]*)", line):
                    args = m.group(1).split()
                    if "--path" in args:
                        continue
                    if "--version" in args:
                        bad.append(f"{f.name}:{n} --version")
                    # `--features <値>` の値は道具の名でない（cargo-about の cli。P-10 の段1設計 決め30）
                    values = {args[k + 1] for k, a in enumerate(args[:-1]) if a in ("--features", "-F")}
                    for w in (a for a in args if not a.startswith("-") and a not in values):
                        mm = re.fullmatch(r"([\w-]+)@(\d+\.\d+\.\d+)", w)
                        if mm is None:
                            bad.append(f"{f.name}:{n} {w}")
                        else:
                            seen.setdefault(mm.group(1), set()).add(mm.group(2))
        self.assertEqual(bad, [])
        self.assertEqual({k: sorted(v) for k, v in seen.items()}, {k: [v] for k, v in self.PINNED_TOOLS.items()})


class DenyAndDependabot(unittest.TestCase):
    def test_deny_allow_list_equals_chapter_11_5_1_and_about_toml(self):
        deny = tomllib.loads((ROOT / "deny.toml").read_text(encoding="utf-8"))
        about = tomllib.loads((ROOT / "dev" / "about.toml").read_text(encoding="utf-8"))
        # 第11章 5.1 の2行（2026-10-12 に2行目を足した）
        expected = {"MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "Unicode-3.0", "IJG", "OFL-1.1",
                    "BSL-1.0", "NCSA", "bzip2-1.0.6", "MIT-0", "Unlicense", "CC0-1.0", "CDLA-Permissive-2.0",
                    "Apache-2.0 WITH LLVM-exception"}
        self.assertEqual(set(deny["licenses"]["allow"]), expected)
        self.assertEqual(set(about["accepted"]), expected)
        self.assertEqual(deny["sources"]["allow-registry"], ["https://github.com/rust-lang/crates.io-index"])
        self.assertEqual(deny["sources"]["unknown-git"], "deny")
        self.assertEqual(deny["advisories"]["yanked"], "deny")

    def test_every_pip_install_pins_its_packages(self):
        # 第11章 4（依存の固定。P-10 の段1設計 決め100）：workflow の pip は包みごとに == で版を置く（pyyaml が版なしで、取る日の
        # 最新を入れていた）
        import shlex

        loose = []
        for name, wf in workflows().items():
            for job_name, job in wf.get("jobs", {}).items():
                for st in job.get("steps", []):
                    for line in str(st.get("run", "")).splitlines():
                        if "pip install" not in line:
                            continue
                        args = shlex.split(line.split("pip install", 1)[1].split("&&")[0])
                        for a in args:
                            if not a.startswith("-") and "==" not in a:
                                loose.append(f"{name} {job_name}: {a}")
        self.assertEqual(loose, [])

    def test_operator_shell_is_built_in_ci(self):
        # P-10 の段1設計 決め102：運営の殻（workspace の外。自分の Cargo.lock）は CI で一度も組まれず、core の口が変わって組めなく
        # なっても気づけなかった。shell の job（22.04 の容器。WebKit の開発の包み）が運営の画面を組んでから --locked で確かめる
        runs = "\n".join(str(s.get("run", "")) for s in steps_of(workflows()["ci.yml"]["jobs"]["shell"]))
        self.assertIn("npm --prefix ui run build:operator", runs)
        self.assertIn("cargo check --locked --manifest-path dev/src/app-operator-tauri/Cargo.toml", runs)
        self.assertLess(runs.index("build:operator"), runs.index("app-operator-tauri/Cargo.toml"))

    def test_cargo_locks_must_match_their_manifests(self):
        # 第9章 3.2「Cargo.lock の固定」（P-10 の段1設計 決め99）：CI の組み立ては --locked を付けないので、lock が manifest と
        # 合わないと黙って選び直す（運営の殻の lock は依りの欠けのまま CI を通っていた）。lint の job が3つの lock を --locked で見る
        runs = [str(s.get("run", "")) for s in steps_of(workflows()["ci.yml"]["jobs"]["lint"])]
        clippy = [r for r in runs if "cargo clippy" in r]
        self.assertEqual(len(clippy), 1)
        self.assertIn("--locked", clippy[0])
        self.assertIn("--manifest-path dev/src/Cargo.toml", clippy[0])
        meta = "\n".join(r for r in runs if "cargo metadata" in r)
        self.assertIn("--locked", meta)
        for m in ("dev/src/app-tauri/Cargo.toml", "dev/src/app-operator-tauri/Cargo.toml"):
            self.assertIn(m, meta)

    def test_vendored_crates_are_checked_against_crates_io_and_rustsec(self):
        # core-common の段1設計 決め57：手で直して置く外の部品は source を持たず、cargo-deny が勧告を照らさない。deps の job が
        # .crate を取り直して記録の出どころを、RustSec の勧告を見る（前の段が落ちても流す）
        steps = steps_of(workflows()["ci.yml"]["jobs"]["deps"])
        got = [s for s in steps if "tools/check_vendored.py" in str(s.get("run", ""))]
        self.assertEqual(len(got), 1)
        self.assertIn("--fetch", got[0]["run"])
        self.assertIn("--advisories", got[0]["run"])
        self.assertEqual(got[0].get("if"), "${{ !cancelled() }}")
        self.assertEqual(got[0].get("env", {}).get("GITHUB_TOKEN"), "${{ secrets.GITHUB_TOKEN }}")

    def test_dependabot_covers_cargo_npm_and_actions_monthly(self):
        # 第11章 5.4：Git にある lockfile を全部、月1回で見る（配る実行物の殻は別の workspace。P-10 の段1設計 決め67）。
        # 手で直して置く外の部品（dev/vendor/vendored.toml）の中の lockfile は上流の物で、見ない
        d = yaml.safe_load((ROOT / ".github" / "dependabot.yml").read_text(encoding="utf-8"))
        eco = {(u["package-ecosystem"], u["directory"]) for u in d["updates"]}
        locks = subprocess.run(["git", "ls-files", "-z", "*Cargo.lock", "*package-lock.json"], cwd=ROOT, capture_output=True, text=True, check=True).stdout.split("\0")
        vendored = [c["path"] + "/" for c in tomllib.loads((ROOT / "dev" / "vendor" / "vendored.toml").read_text(encoding="utf-8"))["crate"]]
        locks = [p for p in locks if not any(p.startswith(v) for v in vendored)]
        want = {("cargo" if p.endswith("Cargo.lock") else "npm", "/" + str(Path(p).parent)) for p in locks if p}
        want.add(("github-actions", "/"))
        self.assertEqual(eco, want)
        self.assertTrue(all(u["schedule"]["interval"] == "monthly" for u in d["updates"]))


class ChangelogAndVersion(unittest.TestCase):
    def test_changelog_follows_keep_a_changelog_with_three_languages(self):
        t = (ROOT / "CHANGELOG.md").read_text(encoding="utf-8")
        self.assertIn("## [Unreleased]", t)
        for h in ("### Added / 追加 / 新增", "### Changed / 変更 / 变更", "### Fixed / 修正 / 修复", "### Security / 安全 / 安全"):
            self.assertIn(h, t)

    def test_release_version_checks_tag_conf_and_changelog(self):
        rv = load("release_version")
        conf = json.dumps({"version": "2026.11.1"})
        log = "# x\n\n## [Unreleased]\n\n## [2026.11.1] - 2026-11-03\n\n### Added\n- a\n\n## [2026.10.2] - 2026-10-20\n"
        v, problems = rv.check("v2026.11.1", conf, log)
        self.assertEqual((v, problems), ("2026.11.1", []))
        self.assertEqual(rv.section("2026.11.1", log), "### Added\n- a\n")
        self.assertTrue(rv.check("v2026.11.2", conf, log)[1])
        self.assertTrue(rv.check("v2026.09.1", json.dumps({"version": "2026.09.1"}), log)[1], "月に 0 を付けない")
        self.assertEqual(rv.check("v2026.11.1-preview.2", json.dumps({"version": "2026.11.1-preview.2"}), log + "\n## [2026.11.1-preview.2] - 2026-10-30\n")[1], [])

    def test_release_version_checks_the_conformance_report(self):
        # 正式版は適合報告（OpenACR の2つ）に未評価の印が無く、product.version がタグの版と同じ時だけ（P-6 の段1設計 決め24）。
        # release の Python に PyYAML は無いので字句で読む。2つの書き方（ブロックの level の行と流れの {level: …}）
        rv = load("release_version")
        final = (
            "# level: の字が注の中にあっても数えない\nproduct:\n  name: c2pa4cosplayer\n  version: \"2026.11.1\"\n"
            "version: 2\nchapters:\n  success_criteria_level_a:\n    criteria:\n"
            "      - num: 1.1.1\n        components:\n          - name: software\n            adherence:\n"
            "              level: supports\n              notes: \"x\"\n"
            "      - num: 1.2.1\n        components:\n          - name: software\n"
            "            adherence: {level: not-applicable, notes: \"No audio.\"}\n"
        )
        self.assertEqual(rv.check_report("2026.11.1", {"a.yaml": final}), [])
        draft = final.replace("level: supports", "level: not-evaluated")
        self.assertTrue(any("未評価" in p for p in rv.check_report("2026.11.1", {"a.yaml": draft})))
        self.assertTrue(any("product.version" in p for p in rv.check_report("2026.11.2", {"a.yaml": final})))
        broken = final.replace("            adherence: {level: not-applicable", "            adherence: {lvl: not-applicable")
        self.assertTrue(any("読めない" in p for p in rv.check_report("2026.11.1", {"a.yaml": broken})))
        # プレビュー版は受け入れの試験の前なので見ない
        self.assertEqual(rv.check_report("2026.11.1-preview.2", {"a.yaml": draft}), [])
        # 今の原稿は受け入れの試験の前の下書きなので、正式版の門で止まる
        texts = {n: (ROOT / "site/src" / n).read_text(encoding="utf-8") for n in ("openacr.yaml", "openacr-wcag22.yaml")}
        self.assertTrue(any("未評価" in p for p in rv.check_report("2026.11.1", texts)))

    def test_release_version_refuses_designed_reds(self):
        # 正式版は設計どおりの赤（NRSD が置く物）が一覧に残る間は出さない（P-12 の段1設計 決め28）。プレビューは見ない
        rv = load("release_version")
        listed = "# 注\n\nrepo-check::tests::x  # 理由\n"
        self.assertTrue(rv.check_known_red("2026.11.1", listed))
        self.assertEqual(rv.check_known_red("2026.11.1", "# 注だけ\n\n"), [])
        self.assertEqual(rv.check_known_red("2026.11.1-preview.2", listed), [])
        now = (ROOT / "tools" / "known_red.txt").read_text(encoding="utf-8")
        self.assertTrue(any("設計どおりの赤" in p for p in rv.check_known_red("2026.11.1", now)))

    def test_release_version_checks_the_metainfo(self):
        # 正式版は Flatpak の metainfo の一番上の release がその版で、日が CHANGELOG と同じ、0.1.0 の仮の行が無く、
        # screenshot の URL の版もその版（P-12 の段1設計 決め29、P-9 の決め38）。プレビューは Flathub に出さないので見ない
        rv = load("release_version")
        log = "## [Unreleased]\n\n## [2026.11.1] - 2026-11-03\n\n### Added\n- a\n"
        base = "https://raw.githubusercontent.com/o/c2pa4cosplayer"

        def meta(top="2026.11.1", date="2026-11-03", shot="v2026.11.1", old=""):
            return (
                '<component type="desktop-application"><screenshots><screenshot type="default">'
                f"<image>{base}/{shot}/dev/flatpak/screenshots/1.png</image><caption>A</caption></screenshot>"
                f'</screenshots><releases><release version="{top}" date="{date}"><description><p>x</p></description>'
                f"</release>{old}</releases></component>"
            )

        self.assertEqual(rv.check_metainfo("2026.11.1", meta(), log), [])
        placeholder = '<release version="0.1.0" date="2026-10-10"/>'
        self.assertTrue(any("0.1.0" in p for p in rv.check_metainfo("2026.11.1", meta(old=placeholder), log)))
        self.assertTrue(rv.check_metainfo("2026.11.1", meta(top="2026.10.2"), log))
        self.assertTrue(any("日" in p for p in rv.check_metainfo("2026.11.1", meta(date="2026-11-04"), log)))
        self.assertTrue(any("screenshot" in p for p in rv.check_metainfo("2026.11.1", meta(shot="v2026.10.2"), log)))
        self.assertEqual(rv.check_metainfo("2026.11.1-preview.2", meta(old=placeholder), log), [])
        # 今の metainfo（0.1.0 の仮の行だけ）は正式版の門で止まる
        now = (ROOT / rv.METAINFO).read_text(encoding="utf-8")
        self.assertTrue(rv.check_metainfo("2026.11.1", now, log))


class I18nTools(unittest.TestCase):
    def test_xliff_roundtrip_is_exact_for_all_languages(self):
        x = load("xliff")
        self.assertEqual(x.roundtrip(), [])
        src = {"a.b": "こんにちは {name}", "n": 1}
        trg = {"a.b": "Hello {name}"}
        lang, back = x.import_xliff(x.export_xliff("en", src, trg))
        self.assertEqual((lang, back), ("en", {"a.b": "Hello {name}"}))

    def test_i18n_crosscheck_refuses_typed_arguments(self):
        # P-10 の段1設計 決め87：比べの値は1組だけで、複数形・select・日付の枝を通らない。型つきの差し込みを使う core.* があれば止める
        cc = load("i18n_crosscheck")
        sample = {"ja": {"core.a.n": "{n, plural, one {# 件} other {# 件}}", "core.a.b": "{name} です", "g01.x": "{n, plural, other {#}}"}}
        self.assertEqual(cc.typed_arguments(sample), ["ja core.a.n plural"])
        files = {l: json.loads((ROOT / "i18n" / f"{l}.json").read_text(encoding="utf-8")) for l in ("ja", "zh", "en")}
        self.assertEqual(cc.typed_arguments(files), [])

    def test_plain_language_passes_on_the_current_wording(self):
        pl = load("plain_language")
        self.assertEqual(pl.check(), [])
        self.assertEqual(pl.length("one two three", "en"), 3)
        self.assertEqual(pl.length("あいう。", "ja"), 4)
        # 略語の拾い方（ui の段1設計 決め201）：独り立ちの大文字2字以上の語。sRGB の中の RGB、差し込みの名、誤りの番号、
        # 略語でない物（許可範囲の記号 P1 等）は拾わない
        self.assertEqual(pl.abbreviations_in("sRGB と Adobe RGB、{URL} と TSA-003、P1 と ABC"), {"RGB", "ABC"})

    def test_known_red_parses_cargo_output(self):
        kr = load("known_red")
        log = "     Running unittests src/lib.rs (target/debug/deps/repo_check-1234abcd)\ntest tests::x ... FAILED\ntest tests::y ... ok\n"
        self.assertEqual(kr.failures(log), {"repo-check::tests::x"})
        for line in kr.known():
            self.assertRegex(line, r"^([a-z-]+::[a-z_:]+|unittest::[\w.]+|e2e::[\w.-]+\.e2e\.ts|vitest::\S+ > .+)$", line)

    def test_known_red_parses_unittest_wdio_and_vitest_records(self):
        # 第11章 8.1「設計どおりの赤」：3種の記録を1つの読み手で
        kr = load("known_red")
        log = (
            "test_t_l5_05_signatures_present (tools.tests.test_dist.RealArtifacts.test_t_l5_05_signatures_present) ... FAIL\n"
            "test_ok (tools.tests.test_dist.RealArtifacts.test_ok) ... ok\n"
            "test_e (tools.tests.test_x.T.test_e) ... ERROR\n"
            "[0-2] FAILED in undefined - file:///home/x/ui/e2e/specs/03_export.e2e.ts\n"
            "[0-3] PASSED in undefined - file:///home/x/ui/e2e/specs/04_register.e2e.ts\n"
            "\x1b[31m FAIL \x1b[39m tests/axe.test.ts > axe-core on every screen (jsdom) > G21 has no axe violations\n"
        )
        self.assertEqual(
            kr.failures(log),
            {
                "unittest::tools.tests.test_dist.RealArtifacts.test_t_l5_05_signatures_present",
                "unittest::tools.tests.test_x.T.test_e",
                "e2e::03_export.e2e.ts",
                "vitest::tests/axe.test.ts > axe-core on every screen (jsdom) > G21 has no axe violations",
            },
        )

    def test_known_red_lists_existing_tests_only(self):
        kr = load("known_red")
        for entry in kr.known():
            crate, test = entry.split("::", 1)
            if crate == "unittest":
                mod, _cls, fn = test.rsplit(".", 2)
                src = ROOT / (mod.replace(".", "/") + ".py")
                self.assertTrue(src.is_file() and f"def {fn}(" in src.read_text(encoding="utf-8"), f"{entry} は実在しない")
                continue
            if crate == "e2e":
                self.assertTrue((ROOT / "ui/e2e/specs" / test).is_file(), f"{entry} は実在しない")
                continue
            if crate == "vitest":
                self.assertTrue((ROOT / "ui" / test.split(" > ", 1)[0]).is_file(), f"{entry} は実在しない")
                continue
            fn = test.rsplit("::", 1)[-1]
            src_dir = ROOT / "dev" / "src" / crate if crate != "refbuild" else ROOT / "tools" / "refbuild"
            found = any(f"fn {fn}(" in p.read_text(encoding="utf-8") for p in src_dir.rglob("*.rs"))
            self.assertTrue(found, f"{entry} は実在しない")

    def test_scorecard_fetch_shrinks_to_the_fields_the_page_uses(self):
        sf = load("scorecard_fetch")
        doc = {"date": "2026-10-10", "score": 7.5, "scorecard": {"version": "v5"}, "checks": [{"name": "Pinned-Dependencies", "score": 10, "reason": "all pinned", "details": ["x"]}]}
        out = sf.shrink(doc)
        self.assertEqual(out["checks"], [{"name": "Pinned-Dependencies", "score": 10, "reason": "all pinned"}])
        self.assertEqual(out["score"], 7.5)


class Scripts(unittest.TestCase):
    def test_shell_tools_pass_bash_syntax_check(self):
        for name in ("appimage_libs.sh", "lgpl_sources.sh", "reproducible_compare.sh", "verapdf_check.sh", "check_macos_minos.sh", "cargo_auditable_runner.sh", "fetch_onnxruntime.sh", "collect_dist.sh"):
            r = subprocess.run(["bash", "-n", str(ROOT / "tools" / name)], capture_output=True, text=True)
            self.assertEqual(r.returncode, 0, f"{name}: {r.stderr}")

    def test_reproducible_compare_detects_difference(self):
        with tempfile.TemporaryDirectory() as d:
            a, b = Path(d) / "a.bin", Path(d) / "b.bin"
            a.write_bytes(b"same")
            b.write_bytes(b"same")
            self.assertEqual(subprocess.run([str(ROOT / "tools" / "reproducible_compare.sh"), str(a), str(b)], capture_output=True).returncode, 0)
            b.write_bytes(b"diff")
            self.assertEqual(subprocess.run([str(ROOT / "tools" / "reproducible_compare.sh"), str(a), str(b)], capture_output=True).returncode, 1)

    def test_release_records_the_build_environment(self):
        # 第9章 3.2「ビルドの環境を記録」（P-9 の段1設計 決め43）：release の build が OS ごとに build-env-<OS>.txt を書き、
        # draft の SHA256SUMS（*.txt）とリリースの添え物に入る
        rel = workflows()["release.yml"]
        runs = "\n".join(str(s.get("run", "")) for s in steps_of(rel["jobs"]["build"]))
        self.assertIn('tools/build_env.sh > "dist/${{ needs.version.outputs.version }}/build-env-${{ matrix.name }}.txt"', runs)
        sums = "\n".join(str(s.get("run", "")) for s in steps_of(rel["jobs"]["draft"]))
        self.assertIn("*.txt", sums)

    def test_windows_signing_tools_are_pinned_by_version_and_sha512(self):
        # P-10 の段1設計 決め101：SignTool と Artifact Signing の dlib は、release（署名の資格のある job）と preview で、
        # nuget.org の包みを版で取り、SHA-512（nuget.org の目録の packageHash と同じ値）を確かめてから展開する。latest の nuget.exe と
        # 版なしの install は使わない
        pins = {}
        for wf in ("release.yml", "preview.yml"):
            step = next(s for s in steps_of(workflows()[wf]["jobs"]["build"]) if s.get("name") == "SignTool と Artifact Signing の dlib")
            # 注の行（PowerShell の #）を除いた式だけを見る
            run = "\n".join(line for line in str(step["run"]).splitlines() if not line.strip().startswith("#"))
            self.assertNotIn("nuget.exe", run, wf)
            self.assertNotIn("/latest/", run, wf)
            self.assertIn("https://api.nuget.org/v3-flatcontainer/", run, wf)
            self.assertIn("Get-FileHash -Algorithm SHA512", run, wf)
            found = re.findall(r"Id = '([^']+)'; Version = '([0-9.]+)'; Sha512 = '([0-9a-f]{128})'", run)
            self.assertEqual({i for i, _, _ in found}, {"Microsoft.Windows.SDK.BuildTools", "Microsoft.ArtifactSigning.Client"}, wf)
            pins[wf] = sorted(found)
        self.assertEqual(pins["release.yml"], pins["preview.yml"])

    def test_sign_windows_script_follows_the_signtool_form(self):
        t = (ROOT / "tools" / "sign_windows.ps1").read_text(encoding="utf-8")
        for s in ("/fd SHA256", "/tr \"http://timestamp.acs.microsoft.com\"", "/td SHA256", "/dlib", "/dmdf"):
            self.assertIn(s, t)
        conf = json.loads((ROOT / "dev/src/app-tauri/tauri.windows.conf.json").read_text(encoding="utf-8"))
        self.assertIn("sign_windows.ps1 %1", conf["bundle"]["windows"]["signCommand"])


def run_known_red(kr, text, github=False):
    """known_red.main を記録1本で流し、(終了コード, 出力) を返す。GitHub Actions の中かを環境変数で選ぶ。"""
    saved = os.environ.get("GITHUB_ACTIONS")
    if github:
        os.environ["GITHUB_ACTIONS"] = "true"
    else:
        os.environ.pop("GITHUB_ACTIONS", None)
    out = io.StringIO()
    try:
        with tempfile.TemporaryDirectory() as d:
            p = Path(d) / "test.log"
            p.write_text(text, encoding="utf-8")
            with contextlib.redirect_stdout(out):
                code = kr.main([str(p)])
    finally:
        if saved is None:
            os.environ.pop("GITHUB_ACTIONS", None)
        else:
            os.environ["GITHUB_ACTIONS"] = saved
    return code, out.getvalue()


def make_elf(sections, bits=64, little=True):
    """節の名 → 中身 から、節の表だけを持つ小さな ELF を組む（diff_elf_sections.py の試験の入力。決め43）。"""
    e = "<" if little else ">"
    names = b"\0" + b"".join(n.encode() + b"\0" for n in sections) + b".shstrtab\0"
    ehsize, shentsize = (64, 64) if bits == 64 else (52, 40)
    body, offsets = b"", []
    for data in sections.values():
        offsets.append(ehsize + len(body))
        body += data
    stroff = ehsize + len(body)
    body += names
    shoff = ehsize + len(body)
    shnum = len(sections) + 2
    ident = b"\x7fELF" + bytes([2 if bits == 64 else 1, 1 if little else 2, 1, 0]) + b"\0" * 8
    if bits == 64:
        head = ident + struct.pack(e + "HHIQQQIHHHHHH", 2, 62, 1, 0, 0, shoff, 0, ehsize, 0, 0, shentsize, shnum, shnum - 1)
        sh = lambda name, typ, off, size: struct.pack(e + "IIQQQQIIQQ", name, typ, 0, 0, off, size, 0, 0, 1, 0)
    else:
        head = ident + struct.pack(e + "HHIIIIIHHHHHH", 2, 3, 1, 0, 0, shoff, 0, ehsize, 0, 0, shentsize, shnum, shnum - 1)
        sh = lambda name, typ, off, size: struct.pack(e + "IIIIIIIIII", name, typ, 0, 0, off, size, 0, 0, 1, 0)
    table = b"\0" * shentsize
    pos = 1
    for (n, data), off in zip(sections.items(), offsets):
        table += sh(pos, 1, off, len(data))
        pos += len(n) + 1
    table += sh(pos, 3, stroff, len(names))
    return head + body + table


class FirstCiRun(unittest.TestCase):
    """初めての CI の赤（P-10 の段1設計 決め28〜33）。記録の見本は rustc 1.98.1 の cargo test --no-fail-fast の出力の形。"""

    # 見本の赤は tools/known_red.txt に在る項（NRSD が置く入れ方の画像）
    KNOWN = "repo-check::tests::readme_links_and_images_exist"
    KNOWN_ONLY = (
        "     Running unittests src/lib.rs (dev/src/target/debug/deps/repo_check-1234abcd)\n\nrunning 2 tests\n"
        "test tests::readme_links_and_images_exist ... FAILED\ntest tests::other ... ok\n\nfailures:\n\n"
        "---- tests::readme_links_and_images_exist stdout ----\n\n"
        "thread 'tests::readme_links_and_images_exist' (7) panicked at repo-check/src/tests.rs:1:1:\n"
        "error: an error line inside the captured output\n\n\nfailures:\n    tests::readme_links_and_images_exist\n\n"
        "test result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n\n"
        "error: test failed, to rerun pass `-p repo-check --lib`\nerror: 1 target failed:\n    `-p repo-check --lib`\n"
    )
    BUILD = (
        "error[E0308]: mismatched types\n --> tests/broken.rs:2:26\n  |\n2 | fn nope() { let x: u32 = \"s\"; }\n\n"
        "error: could not compile `kr-demo` (test \"broken\") due to 1 previous error\n"
    )
    CRASH = (
        "     Running tests/crash.rs (dev/src/target/debug/deps/crash-8bceccfb1aaab0b2)\n\nrunning 1 test\n"
        "error: test failed, to rerun pass `-p kr-demo --test crash`\n\nCaused by:\n"
        "  process didn't exit successfully: `/x/deps/crash-8bceccfb1aaab0b2` (signal: 6, SIGABRT: process abort signal)\n"
    )

    def test_text_files_check_out_with_lf_on_every_os(self):
        # 決め28：Windows の runner は core.autocrlf が真なので、.gitattributes で文字のファイルを LF で取り出す
        r = subprocess.run(["git", "ls-files", "--eol"], cwd=ROOT, capture_output=True, text=True, check=True)
        bad = []
        for line in r.stdout.splitlines():
            m = re.match(r"^i/(\S*)\s+w/(\S*)\s+attr/(.*?)\s*\t(.*)$", line)
            self.assertIsNotNone(m, line)
            index, attr, path = m.group(1), m.group(3).split(), m.group(4)
            ok = "-text" in attr if index == "crlf" else attr == ["text=auto", "eol=lf"]
            if not ok:
                bad.append(f"{path}: i/{index} attr/{' '.join(attr)}")
        self.assertEqual(bad[:5], [])

    def test_toml_readers_fall_back_to_tomli(self):
        # 決め29：Ubuntu 22.04 の容器の python3 は 3.10（tomllib が無い）。tomli（同じ API）で読む
        real = sys.modules["tomllib"]
        saved = {k: sys.modules.get(k) for k in ("tomllib", "tomli")}
        try:
            sys.modules["tomllib"] = None
            sys.modules["tomli"] = real
            self.assertIs(load("build_licenses").tomllib, real)
            spec = importlib.util.spec_from_file_location("test_dist_on_310", ROOT / "tools" / "tests" / "test_dist.py")
            td = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(td)
            self.assertIs(td.tomllib, real)
        finally:
            for k, v in saved.items():
                if v is None:
                    sys.modules.pop(k, None)
                else:
                    sys.modules[k] = v
        sh = (ROOT / "tools" / "fetch_onnxruntime.sh").read_text(encoding="utf-8")
        body = re.search(r"<<'EOF'[^\n]*\n(.*?)\nEOF\n", sh, re.S).group(1)
        pre = "import sys, tomllib as real\nsys.modules['tomllib'] = None\nsys.modules['tomli'] = real\n"
        r = subprocess.run([sys.executable, "-c", pre + body, "x86_64-unknown-linux-gnu"], cwd=ROOT, capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(len(r.stdout.split()), 5, r.stdout)

    def test_fetch_extracts_the_member_with_python(self):
        # 決め34：Git for Windows の bash に unzip が無い（注記「unzip -p … の終了コード 127」）。項の取り出しは Python で
        import tarfile
        import zipfile

        sh = (ROOT / "tools" / "fetch_onnxruntime.sh").read_text(encoding="utf-8")
        bodies = re.findall(r"<<'EOF'[^\n]*\n(.*?)\nEOF\n", sh, re.S)
        body = next((b for b in bodies if "zipfile" in b), None)
        self.assertIsNotNone(body, "項を取り出す Python が無い")
        self.assertNotRegex(sh, r"(?m)^\s*[^#\n]*\b(unzip|tar x)")
        data = b"\x7fELF fake runtime"
        with tempfile.TemporaryDirectory() as d:
            d = Path(d)
            with zipfile.ZipFile(d / "a.zip", "w") as z:
                z.writestr("pkg/lib/x.bin", data)
            src = d / "x.bin"
            src.write_bytes(data)
            with tarfile.open(d / "a.tgz", "w:gz") as t:
                t.add(src, arcname="pkg/lib/x.bin")
            for archive in ("a.zip", "a.tgz"):
                out = d / f"out-{archive}"
                r = subprocess.run([sys.executable, "-c", body, str(d / archive), "pkg/lib/x.bin", str(out)], capture_output=True, text=True)
                self.assertEqual(r.returncode, 0, r.stderr)
                self.assertEqual(out.read_bytes(), data, archive)
                r = subprocess.run([sys.executable, "-c", body, str(d / archive), "pkg/lib/none.bin", str(d / "none")], capture_output=True, text=True)
                self.assertNotEqual(r.returncode, 0, archive)

    def test_deps_job_checks_the_workspace_and_both_shells(self):
        # 決め35 (a)：配る実行物は workspace の外の殻から組むので、殻の依りの勧告も確かめる
        steps = steps_of(workflows()["ci.yml"]["jobs"]["deps"])
        paths = sorted(
            s["with"]["manifest-path"] for s in steps if str(s.get("uses", "")).startswith("EmbarkStudios/cargo-deny-action@")
        )
        self.assertEqual(paths, ["dev/src/Cargo.toml", "dev/src/app-operator-tauri/Cargo.toml", "dev/src/app-tauri/Cargo.toml"])

    def test_license_list_is_made_from_the_shell(self):
        # 決め35 (b)：同梱の許諾の一覧（DD-11-9）は配る実行物の依り（殻）から作る
        lines = [
            (f.name, n, line)
            for f in sorted(WF.glob("*.yml"))
            for n, line in enumerate(f.read_text(encoding="utf-8").splitlines(), 1)
            if "cargo about generate" in line
        ]
        self.assertGreater(len(lines), 0)
        for name, n, line in lines:
            self.assertIn("--manifest-path app-tauri/Cargo.toml", line, f"{name}:{n}")

    def test_every_workspace_crate_is_private_and_paths_may_be_wildcards(self):
        # 決め27 (d)：道の依り（版の無い path）は公開しない crate だけに許す（cargo-deny の allow-wildcard-paths）
        ws = tomllib.loads((ROOT / "dev/src/Cargo.toml").read_text(encoding="utf-8"))
        members = ws["workspace"]["members"]
        self.assertGreater(len(members), 0)
        for m in members:
            pkg = tomllib.loads((ROOT / "dev/src" / m / "Cargo.toml").read_text(encoding="utf-8"))["package"]
            self.assertIs(pkg.get("publish"), False, m)
        deny = tomllib.loads((ROOT / "deny.toml").read_text(encoding="utf-8"))
        self.assertIs(deny["bans"].get("allow-wildcard-paths"), True)

    def test_mpl_exceptions_are_the_same_in_deny_and_about(self):
        # 決め35 (e)：MPL-2.0 は名ごとに個別に許す（第11章 5.1）。cargo-deny と cargo-about で同じ組
        deny = tomllib.loads((ROOT / "deny.toml").read_text(encoding="utf-8"))
        about = tomllib.loads((ROOT / "dev" / "about.toml").read_text(encoding="utf-8"))
        in_deny = {e["crate"] for e in deny["licenses"]["exceptions"] if e.get("allow") == ["MPL-2.0"]}
        in_about = {k for k, v in about.items() if isinstance(v, dict) and v.get("accepted") == ["MPL-2.0"]}
        self.assertEqual(in_deny, {"cssparser", "cssparser-macros", "dtoa-short", "selectors", "option-ext"})
        self.assertEqual(in_about, in_deny)
        self.assertNotIn("MPL-2.0", deny["licenses"]["allow"])
        self.assertNotIn("MPL-2.0", about["accepted"])

    def test_deny_ignores_say_why_and_when_to_remove(self):
        # 決め27 (c)：無視は CVSS 7 未満か記載の無い、当たらない勧告だけ。理由と外す時を書く（第11章 5.3）
        deny = tomllib.loads((ROOT / "deny.toml").read_text(encoding="utf-8"))
        for entry in deny["advisories"].get("ignore", []):
            self.assertIsInstance(entry, dict, entry)
            self.assertRegex(entry.get("id", ""), r"^RUSTSEC-\d{4}-\d{4}$", entry)
            self.assertIn("外す", entry.get("reason", ""), entry)

    def test_action_pins_match_a_tag_commit_of_the_note(self):
        # 決め37：固定は注記の版の札の commit（注釈つきの札は剥いた先 `^{}`）。札の物の SHA や別の版は外れ
        cp = load("check_action_pins")
        ls = (
            "c3bbe7e4e3f7baeee1a3dd9aec0a3b2aded580fb\trefs/tags/v2.1.1\n"
            "3c6349835b2b7b196a839186cb8b78e02f7b5f25\trefs/tags/v2.1.1^{}\n"
            "bf6969bd3a28ab1842040f7b8c52369e73543eba\trefs/tags/v2.1.5\n"
            "bb119f768ea239e765aeaef5769558d4f21213aa\trefs/tags/v2.1.5^{}\n"
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\trefs/tags/v3\n"
        )
        self.assertTrue(cp.matches("3c6349835b2b7b196a839186cb8b78e02f7b5f25", "v2.1.1", ls))
        self.assertTrue(cp.matches("3c6349835b2b7b196a839186cb8b78e02f7b5f25", "v2", ls))
        self.assertFalse(cp.matches("c3bbe7e4e3f7baeee1a3dd9aec0a3b2aded580fb", "v2.1.1", ls))
        self.assertFalse(cp.matches("bb119f768ea239e765aeaef5769558d4f21213aa", "v2.1.1", ls))
        self.assertTrue(cp.matches("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "v3", ls))
        self.assertFalse(cp.matches("3c6349835b2b7b196a839186cb8b78e02f7b5f25", "v21", ls))

    def test_action_runtimes_are_node24_or_newer_including_composite_steps(self):
        # 決め92：固定の action が古い Node（24 未満）で走らない事（runner は Node 20 の action を Node 24 で無理に走らせて警告を
        # 出す）。composite は中の段も1段まで見る。action.yml が無ければ action.yaml。読めなければ外れ
        cp = load("check_action_pins")
        raw = "https://raw.githubusercontent.com/"
        files = {
            raw + "o/new/aaa/action.yml": "runs:\n  using: 'node24'\n",
            raw + "o/old/bbb/action.yml": "runs:\n  using: node20\n",
            raw + "o/comp/ccc/action.yml": "runs:\n  using: composite\n  steps:\n    - uses: o/old@bbb # v1\n    - uses: o/new/sub@ddd\n",
            raw + "o/new/ddd/sub/action.yaml": 'runs:\n  using: "node24"\n',
            raw + "o/dock/eee/action.yml": "runs:\n  using: docker\n  image: x\n",
        }
        fetch = files.get
        self.assertEqual(cp.old_node("o/new", "aaa", fetch), [])
        self.assertEqual(cp.old_node("o/old", "bbb", fetch), ["o/old@bbb (node20)"])
        self.assertEqual(cp.old_node("o/comp", "ccc", fetch), ["o/old@bbb (node20)"])
        self.assertEqual(cp.old_node("o/dock", "eee", fetch), [])
        self.assertEqual(cp.old_node("o/gone", "fff", fetch), ["o/gone@fff (action.yml not found)"])

    def test_action_pins_read_action_yml_with_retries_and_take_404_as_missing(self):
        # 決め115 (a)：action.yml の読みは網の一時の答え（429・5xx）を3度まで試し、試した後も読めなければ「読めない」。
        # 404 は試し直さず無い物（action.yaml を読みに行く）
        import urllib.error

        cp = load("check_action_pins")
        calls = []

        def answers(code):
            def urlopen(req, timeout):
                calls.append(req.full_url)
                raise urllib.error.HTTPError(req.full_url, code, "x", None, None)

            return urlopen

        url = "https://raw.githubusercontent.com/o/a/" + "a" * 40 + "/action.yml"
        with mock.patch("urllib.request.urlopen", answers(404)), mock.patch("time.sleep", lambda s: None):
            self.assertIsNone(cp.fetch_text(url))
        self.assertEqual(len(calls), 1)
        calls.clear()
        with mock.patch("urllib.request.urlopen", answers(503)), mock.patch("time.sleep", lambda s: None):
            with self.assertRaises(cp.Unreadable) as cm:
                cp.fetch_text(url)
        self.assertEqual(len(calls), 3)
        self.assertIn("HTTP 503", str(cm.exception))
        self.assertIn(url, str(cm.exception))

    def test_action_pins_stop_and_annotate_when_a_read_fails(self):
        # 決め115 (b)(c)：git の読みは3度まで試し、試した後も読めなければその場で止めて「COULD NOT READ」と訳を出し、
        # CI では注記を1つ出して1（読めないのに「札の commit でない」と出さない。先の repo を読まない）
        cp = load("check_action_pins")
        found = [
            ("ci.yml", 1, "o/a", "a" * 40, "v1", "uses: o/a@" + "a" * 40 + " # v1"),
            ("ci.yml", 2, "o/b", "b" * 40, "v1", "uses: o/b@" + "b" * 40 + " # v1"),
        ]
        calls = []

        def run(args, **kw):
            calls.append(args)
            return subprocess.CompletedProcess(args, 128, "", "fatal: unable to access 'https://github.com/o/a/': Could not resolve host: github.com\n")

        out = io.StringIO()
        with (
            mock.patch.object(cp, "pins", lambda: found),
            mock.patch("subprocess.run", run),
            mock.patch("time.sleep", lambda s: None),
            mock.patch.dict(os.environ, {"GITHUB_ACTIONS": "true"}),
            contextlib.redirect_stdout(out),
        ):
            code = cp.main()
        text = out.getvalue()
        self.assertEqual(code, 1)
        self.assertEqual(len(calls), 3, calls)
        self.assertTrue(all("https://github.com/o/a" in c for c in calls), calls)
        self.assertIn("COULD NOT READ", text)
        self.assertIn("Could not resolve host", text)
        self.assertNotIn("PIN NOT A TAG COMMIT", text)
        self.assertEqual(text.count("::error title=action pins::"), 1)

    def test_action_pins_put_each_kind_of_finding_in_one_annotation(self):
        # 決め115 (c)：外れは種類ごとに注記を1つ（1つの段に error の注記は10まで）。行は改行の書き方（%0A）で並べる
        cp = load("check_action_pins")
        out = io.StringIO()
        with mock.patch.dict(os.environ, {"GITHUB_ACTIONS": "true"}), contextlib.redirect_stdout(out):
            cp.report("PIN NOT A TAG COMMIT OF THE NOTE", ["ci.yml:1 uses: o/a@x # v1", "ci.yml:2 uses: o/b@y # v2"])
            cp.report("ACTION RUNS ON AN OLD NODE (< 24)", [])
        notes = [line for line in out.getvalue().splitlines() if line.startswith("::error")]
        self.assertEqual(len(notes), 1, notes)
        self.assertIn("ci.yml:1", notes[0])
        self.assertIn("ci.yml:2", notes[0])
        self.assertIn("%0A", notes[0])

    def test_gates_report_an_unreadable_api_as_an_annotation(self):
        # 決め115 (d)：網を読む門の道具は、試した後も読めない時に traceback でなく、何を読めなかったかと訳の注記を出して1
        import urllib.error

        def down(req, timeout):
            raise urllib.error.URLError("temporary failure in name resolution")

        for name, argv, title in (
            ("ci_jobs_gate", ["--repo", "o/r", "--run-id", "1"], "::error title=CI JOBS::"),
            ("release_ci_gate", ["--repo", "o/r", "--sha", "a" * 40], "::error title=RELEASE GATE::"),
            ("scorecard_fetch", ["--repo", "o/r", "-o", os.devnull], "::error title=SCORECARD::"),
        ):
            mod = load(name)
            out = io.StringIO()
            with (
                mock.patch("urllib.request.urlopen", down),
                mock.patch("time.sleep", lambda s: None),
                mock.patch.dict(os.environ, {"GITHUB_ACTIONS": "true"}),
                contextlib.redirect_stdout(out),
            ):
                code = mod.main(argv)
            self.assertEqual(code, 1, name)
            self.assertIn(title, out.getvalue(), name)
            self.assertIn("could not read", out.getvalue(), name)
            self.assertIn("temporary failure in name resolution", out.getvalue(), name)

    def test_workflows_pin_commits_not_tag_objects(self):
        # 決め37：10月に `--refs` で取った札の物の SHA を、札の物が指していた commit に直す
        text = "\n".join(p.read_text(encoding="utf-8") for p in sorted(WF.glob("*.yml")))
        for bad in ("b66acf5e9fe20f8aba065be86778a8a4c846f902", "49a0bdc70d2e1b713ca9e2869b211fcce03d3c1c", "f3c49fd1ef3281abc41069b3dd22807a60c963f6"):
            self.assertNotIn(bad, text)
        for good in (
            "EmbarkStudios/cargo-deny-action@3c6349835b2b7b196a839186cb8b78e02f7b5f25 # v2.1.1",
            "Swatinem/rust-cache@6323deb102c322ba6fcbdcafc7e3dddab59af2b6 # v2.9.2",
            "@24c54180a607b1449ed407dd24f251e4e9147c8d # v4.38.3",
        ):
            self.assertIn(good, text)
        deps = "\n".join(str(s.get("run", "")) for s in steps_of(workflows()["ci.yml"]["jobs"]["deps"]))
        self.assertIn("tools/check_action_pins.py", deps)

    def test_containers_install_libclang(self):
        # 決め36：pdq-rs（本家の C++ を bindgen で包む）の build script は libclang を要する
        for wf_name, wf in workflows().items():
            for name, job in wf.get("jobs", {}).items():
                if "ubuntu:22.04" not in str(job.get("container") or ""):
                    continue
                runs = "\n".join(str(s.get("run", "")) for s in steps_of(job))
                if not re.search(r"\bcargo (run|build|test|tauri build)\b", runs):
                    continue
                apt = next(s for s in steps_of(job) if "/tmp/apt_get.sh" in str(s.get("run", "")))
                self.assertIn("libclang-dev", apt["run"], f"{wf_name}:{name}")

    def test_reproducible_job_places_the_resources(self):
        # 決め38：殻の resources（許諾の一覧・参照情報の包み・TUF の root）は Git に無いので、組む前に作る
        runs = [str(s.get("run", "")) for s in steps_of(workflows()["ci.yml"]["jobs"]["reproducible"])]
        i_tauri = next(i for i, r in enumerate(runs) if "cargo tauri build" in r)
        self.assertLess(next(i for i, r in enumerate(runs) if "cargo about generate" in r), i_tauri)
        self.assertLess(next(i for i, r in enumerate(runs) if "dev-bundle" in r), i_tauri)

    def test_release_and_preview_bundle_the_reference_and_root(self):
        # 第8章 3.4・第9章 4.3：正式版とプレビュー版も、組む前に同梱の包みと root を置く（P-9 の段1設計 決め32）
        bundle = "tools/bundle_assets.py --site site --assets assets"
        for wf in ("release.yml", "preview.yml"):
            runs = [str(s.get("run", "")) for s in steps_of(workflows()[wf]["jobs"]["build"])]
            i_tauri = next(i for i, r in enumerate(runs) if "cargo tauri build" in r)
            self.assertLess(next(i for i, r in enumerate(runs) if bundle in r), i_tauri, wf)
        # プレビュー版も試験用の root で組まない（第9章 5.1：TUF の検証は正式版と同じ、正式の案内へ自動で移る。決め34）
        for wf in ("release.yml", "preview.yml"):
            runs = [str(s.get("run", "")) for s in steps_of(workflows()[wf]["jobs"]["build"])]
            self.assertFalse(any("dev-bundle" in r for r in runs), wf)
        rel = [str(s.get("run", "")) for s in steps_of(workflows()["release.yml"]["jobs"]["build"])]
        collect = next(r for r in rel if "--appimage-libs" in r)
        i_flat = collect.find("licenses-flatpak.txt")
        self.assertGreaterEqual(i_flat, 0)
        self.assertLess(i_flat, collect.find("--appimage-libs"), "同梱の部品を足す前の一覧")
        self.assertTrue(any('--zip "dist/$V/reference-bundle-$V.zip"' in r for r in rel), "リリースに置く包みの写し")
        draft = [str(s.get("run", "")) for s in steps_of(workflows()["release.yml"]["jobs"]["draft"])]
        self.assertTrue(any("sha256sum" in r and "*.zip" in r for r in draft))

    def test_known_red_shows_the_lines_before_a_crash(self):
        # 決め39：落ちた実行物の抜き出しに、落ちる前に標準誤りへ出た行を入れる
        kr = load("known_red")
        log = (
            "     Running tests/seq_04.rs (dev/src/target/debug/deps/seq_04-5a221e8a3f9d0005)\n\nrunning 3 tests\n"
            "test s04a ... ok\n"
            "libc++abi: terminating due to uncaught exception of type Ort::Exception: bad model\n"
            "error: test failed, to rerun pass `-p app-client --test seq_04`\n\nCaused by:\n"
            "  process didn't exit successfully: `/x/seq_04-5a221e8a3f9d0005` (signal: 6, SIGABRT: process abort signal)\n"
            "known_red-exit: 101\n"
        )
        code, out = run_known_red(kr, log, github=True)
        self.assertEqual(code, 1)
        note = next(line for line in out.splitlines() if line.startswith("::error "))
        self.assertIn("UNEXPECTED RED crash%3A%3Aseq-04", note)
        self.assertIn("libc++abi: terminating due to uncaught exception", note)
        self.assertIn("SIGABRT", note)

    def test_known_red_keeps_the_end_of_a_long_block(self):
        # 決め40 (b)：長い試験の出力は先頭（panic の場所）と末尾（落ちた試験と要約）を抜き出す
        kr = load("known_red")
        body = "".join(f"line {i}\n" for i in range(100))
        log = (
            "     Running unittests src/lib.rs (dev/src/target/debug/deps/repo_check-1234abcd)\n"
            "test tests_tools::tools_unit_tests_pass ... FAILED\n\nfailures:\n\n"
            "---- tests_tools::tools_unit_tests_pass stdout ----\n"
            "thread 'tests_tools::tools_unit_tests_pass' (1) panicked at repo-check/src/tests_tools.rs:20:5:\n"
            + body
            + "FAIL: test_x (test_ci.FirstCiRun.test_x)\n\nfailures:\n    tests_tools::tools_unit_tests_pass\n"
        )
        code, out = run_known_red(kr, log, github=True)
        note = next(line for line in out.splitlines() if line.startswith("::error "))
        self.assertIn("panicked at repo-check/src/tests_tools.rs:20:5", note)
        self.assertIn("FAIL: test_x (test_ci.FirstCiRun.test_x)", note)
        self.assertNotIn("line 50%0A", note)

    def test_logs_in_the_root_are_ignored(self):
        # 決め40 (a)：試験の段が根に書く記録を reuse lint が許諾の無いファイルと数えないように
        lines = (ROOT / ".gitignore").read_text(encoding="utf-8").splitlines()
        self.assertIn("/*.log", lines)

    def test_container_jobs_install_tomli_and_run_no_setup_python(self):
        # 決め29：容器の中の setup-python は効かず apt の python3（3.10）が呼ばれる。容器は python3-tomli を入れる
        for wf_name, wf in workflows().items():
            for name, job in wf.get("jobs", {}).items():
                c = str(job.get("container") or "")
                if "ubuntu:22.04" not in c:
                    continue
                steps = steps_of(job)
                runs = "\n".join(str(s.get("run", "")) for s in steps)
                if "python3" not in runs and "fetch_onnxruntime" not in runs:
                    continue
                apt = next(s for s in steps if "/tmp/apt_get.sh" in str(s.get("run", "")))
                self.assertIn("python3-tomli", apt["run"], f"{wf_name}:{name}")
                for s in steps:
                    if str(s.get("uses", "")).startswith("actions/setup-python@"):
                        self.assertTrue(c.startswith("${{") and "if" in s, f"{wf_name}:{name} の容器の中の setup-python")

    def test_cargo_about_is_installed_with_the_cli_feature(self):
        # 決め30：cargo-about 0.9.2 の bin は required-features = ["cli"]。付けないと bin が入らず `cargo about` が 101
        seen = 0
        for f in sorted(WF.glob("*.yml")):
            for n, line in enumerate(f.read_text(encoding="utf-8").splitlines(), 1):
                for m in re.finditer(r"cargo install\s+([^&;`|]*)", line):
                    args = m.group(1).split()
                    if not any(a.startswith("cargo-about@") for a in args):
                        continue
                    seen += 1
                    self.assertIn("--features cli", " ".join(args), f"{f.name}:{n}")
                    self.assertEqual(len([a for a in args if "@" in a]), 1, f"{f.name}:{n} は cargo-about だけを入れる")
        self.assertGreater(seen, 0)

    def test_npm_exec_runs_in_the_package_directory(self):
        # 決め31：`npm --prefix <dir> exec` は今の場所（リポジトリの根）で命令を流す
        bad = [
            f"{wf_name}:{name}"
            for wf_name, wf in workflows().items()
            for name, job in wf.get("jobs", {}).items()
            for s in steps_of(job)
            if re.search(r"npm --prefix \S+ exec\b", str(s.get("run", "")))
        ]
        self.assertEqual(bad, [])

    def test_rust_jobs_register_the_rustc_matcher(self):
        # 決め32 (c)：rustc の誤りの2行を注記にする（ログは認証が無いと読めない）
        m = json.loads((ROOT / ".github" / "problem-matchers" / "rustc.json").read_text(encoding="utf-8"))
        pats = m["problemMatcher"][0]["pattern"]
        first, second = re.compile(pats[0]["regexp"]), re.compile(pats[1]["regexp"])
        self.assertEqual(first.match("error[E0308]: mismatched types").groups(), ("error", "E0308", "mismatched types"))
        self.assertEqual(second.match(" --> tests/broken.rs:2:26").groups(), ("tests/broken.rs", "2", "26"))
        self.assertIsNone(first.match("thread 'bad' (3305674) panicked at src/lib.rs:4:12:"))
        self.assertIsNone(first.match("warning: unused variable: `x`"))
        for name, job in workflows()["ci.yml"]["jobs"].items():
            steps = steps_of(job)
            runs = "\n".join(str(s.get("run", "")) for s in steps)
            if not re.search(r"\bcargo (test|build|run|clippy|tauri build)\b", runs):
                continue
            i = next(k for k, s in enumerate(steps) if str(s.get("uses", "")).startswith("actions/checkout@"))
            self.assertIn("::add-matcher::.github/problem-matchers/rustc.json", str(steps[i + 1].get("run", "")), name)

    def test_known_red_reads_running_lines_from_any_directory(self):
        # 決め33 (a)：--manifest-path で根から流すと、実行物の道は今の場所からの相対（Windows は \ と .exe）
        kr = load("known_red")
        for running in (
            "     Running unittests src/lib.rs (dev/src/target/debug/deps/repo_check-1234abcd)",
            "     Running unittests src/lib.rs (dev\\src\\target\\debug\\deps\\repo_check-1234abcd.exe)",
            "     Running unittests src/lib.rs (target/debug/deps/repo_check-1234abcd)",
        ):
            self.assertEqual(kr.failures(running + "\ntest tests::x ... FAILED\n"), {"repo-check::tests::x"}, running)
        log = "     Running tests/seq_04.rs (dev/src/target/debug/deps/seq_04-64fc68ff771d8df0)\ntest s04a ... FAILED\n"
        self.assertEqual(kr.failures(log), {"seq-04::s04a"})

    def test_known_red_counts_build_errors_crashes_and_cargo_errors(self):
        # 決め33 (b)〜(d)：組めない試験・abort した実行物・cargo の誤りは、FAILED の行が無くても赤
        kr = load("known_red")
        self.assertEqual(run_known_red(kr, self.KNOWN_ONLY)[0], 0)
        self.assertEqual(run_known_red(kr, self.BUILD)[0], 1)
        self.assertEqual(run_known_red(kr, self.CRASH)[0], 1)
        self.assertEqual(run_known_red(kr, "error: failed to select a version for the requirement `zip = \"^99\"`\n")[0], 1)

    def test_known_red_says_now_green_only_for_tests_that_passed(self):
        # 決め33 (e)：一部の試験だけの記録（shell・dist・pixels）で、流していない一覧の項を「通った」と言わない
        kr = load("known_red")
        partial = "     Running unittests src/main.rs (dev/src/app-tauri/target/debug/deps/c2pa4cosplayer-1234abcd)\ntest tests::a ... ok\n"
        code, out = run_known_red(kr, partial)
        self.assertEqual(code, 0)
        self.assertNotIn("now green", out)
        passed = f"     Running unittests src/lib.rs (dev/src/target/debug/deps/repo_check-1234abcd)\ntest {self.KNOWN.split('::', 1)[1]} ... ok\n"
        code, out = run_known_red(kr, passed)
        self.assertIn(f"now green (remove from tools/known_red.txt): {self.KNOWN}", out)

    def test_known_red_annotates_unexpected_reds_in_github_actions(self):
        # 決め32 (a)：一覧に無い赤ごとに ::error の注記（公開の API で読める）。試験の出力の塊を添える
        kr = load("known_red")
        log = (
            "     Running tests/seq_04.rs (dev/src/target/debug/deps/seq_04-64fc68ff771d8df0)\n\nrunning 1 test\n"
            "test s04a ... FAILED\n\nfailures:\n\n---- s04a stdout ----\n\n"
            "thread 's04a' (9) panicked at app-client/tests/seq_04.rs:10:5:\nassertion `left == right` failed: 100%\n"
            "  left: 1\n right: 2\n\n\nfailures:\n    s04a\n\n"
        )
        code, out = run_known_red(kr, log, github=True)
        self.assertEqual(code, 1)
        notes = [line for line in out.splitlines() if line.startswith("::error ")]
        self.assertEqual(len(notes), 1, out)
        self.assertIn("title=UNEXPECTED RED seq-04%3A%3As04a::", notes[0])
        self.assertIn("panicked at app-client/tests/seq_04.rs:10:5:%0Aassertion `left == right` failed: 100%25", notes[0])
        code, out = run_known_red(kr, log, github=False)
        self.assertNotIn("::error", out)
        code, out = run_known_red(kr, self.BUILD, github=True)
        self.assertIn("could not compile", out)

    def test_known_red_reads_the_exit_code_of_the_command(self):
        # 決め33 (f)：読める赤が無くても、命令の終了コードが 0 でなければ赤（e2e が始まらない、cargo が組む前に落ちる）
        kr = load("known_red")
        self.assertEqual(run_known_red(kr, "npm error could not start\nknown_red-exit: 1\n")[0], 1)
        self.assertEqual(run_known_red(kr, self.KNOWN_ONLY + "known_red-exit: 101\n")[0], 0)
        ok = "     Running unittests src/lib.rs (dev/src/target/debug/deps/x-1234abcd)\ntest a ... ok\nknown_red-exit: 0\n"
        self.assertEqual(run_known_red(kr, ok)[0], 0)
        code, out = run_known_red(kr, "npm error could not start\nknown_red-exit: 1\n", github=True)
        self.assertIn("UNEXPECTED RED: exit::test.log 1", out)
        self.assertIn("npm error could not start", out)

    def test_known_red_annotates_webdriverio_failures_with_the_worker_lines(self):
        # 決め33 (g)：WebdriverIO の赤には、その worker の印の付いた行を添える
        kr = load("known_red")
        log = (
            "[0-1] » /e2e/specs/01_start.e2e.ts\n[0-1] 起動\n[0-1]    ✓ 開く\n"
            "[0-1] PASSED in undefined - file:///w/ui/e2e/specs/01_start.e2e.ts\n"
            "[0-2] » /e2e/specs/03_export.e2e.ts\n[0-2] 書き出し\n[0-2]    ✖ 1枚を書き出す\n[0-2]\n"
            "[0-2] 1) 書き出し 1枚を書き出す\n[0-2] Error: element (\"[data-testid=x]\") still not displayed after 10000ms\n"
            "[0-2] FAILED in undefined - file:///w/ui/e2e/specs/03_export.e2e.ts\n"
        )
        code, out = run_known_red(kr, log, github=True)
        self.assertEqual(code, 1)
        notes = [line for line in out.splitlines() if line.startswith("::error ")]
        self.assertEqual(len(notes), 1, out)
        self.assertIn("still not displayed after 10000ms", notes[0])
        self.assertNotIn("開く", notes[0])

    def test_known_red_steps_record_the_exit_code(self):
        # 決め33 (f)：known_red.py に記録を渡す段は、命令の終了コードを記録に残し、段を `|| true` で隠さない
        for name, job in workflows()["ci.yml"]["jobs"].items():
            runs = [str(s.get("run", "")) for s in steps_of(job)]
            readers = [r for r in runs if "tools/known_red.py" in r]
            for log in sorted(set(re.findall(r"([\w-]+\.log)", "\n".join(readers)))):
                makers = [r for r in runs if f"tee {log}" in r]
                self.assertTrue(makers, f"{name}: {log}")
                for r in makers:
                    self.assertIn('echo "known_red-exit: $st"', r, f"{name}: {log}")
                    self.assertNotIn("|| true", r, f"{name}: {log}")

    def test_known_red_shows_the_spec_report_of_a_failed_e2e(self):
        # 決め41：worker の行が WARN で埋まっても、後で出る spec の報告の失敗の部分を抜き出す
        kr = load("known_red")
        warn = (
            "[0-4] 2026-12-13T08:55:27.951Z WARN tauri-service:window: Failed to get window states: "
            "Error: Direct eval HTTP error: 404 Not Found\n"
            "[0-4]     at DirectEvalClient.eval (/w/ui/node_modules/@wdio/tauri-service/dist/esm/index.js:2878:19)\n"
        )
        log = (
            "[0-4] RUNNING in tauri - file:///w/ui/e2e/specs/05_capture.e2e.ts\n"
            + warn * 30
            + "[0-4] FAILED in tauri - file:///w/ui/e2e/specs/05_capture.e2e.ts\n\n"
            ' "spec" Reporter:\n------------------------------------------------------------------\n'
            "[tauri #0-0] Running: tauri\n[tauri #0-0] » /e2e/specs/01_first_run.e2e.ts\n"
            "[tauri #0-0] 流れ1\n[tauri #0-0]    ✓ 初めの起動\n[tauri #0-0]\n[tauri #0-0] 1 passing (20s)\n"
            "------------------------------------------------------------------\n"
            "[tauri #0-4] Running: tauri\n[tauri #0-4] » /e2e/specs/05_capture.e2e.ts\n"
            "[tauri #0-4] 流れ5 拡張からの受け渡し\n[tauri #0-4]    ✖ 帯から G-14 に入る\n[tauri #0-4]\n"
            "[tauri #0-4] 1 failing (1m 35.2s)\n[tauri #0-4]\n"
            "[tauri #0-4] 1) 流れ5 拡張からの受け渡し 帯から G-14 に入る\n"
            '[tauri #0-4] element ("//div[contains(@class,\\"banner\\")]") still not clickable after 90000ms\n'
            "[tauri #0-4] Error: element still not clickable after 90000ms\n"
            "[tauri #0-4]     at async Context.<anonymous> (file:///w/ui/e2e/specs/05_capture.e2e.ts:34:5)\n"
            "\nSpec Files:\t 5 passed, 1 failed, 6 total (100% completed) in 00:09:12\n"
            "known_red-exit: 1\n"
        )
        code, out = run_known_red(kr, log, github=True)
        self.assertEqual(code, 1)
        notes = [line for line in out.splitlines() if line.startswith("::error ")]
        e2e = [n for n in notes if "e2e%3A%3A05_capture.e2e.ts" in n]
        self.assertEqual(len(e2e), 1, out)
        self.assertIn("still not clickable after 90000ms", e2e[0])
        self.assertIn("05_capture.e2e.ts:34:5", e2e[0])
        self.assertNotIn("Direct eval", e2e[0])
        self.assertNotIn("初めの起動", e2e[0])

    def test_tauri_matcher_catches_cli_and_linuxdeploy_errors(self):
        # 決め42：tauri-cli の誤りの行と linuxdeploy の誤りの行を注記にし、tauri の段の前に登録して後で外す
        m = json.loads((ROOT / ".github/problem-matchers/tauri.json").read_text(encoding="utf-8"))
        pats = {x["owner"]: re.compile(x["pattern"][0]["regexp"]) for x in m["problemMatcher"]}
        self.assertEqual(set(pats), {"nrsd-tauri", "nrsd-linuxdeploy"})
        self.assertTrue(pats["nrsd-tauri"].match("       Error failed to bundle project: `failed to run linuxdeploy`"))
        self.assertFalse(pats["nrsd-tauri"].match("        Warn the bundle identifier ends with .app"))
        self.assertFalse(pats["nrsd-tauri"].match("error: could not compile `app-tauri`"))
        self.assertTrue(pats["nrsd-linuxdeploy"].match("ERROR: Failed to run plugin: gtk (exit code: 1)"))
        for wf, job in (("ci.yml", "dist"), ("release.yml", "build"), ("preview.yml", "build")):
            steps = steps_of(workflows()[wf]["jobs"][job])
            i = next(k for k, s in enumerate(steps) if "cargo tauri build" in str(s.get("run", "")))
            self.assertIn("::add-matcher::.github/problem-matchers/tauri.json", str(steps[i - 1].get("run", "")), wf)
            after = steps[i + 1]
            self.assertEqual(after.get("if"), "always()", wf)
            for owner in ("nrsd-tauri", "nrsd-linuxdeploy"):
                self.assertIn(f"::remove-matcher owner={owner}::", str(after.get("run", "")), wf)
        dist = [str(s.get("run", "")) for s in steps_of(workflows()["ci.yml"]["jobs"]["dist"])]
        self.assertTrue(any("cargo tauri build --verbose" in r for r in dist))
        for wf in ("release.yml", "preview.yml"):
            runs = [str(s.get("run", "")) for s in steps_of(workflows()[wf]["jobs"]["build"])]
            self.assertFalse(any("cargo tauri build --verbose" in r for r in runs), wf)

    def test_diff_elf_sections_names_the_differing_section(self):
        # 決め43：2つの ELF を節ごとに比べ、違う節の名と前後の字を注記に出す
        tool = str(ROOT / "tools/diff_elf_sections.py")
        env = {**os.environ, "GITHUB_ACTIONS": "true"}
        with tempfile.TemporaryDirectory() as d:
            a, b, c, t = (Path(d) / n for n in ("a", "b", "c", "t"))
            text = b"\x90" * 64
            a.write_bytes(make_elf({".text": text, ".rodata": b"/src/app/x.rs\0build 0001\0"}))
            b.write_bytes(make_elf({".text": text, ".rodata": b"/src/app/x.rs\0build 0002\0"}))
            r = subprocess.run([sys.executable, tool, str(a), str(b)], capture_output=True, text=True, env=env)
            self.assertEqual(r.returncode, 1, r.stderr)
            notes = [line for line in r.stdout.splitlines() if line.startswith("::error ")]
            self.assertEqual(len(notes), 1, r.stdout)
            self.assertIn("REPRODUCIBLE DIFF .rodata", notes[0])
            self.assertIn("build 0001", notes[0])
            self.assertIn("build 0002", notes[0])
            r = subprocess.run([sys.executable, tool, str(a), str(a)], capture_output=True, text=True, env=env)
            self.assertEqual((r.returncode, r.stdout), (0, ""))
            c.write_bytes(make_elf({".text": text, ".rodata": b"/src/app/x.rs\0build 0001 longer\0"}))
            r = subprocess.run([sys.executable, tool, str(a), str(c)], capture_output=True, text=True, env=env)
            self.assertEqual(r.returncode, 1)
            self.assertIn("size", r.stdout)
            # 32ビット・大きい端でも読める
            a.write_bytes(make_elf({".data": b"AAAA-1"}, bits=32, little=False))
            b.write_bytes(make_elf({".data": b"AAAA-2"}, bits=32, little=False))
            r = subprocess.run([sys.executable, tool, str(a), str(b)], capture_output=True, text=True, env=env)
            self.assertEqual(r.returncode, 1)
            self.assertIn("REPRODUCIBLE DIFF .data", r.stdout)
            t.write_text("not an executable\n", encoding="utf-8")
            r = subprocess.run([sys.executable, tool, str(t), str(t)], capture_output=True, text=True, env=env)
            self.assertEqual(r.returncode, 2)

    def test_diff_elf_sections_names_the_function_of_a_difference(self):
        # 決め52：違う所の番地を含む関数の記号の名を出す（どの crate の関数かが分かる）
        tool = str(ROOT / "tools/diff_elf_sections.py")
        env = {**os.environ, "GITHUB_ACTIONS": "true"}
        name = b"_ZN9trustmark4vert17h0123456789abcdefE"
        strtab = b"\0" + name + b"\0"
        # Elf64_Sym：名、info（STB_GLOBAL・STT_FUNC）、other、節の番号（.text は 1）、番地、大きさ
        symtab = b"\0" * 24 + struct.pack("<IBBHQQ", 1, 0x12, 0, 1, 16, 32)
        text_a = bytes(range(64))
        text_b = text_a[:20] + b"\xff" + text_a[21:]
        with tempfile.TemporaryDirectory() as d:
            a, b = Path(d) / "a", Path(d) / "b"
            a.write_bytes(make_elf({".text": text_a, ".symtab": symtab, ".strtab": strtab}))
            b.write_bytes(make_elf({".text": text_b, ".symtab": symtab, ".strtab": strtab}))
            r = subprocess.run([sys.executable, tool, str(a), str(b)], capture_output=True, text=True, env=env)
            self.assertEqual(r.returncode, 1, r.stderr)
            note = next(line for line in r.stdout.splitlines() if "REPRODUCIBLE DIFF .text" in line)
            self.assertIn("in _ZN9trustmark4vert17h0123456789abcdefE", note)

    def test_diff_elf_sections_names_the_function_in_its_own_section(self):
        # 決め55：再配置の形（.o）は節の番地が全部0で記号の値は節の中の位置。記号は属する節の番号で引く
        tool = str(ROOT / "tools/diff_elf_sections.py")
        env = {**os.environ, "GITHUB_ACTIONS": "true"}
        strtab = b"\0f1\0f2\0"
        # Elf64_Sym：f1 は節1（.text.f1）、f2 は節2（.text.f2）。どちらも節の頭（値0）から64バイト
        symtab = b"\0" * 24 + struct.pack("<IBBHQQ", 1, 0x12, 0, 1, 0, 64) + struct.pack("<IBBHQQ", 4, 0x12, 0, 2, 0, 64)
        same = bytes(range(64))
        changed = same[:20] + b"\xff" + same[21:]
        with tempfile.TemporaryDirectory() as d:
            a, b = Path(d) / "a.o", Path(d) / "b.o"
            a.write_bytes(make_elf({".text.f1": same, ".text.f2": same, ".symtab": symtab, ".strtab": strtab}))
            b.write_bytes(make_elf({".text.f1": same, ".text.f2": changed, ".symtab": symtab, ".strtab": strtab}))
            r = subprocess.run([sys.executable, tool, str(a), str(b)], capture_output=True, text=True, env=env)
            self.assertEqual(r.returncode, 1, r.stderr)
            note = next(line for line in r.stdout.splitlines() if "REPRODUCIBLE DIFF .text.f2" in line)
            self.assertIn("in f2", note)
            self.assertNotIn("in f1", note)

    def _repro_pair(self, d, func, build_id_differs=True):
        """関数 `func` の中の1バイトだけが違う2つの ELF（決め70 の試験の入力）。build-id も変えられる。"""
        name = func.encode()
        strtab = b"\0" + name + b"\0"
        symtab = b"\0" * 24 + struct.pack("<IBBHQQ", 1, 0x12, 0, 1, 16, 32)
        text_a = bytes(range(64))
        text_b = text_a[:20] + b"\xff" + text_a[21:]
        bid_a = b"\x04\0\0\0\x14\0\0\0\x03\0\0\0GNU\0" + b"\x11" * 20
        bid_b = bid_a[:16] + (b"\x22" * 20 if build_id_differs else b"\x11" * 20)
        a, b = Path(d) / "a", Path(d) / "b"
        a.write_bytes(make_elf({".text": text_a, ".note.gnu.build-id": bid_a, ".symtab": symtab, ".strtab": strtab}))
        b.write_bytes(make_elf({".text": text_b, ".note.gnu.build-id": bid_b, ".symtab": symtab, ".strtab": strtab}))
        known = Path(d) / "known.txt"
        known.write_text("# 試験\n1.98.1 17fast_image_resize11convolution12vertical_f32  # 道具の揺れ\n", encoding="utf-8")
        return a, b, known

    def test_reproducible_known_diff_passes_with_a_warning(self):
        # 決め70：違いが全部、宣言した関数の中（と中身のハッシュの build-id）なら0で通し、warning の注記に出す
        tool = str(ROOT / "tools/diff_elf_sections.py")
        env = {**os.environ, "GITHUB_ACTIONS": "true"}
        func = "_RINvNtNtNtCs1_17fast_image_resize11convolution12vertical_f324avx233vert_convolution_into_one_row_f32"
        with tempfile.TemporaryDirectory() as d:
            a, b, known = self._repro_pair(d, func)
            r = subprocess.run([sys.executable, tool, "--known", str(known), "--rustc", "1.98.1", str(a), str(b)], capture_output=True, text=True, env=env)
            self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
            self.assertIn("::warning title=REPRODUCIBLE KNOWN DIFF::", r.stdout)
            self.assertIn("vert_convolution_into_one_row_f32", r.stdout)
            self.assertNotIn("::error", r.stdout)

    def test_reproducible_unknown_function_diff_still_fails(self):
        # 宣言に無い関数の違いは今のとおり止める（決め70 の KR1）
        tool = str(ROOT / "tools/diff_elf_sections.py")
        env = {**os.environ, "GITHUB_ACTIONS": "true"}
        with tempfile.TemporaryDirectory() as d:
            a, b, known = self._repro_pair(d, "_ZN9trustmark4vert17h0123456789abcdefE")
            r = subprocess.run([sys.executable, tool, "--known", str(known), "--rustc", "1.98.1", str(a), str(b)], capture_output=True, text=True, env=env)
            self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
            self.assertIn("::error title=REPRODUCIBLE DIFF .text::", r.stdout)
            # 宣言の外の違いは関数ごとのバイトの数で注記に（1度の比べで調べる関数が決まる）
            note = next(line for line in r.stdout.splitlines() if "REPRODUCIBLE UNKNOWN DIFF" in line)
            self.assertIn("1 bytes in .text: _ZN9trustmark4vert17h0123456789abcdefE", note)

    def test_reproducible_known_diff_is_per_rustc_version(self):
        # 宣言は rustc の版ごと。版を替えると効かず、比べは赤に戻る（決め70 の KR2）
        tool = str(ROOT / "tools/diff_elf_sections.py")
        env = {**os.environ, "GITHUB_ACTIONS": "true"}
        func = "_RINvNtNtNtCs1_17fast_image_resize11convolution12vertical_f324sse4"
        with tempfile.TemporaryDirectory() as d:
            a, b, known = self._repro_pair(d, func)
            r = subprocess.run([sys.executable, tool, "--known", str(known), "--rustc", "1.99.0", str(a), str(b)], capture_output=True, text=True, env=env)
            self.assertEqual(r.returncode, 1, r.stdout + r.stderr)

    def test_reproducible_compare_passes_declared_toolchain_differences(self):
        # 台本は rust-toolchain.toml の版で tools/known_repro_diff.txt の宣言を使う（決め70 (c)）
        func = "_RINvNtNtNtCs1_17fast_image_resize11convolution12vertical_f324avx233vert_convolution_into_one_row_f32"
        with tempfile.TemporaryDirectory() as d:
            a, b, _ = self._repro_pair(d, func)
            r = subprocess.run([str(ROOT / "tools" / "reproducible_compare.sh"), str(a), str(b)], capture_output=True, text=True)
            self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
            self.assertIn("known_repro_diff.txt", r.stdout)
            a2, b2, _ = self._repro_pair(d, "_ZN9trustmark4vert17h0123456789abcdefE")
            r = subprocess.run([str(ROOT / "tools" / "reproducible_compare.sh"), str(a2), str(b2)], capture_output=True, text=True)
            self.assertEqual(r.returncode, 1, r.stdout + r.stderr)

    def test_release_waits_for_the_ci_check_of_the_tagged_commit(self):
        # 決め70 (d)：仕様 第9章 3.2 の「一致しなければリリースを止める」をリリースに入れる
        job = workflows()["release.yml"]["jobs"]["version"]
        self.assertEqual(job.get("permissions", {}).get("checks"), "read")
        runs = "\n".join(str(s.get("run", "")) for s in steps_of(job))
        self.assertIn('python3 tools/release_ci_gate.py --repo "$GITHUB_REPOSITORY" --sha "$GITHUB_SHA"', runs)
        tool = str(ROOT / "tools/release_ci_gate.py")
        with tempfile.TemporaryDirectory() as d:
            for runs_json, rc in ((
                [{"name": "check", "status": "completed", "conclusion": "success"}], 0), (
                [{"name": "check", "status": "completed", "conclusion": "failure"}], 1), (
                [{"name": "test", "status": "completed", "conclusion": "success"}], 1)):
                f = Path(d) / "runs.json"
                f.write_text(json.dumps({"total_count": len(runs_json), "check_runs": runs_json}), encoding="utf-8")
                env = {**os.environ, "GITHUB_ACTIONS": "true"}
                r = subprocess.run([sys.executable, tool, "--repo", "o/r", "--sha", "abc", "--from-file", str(f)], capture_output=True, text=True, env=env)
                self.assertEqual(r.returncode, rc, runs_json)
                if rc:
                    self.assertIn("::error", r.stdout)

    def test_check_reads_every_job_of_the_run(self):
        # 決め75：needs の字は取り消された matrix の脚と飛ばされた job を通し得る（0964543 の回 49304825516 で
        # macOS の dist・pixels が runner に取られず取り消され、pixels compare が飛ばされたのに check が緑）
        check = workflows()["ci.yml"]["jobs"]["check"]
        self.assertEqual(check.get("permissions", {}).get("actions"), "read")
        steps = steps_of(check)
        self.assertTrue(str(steps[0].get("uses", "")).startswith("actions/checkout@"))
        runs = "\n".join(str(s.get("run", "")) for s in steps)
        self.assertIn("failure|cancelled|skipped", runs)
        self.assertIn('python3 tools/ci_jobs_gate.py --repo "$GITHUB_REPOSITORY" --run-id "$GITHUB_RUN_ID"', runs)
        tool = str(ROOT / "tools/ci_jobs_gate.py")
        that_run = [
            {"name": "dist (linux)", "status": "completed", "conclusion": "success"},
            {"name": "dist (macos)", "status": "completed", "conclusion": "cancelled"},
            {"name": "pixels (macos-latest)", "status": "completed", "conclusion": "cancelled"},
            {"name": "pixels compare", "status": "completed", "conclusion": "skipped"},
            {"name": "check", "status": "in_progress", "conclusion": None},
        ]
        green = [{"name": "dist (macos)", "status": "completed", "conclusion": "success"}, {"name": "check", "status": "in_progress", "conclusion": None}]
        with tempfile.TemporaryDirectory() as d:
            for jobs, rc in ((that_run, 1), (green, 0)):
                f = Path(d) / "jobs.json"
                f.write_text(json.dumps({"total_count": len(jobs), "jobs": jobs}), encoding="utf-8")
                env = {**os.environ, "GITHUB_ACTIONS": "true"}
                r = subprocess.run([sys.executable, tool, "--repo", "o/r", "--run-id", "1", "--from-file", str(f)], capture_output=True, text=True, env=env)
                self.assertEqual(r.returncode, rc, r.stdout + r.stderr)
                if rc:
                    self.assertIn("::error", r.stdout)
                    for name in ("dist (macos)", "pixels (macos-latest)", "pixels compare"):
                        self.assertIn(name, r.stdout)
                    self.assertNotIn("dist (linux)", r.stdout)

    def test_e2e_measures_targets_on_every_screen_it_waits_for(self):
        # 第10章 2.7 の的の大きさ（44×44）を実の WebView で測る（ui の段1設計 決め174）
        app = (ROOT / "ui/e2e/helpers/app.ts").read_text(encoding="utf-8")
        wait = app[app.index("export async function waitScreen"):]
        wait = wait[: wait.index("\n}\n")]
        # 3つの測りは measureAll にまとまる（決め206）
        self.assertIn("measureAll(screen)", wait)
        every = app[app.index("export async function measureAll"):]
        self.assertIn("measureTargets(name)", every[: every.index("\n}\n")])
        for spec in sorted((ROOT / "ui/e2e/specs").glob("*.e2e.ts")):
            self.assertIn("assertTargets", spec.read_text(encoding="utf-8"), spec.name)

    def test_e2e_measures_components_while_open(self):
        # 部品の一覧の確かめの窓・知らせの帯・進みの表示は、開いている時に測る（第10章 2.6・2.7。ui の段1設計 決め179）
        app = (ROOT / "ui/e2e/helpers/app.ts").read_text(encoding="utf-8")
        boot = app[app.index("export async function boot"):]
        boot = boot[: boot.index("\n}\n")]
        # 開いている所でも3つの測りを（決め206）
        self.assertIn("measureAll('startup')", boot)
        specs = ROOT / "ui/e2e/specs"
        for name, call in [
            ("03_export.e2e.ts", "measureAll('G11')"),
            ("03_export.e2e.ts", "measureAll('G09')"),
            ("02_editor.e2e.ts", "measureAll('G25')"),
            ("04_register.e2e.ts", "measureAll('G14')"),
            ("05_capture.e2e.ts", "measureAll('G07')"),
            ("07_wipe.e2e.ts", "measureAll('G20')"),
        ]:
            self.assertIn(call, (specs / name).read_text(encoding="utf-8"), name)

    def test_e2e_checks_that_targets_are_not_covered(self):
        # T-L4-09（ui の段1設計 決め189）：G-09 の拡大の画布が写真の道具の上を覆っていた。覆いの外れも spec の最後に並べる
        targets = (ROOT / "ui/e2e/helpers/targets.ts").read_text(encoding="utf-8")
        tail = targets[targets.index("export function assertTargets"):]
        self.assertIn("covered.size", tail)
        spec = (ROOT / "ui/e2e/specs/03_export.e2e.ts").read_text(encoding="utf-8")
        for call in ("measureCovered('G09', 'canvas-view')", "measureCovered('G09', 'g09-photo-tools')"):
            self.assertIn(call, spec)

    def test_e2e_measures_text_at_double_size_and_with_text_spacing(self):
        # T-L4-11（ui の段1設計 決め195）：画面を待つたびに、2.0倍と字間（WCAG 1.4.4・1.4.12）の字の欠けを測り、流れの最後に並べる
        app = (ROOT / "ui/e2e/helpers/app.ts").read_text(encoding="utf-8")
        wait = app[app.index("export async function waitScreen"):]
        wait = wait[: wait.index("\n}\n")]
        self.assertIn("measureAll(screen)", wait)
        every = app[app.index("export async function measureAll"):]
        self.assertIn("measureText(name)", every[: every.index("\n}\n")])
        targets = (ROOT / "ui/e2e/helpers/targets.ts").read_text(encoding="utf-8")
        tail = targets[targets.index("export function assertTargets"):]
        self.assertIn("textIssues.size", tail)
        for part in ("letter-spacing: 0.12em", "word-spacing: 0.16em", "line-height: 1.5", "margin-bottom: 2em"):
            self.assertIn(part, targets)

    def test_e2e_runs_in_the_minimum_window_and_measures_reflow(self):
        # T-L4-12（ui の段1設計 決め203・205）：起動で窓の中を 1024x700 にそろえ、画面を待つたびに横のはみ出しを測る
        app = (ROOT / "ui/e2e/helpers/app.ts").read_text(encoding="utf-8")

        def body(text, head):
            part = text[text.index(head):]
            return part[: part.index("\n}\n")]

        enter = body(app, "export async function enterMinWindow")
        for part in ("useMinWindow()", "setMinWindow(", "probeReflow()", "NOTICE T-L4-12 is not run", "setWindowRect"):
            self.assertIn(part, enter)
        self.assertIn("enterMinWindow()", body(app, "export async function boot"))
        self.assertIn("measureAll(screen)", body(app, "export async function waitScreen"))
        self.assertIn("measureReflow(name)", body(app, "export async function measureAll"))
        self.assertIn("const want = { w: 1024, h: 700 }", app)
        # (a) どの流れも、最初の画面を待つ前に最小の窓に入る（流れ1 は boot を通らない）。spec の手伝いの関数は
        # describe の前に置かれる（流れ6 の fromSettings）ので、describe の後の最初の画面の待ちと比べる（流れ7 は
        # `describe.skip : describe` の形）
        specs = sorted((ROOT / "ui/e2e/specs").glob("*.e2e.ts"))
        self.assertEqual(len(specs), 7)
        for spec in specs:
            text = spec.read_text(encoding="utf-8")
            first = text.index("waitScreen(", re.search(r"\bdescribe\b", text).start())
            starts = [i for i in (text.find("boot("), text.find("enterMinWindow()")) if i >= 0]
            self.assertTrue(starts and min(starts) < first, spec.name)
        # (b) 頁の根と横に動ける全部の箱を測る。(c) わざとはみ出す箱で測りが働く事を確かめる
        targets = (ROOT / "ui/e2e/helpers/targets.ts").read_text(encoding="utf-8")
        collect = body(targets, "function collectReflow")
        for part in ("document.scrollingElement", "overflowX", "'auto'", "'scroll'", "HTMLInputElement"):
            self.assertIn(part, collect)
        # はみ出させた元（一番内側の要素）を記録に添える（決め212）
        for part in ("const culprits", "getBoundingClientRect", " <- "):
            self.assertIn(part, collect)
        self.assertIn("browser.execute(collectReflow)", body(targets, "export async function measureReflow"))
        probe = body(targets, "export async function probeReflow")
        self.assertIn("browser.execute(collectReflow)", probe)
        self.assertIn("reflow-probe", probe)
        self.assertIn("throw new Error", probe)
        self.assertIn("reflowIssues.size", targets[targets.index("export function assertTargets"):])

    def test_e2e_runs_axe_in_the_real_webview(self):
        # ui の段1設計 決め223（T-L4-14）：L3（jsdom）で止めた規則も、実の WebView で全画面と開いている部品に回す。止めるのは
        # target-size だけ（T-L4-08 が 44px と本質の例外の印で測る）。試しの規則は L3 と同じ
        targets = (ROOT / "ui/e2e/helpers/targets.ts").read_text(encoding="utf-8")
        l3 = (ROOT / "ui/tests/axe.test.ts").read_text(encoding="utf-8")
        exp = lambda text, name: re.search(name + r" = \[([^\]]*)\]", text).group(1)
        self.assertEqual(
            re.findall(r"'([a-z-]+)'", exp(targets, "AXE_EXPERIMENTAL")),
            re.findall(r"'([a-z-]+)'", exp(l3, "EXPERIMENTAL_A_AA")),
        )
        self.assertIn("'axe-core', 'axe.min.js'", targets)
        measure = targets[targets.index("export async function measureAxe"):]
        measure = measure[: measure.index("\n}\n")]
        self.assertEqual(re.findall(r"\['([a-z-]+)', \{ enabled: false \}\]", measure), ["target-size"])
        # 決め226：AAA の色の対比（1.4.6、7:1）は axe の既定で切なので明示で回す（仕様の第10章 2.7 は本文と補足を 7:1）
        self.assertIn("['color-contrast-enhanced', { enabled: true }]", measure)
        probe = targets[targets.index("export async function probeAxe"):]
        probe = probe[: probe.index("\n}\n")]
        self.assertIn("color-contrast", probe)
        self.assertIn("throw new Error", probe)
        self.assertIn("axeIssues.size", targets[targets.index("export function assertTargets"):])
        app = (ROOT / "ui/e2e/helpers/app.ts").read_text(encoding="utf-8")
        every = app[app.index("export async function measureAll"):]
        self.assertIn("measureAxe(name)", every[: every.index("\n}\n")])
        enter = app[app.index("export async function enterMinWindow"):]
        self.assertIn("probeAxe()", enter[: enter.index("\n}\n")])

    def test_scrolling_text_boxes_are_reachable_by_keyboard(self):
        # ui の段1設計 決め215：字だけのスクロールする箱は焦点を受ける名前つきの区画（WCAG 2.1.1。G-02 と同じ形）
        g23 = (ROOT / "ui/src/screens/G23.svelte").read_text(encoding="utf-8")
        for name in ("terms", "licenses"):
            self.assertIn(f'id="g23-{name}-title"', g23)
            self.assertRegex(g23, rf'<pre[^>]*tabindex="0" role="region" aria-labelledby="g23-{name}-title"')
        g10 = (ROOT / "ui/src/screens/G10.svelte").read_text(encoding="utf-8")
        self.assertIn('id="g10-preview-label"', g10)
        self.assertIn('id="g10-preview-select"', g10)
        self.assertRegex(g10, r'<pre\s+tabindex="0"\s+role="region"\s+aria-labelledby="g10-preview-label g10-preview-select"')
        # e2e の T-L4-13：スクロールする箱は焦点を受けるか、中に焦点を受ける要素を持つ
        targets = (ROOT / "ui/e2e/helpers/targets.ts").read_text(encoding="utf-8")
        collect = targets[targets.index("function collectScrollers"):]
        collect = collect[: collect.index("\n}\n")]
        for part in ("overflowX", "overflowY", "scrollHeight", "getAttribute('tabindex')", "a[href]", ":not([disabled])"):
            self.assertIn(part, collect)
        self.assertIn("scrollIssues.size", targets[targets.index("export function assertTargets"):])
        probe = targets[targets.index("export async function probeReflow"):]
        self.assertIn("browser.execute(collectScrollers)", probe[: probe.index("\n}\n")])
        app = (ROOT / "ui/e2e/helpers/app.ts").read_text(encoding="utf-8")
        every = app[app.index("export async function measureAll"):]
        self.assertIn("measureScrollers(name)", every[: every.index("\n}\n")])

    def test_e2e_runs_in_three_languages(self):
        # ui の段1設計 決め209：第10章 5「英語の長さで崩れないことを確かめる」。e2e（linux）は日本語、dist（linux）の
        # AppImage は英語、e2e（windows）は中国語で流し、spec は画面の字に頼らない
        lang = (ROOT / "ui/e2e/helpers/lang.ts").read_text(encoding="utf-8")
        words = dict(re.findall(r"(ja|zh|en): '([^']+)'", lang[lang.index("CONFIRM_WORD"):]))
        wipe = (ROOT / "dev/src/app-client/src/wipe.rs").read_text(encoding="utf-8")
        rust = dict(re.findall(r'Lang::(Ja|ZhHans|En) => "([^"]+)"', wipe[wipe.index("pub fn confirm_word"):]))
        self.assertEqual(words, {"ja": rust["Ja"], "zh": rust["ZhHans"], "en": rust["En"]})
        self.assertIn("entry(E2E_LANG)", (ROOT / "ui/e2e/wdio.conf.ts").read_text(encoding="utf-8"))
        kana = re.compile(r"['\"`][^'\"`\n]*[぀-ヿ一-鿿][^'\"`\n]*['\"`]")
        # 言語ごとの字を持つのは言語の口（lang.ts）だけ
        files = sorted((ROOT / "ui/e2e/specs").glob("*.ts")) + sorted(
            f for f in (ROOT / "ui/e2e/helpers").glob("*.ts") if f.name != "lang.ts"
        )
        for f in files:
            for n, line in enumerate(f.read_text(encoding="utf-8").splitlines(), 1):
                code = line.strip()
                if code.startswith(("//", "*", "/**")) or re.match(r"(\(.*\)|describe|it)\(", code):
                    continue
                if f.name == "targets.ts" and "第10章 2.7" in code:
                    continue
                self.assertIsNone(kana.search(code), f"{f.name}:{n}: {code}")
        ci = workflows()["ci.yml"]
        dist = [str(s.get("run", "")) for s in steps_of(ci["jobs"]["dist"]) if "run e2e" in str(s.get("run", ""))]
        self.assertTrue(dist and all("E2E_LANG=en" in r for r in dist), dist)
        e2e = [s for s in steps_of(ci["jobs"]["e2e"]) if "run e2e" in str(s.get("run", ""))]
        win = [str(s["run"]) for s in e2e if s.get("if") == "matrix.name == 'windows'"]
        lin = [str(s["run"]) for s in e2e if s.get("if") == "matrix.name == 'linux'"]
        self.assertTrue(win and "E2E_LANG=zh" in win[0], win)
        self.assertTrue(lin and "E2E_LANG" not in lin[0], lin)

    def test_e2e_waits_for_the_shell_to_end_after_each_session(self):
        # ui の段1設計 決め246：殻は SIGTERM で OS の終了の流れを通ってから終わる（app-client の決め173 (F)）ので、送った後に
        # 生きている工程（zombie を除く）が居なくなるまで待ち、残れば SIGKILL（次の session が単一起動で1つ目へ送られない）
        conf = (ROOT / "ui/e2e/wdio.conf.ts").read_text(encoding="utf-8")
        after = conf[conf.index("afterSession"):]
        after = after[: after.index("\n  },") + 5]
        term = after.index("'pkill', ['-x', 'c2pa4cosplayer']")
        wait = after.index("'pgrep', ['-x', '-r', 'D,R,S,T', 'c2pa4cosplayer']")
        kill = after.index("'pkill', ['-KILL', '-x', 'c2pa4cosplayer']")
        self.assertLess(term, wait)
        self.assertLess(wait, kill)
        self.assertIn("'taskkill', ['/IM', 'c2pa4cosplayer.exe', '/F']", after)

    def test_e2e_user_values_are_at_the_specified_maximum_length(self):
        # ui の段1設計 決め210：表示に出る利用者の入力は仕様の上限の長さ（ハンドルネーム 50字。第2章 2.3）と、折れ目の
        # 無い長い URL で流し、最小の窓と2.0倍の測りに当てる
        # ふだんの値（Flathub の screenshot の写しの流しの見本の値は別。P-9 の段1設計 決め52）
        user = (ROOT / "ui/e2e/helpers/user.ts").read_text(encoding="utf-8")
        m = re.search(r"\bLONG_HANDLE = '([^']*)' \+ '(.)'\.repeat\((\d+)\);", user)
        self.assertIsNotNone(m)
        handle = m.group(1) + m.group(2) * int(m.group(3))
        rust = (ROOT / "dev/src/core-identity/src/validator.rs").read_text(encoding="utf-8")
        limit = int(re.search(r"HANDLE_MAX_CHARS: usize = (\d+);", rust).group(1))
        self.assertEqual(len(handle), limit)
        self.assertRegex(handle, r"^[a-z0-9_]+$")
        site = (ROOT / "ui/e2e/helpers/site.ts").read_text(encoding="utf-8")
        m = re.search(r"\bE2E_REPOST_PATH = '(/[a-z0-9_]+/status/)' \+ '([0-9a-f]+)'\.repeat\((\d+)\);", site)
        self.assertIsNotNone(m)
        self.assertGreaterEqual(len(m.group(2)) * int(m.group(3)), 100)
        self.assertIn("target.pathname === REPOST_PATH", site)
        # 決め237：転載の頁は投稿先 X の host の平文の HTTP（手元の代理が返す）。投稿先が当たり、G-17 に窓口が出る
        host = re.search(r"\bE2E_REPOST_HOST = '([^']+)';", site)
        self.assertIsNotNone(host)
        self.assertIn("REPOST_URL = `http://${REPOST_HOST}${REPOST_PATH}`", site)
        platforms = (ROOT / "reference/src/platforms.yaml").read_text(encoding="utf-8")
        x_row = re.search(r"^- id: x\n(.*?)(?=^- id: )", platforms, re.S | re.M)
        self.assertIsNotNone(x_row)
        hosts = re.search(r"^  hosts:\n((?:  - .+\n)+)", x_row.group(1), re.M)
        self.assertIsNotNone(hosts)
        self.assertIn(f"  - {host.group(1)}\n", hosts.group(1))

    def test_known_red_turns_e2e_notices_into_one_notice_annotation(self):
        # ui の段1設計 決め205 (d)：回さなかった確かめの記録は、赤に数えず notice の注記にする（同じ文は1つ）
        kr = load("known_red")
        line = "[0-0] NOTICE T-L4-12 is not run on win32: x (setWindowRect=false)\n"
        log = line + "[0-1] other\n" + line.replace("[0-0]", "[0-1]") + "known_red-exit: 0\n"
        self.assertEqual(kr.notices(log), ["T-L4-12 is not run on win32: x (setWindowRect=false)"])
        code, out = run_known_red(kr, log, github=True)
        self.assertEqual(code, 0)
        self.assertEqual(out.count("::notice title=e2e::"), 1)
        self.assertIn("::notice title=e2e::T-L4-12 is not run on win32", out)
        self.assertNotIn("::notice", run_known_red(kr, log)[1])

    def test_e2e_checks_that_the_focus_stays_in_the_dialog(self):
        # T-L4-10（ui の段1設計 決め192）：窓の本文を押してから Shift＋Tab を送り、焦点が窓の中にある事を実の WebView で見る。
        # 窓の外で焦点を受けた要素は名で集め、誤りの文に何が焦点を受けたかを出す（決め251）
        spec = (ROOT / "ui/e2e/specs/07_wipe.e2e.ts").read_text(encoding="utf-8")
        for part in (
            "tid('dialog-body').click()",
            "down(SHIFT).down(TAB)",
            "closest('[role=\"dialog\"]')",
            "w.__outside.push(",
            "outside: []",
        ):
            self.assertIn(part, spec)
        self.assertNotIn("outside: 0", spec)

    def test_e2e_measures_every_screen(self):
        # 全画面の的を測る（第10章 2.7。ui の段1設計 決め174 の (c)、G-24 は決め177）
        router = (ROOT / "ui/src/lib/router.svelte.ts").read_text(encoding="utf-8")
        screens = set(re.findall(r"^  '(G\d\d)',$", router, re.M))
        self.assertEqual(len(screens), 25)
        seen = set()
        for spec in (ROOT / "ui/e2e/specs").glob("*.e2e.ts"):
            seen |= set(re.findall(r"(?:waitScreen|measureAll)\('(G\d\d)'", spec.read_text(encoding="utf-8")))
        self.assertEqual(sorted(screens - seen), [])

    def test_e2e_measures_states_with_all_three_measurements(self):
        # ui の段1設計 決め206：的（T-L4-08）・字の欠け（T-L4-11）・最小の窓（T-L4-12）を、画面を待つ所と、開いている
        # 時だけ描かれる部品を開いた所の両方で同じに測る（G-16 は waitScreen を通らずに着く）
        app = (ROOT / "ui/e2e/helpers/app.ts").read_text(encoding="utf-8")

        def body(head):
            part = app[app.index(head):]
            return part[: part.index("\n}\n")]

        every = body("export async function measureAll")
        for part in ("measureTargets(name)", "measureText(name)", "measureReflow(name)"):
            self.assertIn(part, every)
        # 落ち着いた画面を測る（決め213）：3つの測りの前と、字の欠けの測りの置く・戻すの後に待つ
        self.assertLess(every.index("browser.execute(settlePage, QUIET_MS, CAP_MS)"), every.index("measureTargets(name)"))
        targets = (ROOT / "ui/e2e/helpers/targets.ts").read_text(encoding="utf-8")
        text = targets[targets.index("export async function measureText"):]
        text = text[: text.index("\n}\n")]
        put = text[text.index("const put"):]
        self.assertLess(
            put.index("browser.execute(applyText, mode)"), put.index("browser.execute(settlePage, QUIET_MS, CAP_MS)")
        )
        for mode in ("put('scale')", "put('spacing')", "put('restore')"):
            self.assertIn(mode, text)
        self.assertIn("measureAll(screen)", body("export async function waitScreen"))
        self.assertIn("measureAll('startup')", body("export async function boot"))
        self.assertNotIn("measureTargets(", app.replace("measureTargets(name)", ""))
        # spec の中の状態の測りは7か所（G-25・G-09・G-11・G-14・G-16・G-07・G-20）。起動の窓は boot の中
        states = 0
        for spec in (ROOT / "ui/e2e/specs").glob("*.e2e.ts"):
            text = spec.read_text(encoding="utf-8")
            self.assertNotIn("measureTargets(", text, spec.name)
            states += len(re.findall(r"measureAll\('", text))
        self.assertGreaterEqual(states, 7)
        self.assertIn("measureAll('G16')", (ROOT / "ui/e2e/specs/04_register.e2e.ts").read_text(encoding="utf-8"))

    def test_pages_resigns_tuf_once_the_operator_root_exists(self):
        # 決め77：運営者ツール（tough）は root を版つきの名（1.root.json）で書く。版の無い root.json を見ると
        # 署名し直し（timestamp の7日）が一度も走らない
        steps = steps_of(workflows()["pages.yml"]["jobs"]["tuf"])
        has_root = next(s for s in steps if s.get("id") == "has_root")
        self.assertIn("test -f site/tuf/1.root.json", has_root["run"])
        self.assertNotIn("site/tuf/root.json", has_root["run"])
        runs = [s for s in steps if "tuf_online.sh" in str(s.get("run", ""))]
        self.assertEqual(runs[0].get("if"), "steps.has_root.outputs.yes == 'true'")
        # 決め78：公開の包みの前に、公開する TUF の targets と包み・配布物の一致を見る
        i_check = next(i for i, s in enumerate(steps) if 'tools/tuf_consistency.py --site site --repo "$GITHUB_REPOSITORY"' in str(s.get("run", "")))
        i_upload = next(i for i, s in enumerate(steps) if "upload-pages-artifact" in str(s.get("uses", "")))
        self.assertLess(i_check, i_upload)

    def test_release_sbom_adds_the_asset_inventory_and_bundler_tools(self):
        # 決め76：第11章 6（目録から部品表に自動で加える）と DD-9-8（AppImage の実行部のハッシュを部品表に）
        runs = [str(s.get("run", "")) for s in steps_of(workflows()["release.yml"]["jobs"]["build"])]
        sbom = next(r for r in runs if "cargo cyclonedx" in r)
        self.assertIn('python3 tools/sbom_assets.py --reuse REUSE.toml --target "${{ matrix.target }}" --version "$V"', sbom)
        self.assertIn('dist/$V/bundler-tools-sha256.txt', sbom)
        self.assertIn('sbom-assets-${{ matrix.name }}.cdx.json', sbom)
        tool = str(ROOT / "tools/sbom_assets.py")
        reuse = (
            'version = 1\n'
            '[[annotations]]\npath = "assets/models/m.onnx"\nSPDX-License-Identifier = "Apache-2.0 AND MIT"\n'
            'nrsd-kind = "model"\nnrsd-name = "trustmark/m"\nnrsd-source = "https://example.org/m.onnx"\nnrsd-version = "v1"\nnrsd-sha256 = "' + "a" * 64 + '"\n'
            '[[annotations]]\npath = ["assets/fonts/f/F.ttf", "assets/fonts/f/OFL.txt"]\nSPDX-License-Identifier = "OFL-1.1"\n'
            'nrsd-kind = "font"\nnrsd-source = "https://example.org/F.ttf"\nnrsd-version = "v2"\nnrsd-sha256 = "' + "b" * 64 + '"\n'
            '[[annotations]]\npath = "assets/runtime/x86_64-unknown-linux-gnu/libonnxruntime.so"\nSPDX-License-Identifier = "MIT"\n'
            'nrsd-kind = "runtime"\nnrsd-target = "x86_64-unknown-linux-gnu"\nnrsd-version = "1.23.2"\nnrsd-sha256 = "' + "c" * 64 + '"\n'
            '[[annotations]]\npath = "assets/runtime/x86_64-pc-windows-msvc/onnxruntime.dll"\nSPDX-License-Identifier = "MIT"\n'
            'nrsd-kind = "runtime"\nnrsd-target = "x86_64-pc-windows-msvc"\nnrsd-version = "1.23.2"\nnrsd-sha256 = "' + "d" * 64 + '"\n'
            '[[annotations]]\npath = "README.md"\nSPDX-License-Identifier = "Apache-2.0"\n'
        )
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / "REUSE.toml").write_text(reuse, encoding="utf-8")
            (Path(d) / "tools.txt").write_text("e" * 64 + "  linuxdeploy-x86_64.AppImage\n" + "f" * 64 + "  runtime-x86_64\n", encoding="utf-8")
            outs = []
            for i in (1, 2):
                out = Path(d) / f"sbom{i}.json"
                r = subprocess.run([sys.executable, tool, "--reuse", str(Path(d) / "REUSE.toml"), "--target", "x86_64-unknown-linux-gnu",
                                    "--version", "2026.12.1", "--bundler-tools", str(Path(d) / "tools.txt"), "-o", str(out)], capture_output=True, text=True)
                self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
                outs.append(out.read_bytes())
            self.assertEqual(outs[0], outs[1], "同じ目録から同じバイト")
            bom = json.loads(outs[0])
            self.assertEqual((bom["bomFormat"], bom["specVersion"]), ("CycloneDX", "1.6"))
            self.assertEqual(bom["metadata"]["component"]["version"], "2026.12.1")
            by = {c["name"]: c for c in bom["components"]}
            self.assertEqual(set(by), {"trustmark/m", "F.ttf", "libonnxruntime.so", "linuxdeploy-x86_64.AppImage", "runtime-x86_64"})
            self.assertEqual(by["trustmark/m"]["type"], "machine-learning-model")
            self.assertEqual(by["trustmark/m"]["licenses"], [{"expression": "Apache-2.0 AND MIT"}])
            self.assertEqual(by["F.ttf"]["type"], "file")
            self.assertEqual(by["libonnxruntime.so"]["type"], "library")
            self.assertEqual(by["linuxdeploy-x86_64.AppImage"]["type"], "application")
            self.assertEqual(by["linuxdeploy-x86_64.AppImage"]["hashes"], [{"alg": "SHA-256", "content": "e" * 64}])
            self.assertEqual(by["F.ttf"]["externalReferences"], [{"type": "distribution", "url": "https://example.org/F.ttf"}])

    def test_reproducible_compare_uploads_and_diffs_the_binaries(self):
        # 決め43：2回の組み立ての実行物を上げ、比べの job が取り出しをして reproducible_compare.sh で比べる
        jobs = workflows()["ci.yml"]["jobs"]
        up = [s for s in steps_of(jobs["reproducible"]) if "upload-artifact" in str(s.get("uses", ""))]
        self.assertEqual(len(up), 1)
        self.assertEqual(up[0]["with"]["path"], "dev/src/app-tauri/target/release/c2pa4cosplayer")
        self.assertEqual(up[0]["with"]["retention-days"], 3)
        steps = steps_of(jobs["reproducible-compare"])
        self.assertTrue(str(steps[0].get("uses", "")).startswith("actions/checkout@"))
        down = next(s for s in steps if "download-artifact" in str(s.get("uses", "")))
        self.assertNotIn("merge-multiple", down.get("with", {}))
        runs = "\n".join(str(s.get("run", "")) for s in steps)
        self.assertIn("tools/reproducible_compare.sh reproducible-1/c2pa4cosplayer reproducible-2/c2pa4cosplayer", runs)
        sh = (ROOT / "tools/reproducible_compare.sh").read_text(encoding="utf-8")
        self.assertIn("diff_elf_sections.py", sh)

    def test_e2e_postmortem_reports_logs_webview_and_port(self):
        # 決め45：e2e が落ちた時、試験の場所の殻の記録の末尾・WebView2 の置き場・調べの口の印を注記に出す
        tool = str(ROOT / "tools/e2e_postmortem.py")
        env = {**os.environ, "GITHUB_ACTIONS": "true"}
        with tempfile.TemporaryDirectory() as d:
            r = subprocess.run([sys.executable, tool, d], capture_output=True, text=True, env=env)
            self.assertEqual(r.returncode, 0)
            notes = [line for line in r.stdout.splitlines() if line.startswith("::error ")]
            self.assertEqual(len(notes), 1, r.stdout)
            self.assertIn("c2pa4cosplayer-e2e-", notes[0])
            app = Path(d) / "c2pa4cosplayer-e2e-x1" / "Local" / "jp.nrsd.c2pa4cosplayer"
            (app / "logs").mkdir(parents=True)
            (app / "logs" / "app.log").write_text("".join(f'{{"n":{i}}}\n' for i in range(50)), encoding="utf-8")
            (app / "EBWebView" / "Default").mkdir(parents=True)
            (app / "EBWebView" / "Default" / "a").write_text("x", encoding="utf-8")
            (app / "EBWebView" / "DevToolsActivePort").write_text("9222\n/devtools/browser/x\n", encoding="utf-8")
            (Path(d) / "c2pa4cosplayer-e2e-x1" / "config").mkdir()
            (Path(d) / "c2pa4cosplayer-e2e-x1" / "config" / "user-dirs.dirs").write_text("x", encoding="utf-8")
            r = subprocess.run([sys.executable, tool, d], capture_output=True, text=True, env=env)
            self.assertEqual(r.returncode, 0)
            notes = [line for line in r.stdout.splitlines() if line.startswith("::error ")]
            # 決め47：置き場ごとに3つ（記録の WARN・ERROR、記録の末尾、置き場の要約と一覧）
            self.assertEqual(len(notes), 3, r.stdout)
            log = next(n for n in notes if "E2E POSTMORTEM c2pa4cosplayer-e2e-x1 log" in n)
            files = next(n for n in notes if "E2E POSTMORTEM c2pa4cosplayer-e2e-x1 files" in n)
            self.assertIn('{"n":49}', log)
            self.assertIn("Local/jp.nrsd.c2pa4cosplayer/EBWebView: 2 files", files)
            self.assertIn("DevToolsActivePort: Local/jp.nrsd.c2pa4cosplayer/EBWebView/DevToolsActivePort", files)
            self.assertIn("config/user-dirs.dirs", files)
            self.assertNotIn("EBWebView/Default/a", files)

    def test_e2e_postmortem_puts_the_log_first_and_fits(self):
        # 決め47：注記は 4,096バイトで切れるので、記録の WARN・ERROR と末尾を別の注記にし、cache の下は数だけ
        tool = str(ROOT / "tools/e2e_postmortem.py")
        env = {**os.environ, "GITHUB_ACTIONS": "true"}
        with tempfile.TemporaryDirectory() as d:
            home = Path(d) / "c2pa4cosplayer-e2e-x2"
            logs = home / "data" / "jp.nrsd.c2pa4cosplayer" / "logs"
            logs.mkdir(parents=True)
            lines = [f'{{"level":"INFO","fields":{{"message":"tick {i} {"あ" * 60}"}}}}' for i in range(200)]
            lines.insert(150, '{"level":"WARN","fields":{"message":"deep link import failed: INP-030"}}')
            lines.append('{"level":"INFO","fields":{"message":"the very last line"}}')
            (logs / "app.log").write_text("\n".join(lines) + "\n", encoding="utf-8")
            shader = home / "cache" / "mesa_shader_cache"
            for i in range(100):
                (shader / f"{i:02x}").mkdir(parents=True, exist_ok=True)
                (shader / f"{i:02x}" / ("f" * 38)).write_text("x", encoding="utf-8")
            r = subprocess.run([sys.executable, tool, d], capture_output=True, text=True, env=env)
            notes = [line for line in r.stdout.splitlines() if line.startswith("::error ")]
            self.assertEqual(len(notes), 3, r.stdout)
            errors = next(n for n in notes if " errors::" in n)
            log = next(n for n in notes if " log::" in n)
            files = next(n for n in notes if " files::" in n)
            self.assertIn("deep link import failed: INP-030", errors)
            self.assertIn("the very last line", log)
            self.assertIn("cache/mesa_shader_cache: 100 files", files)
            self.assertNotIn("f" * 38, files)
            for n in notes:
                body = n.split("::", 2)[2].replace("%0A", "\n").replace("%0D", "\r").replace("%25", "%")
                self.assertLessEqual(len(body.encode("utf-8")), 4000, n[:80])

    def test_e2e_postmortem_groups_repeated_warnings(self):
        # 決め51：環境の雑音の WARN の繰り返しを数にまとめ、珍しい行が上限の内に入る
        tool = str(ROOT / "tools/e2e_postmortem.py")
        env = {**os.environ, "GITHUB_ACTIONS": "true"}
        env.pop("LOCALAPPDATA", None)
        with tempfile.TemporaryDirectory() as d:
            logs = Path(d) / "c2pa4cosplayer-e2e-x3" / "data" / "jp.nrsd.c2pa4cosplayer" / "logs"
            logs.mkdir(parents=True)
            noise = '{{"timestamp":"2026-12-13T11:{:02d}:00Z","level":"WARN","fields":{{"message":"cannot ask the OS for the network state; assume online and not metered {}","error_number":"NET-010"}},"target":"core_net::reach"}}'
            lines = [noise.format(i % 60, "x" * 60) for i in range(50)]
            lines.insert(20, '{"timestamp":"2026-12-13T11:10:00Z","level":"ERROR","fields":{"message":"capture import refused","error_number":"CAS-012"},"target":"app_client::osbridge"}')
            (logs / "app.log").write_text("\n".join(lines) + "\n", encoding="utf-8")
            r = subprocess.run([sys.executable, tool, d], capture_output=True, text=True, env=env)
            errors = next(n for n in r.stdout.splitlines() if " errors::" in n)
            self.assertIn("capture import refused", errors)
            self.assertIn("×50 ", errors)

    def test_e2e_postmortem_groups_the_log_too(self):
        # 決め53：記録の末尾の注記も同じ行を回数つきで1つにまとめ、繰り返しに埋もれた一度きりの行が上限の内に入る
        tool = str(ROOT / "tools/e2e_postmortem.py")
        env = {**os.environ, "GITHUB_ACTIONS": "true"}
        env.pop("LOCALAPPDATA", None)
        with tempfile.TemporaryDirectory() as d:
            logs = Path(d) / "c2pa4cosplayer-e2e-x4" / "data" / "jp.nrsd.c2pa4cosplayer" / "logs"
            logs.mkdir(parents=True)
            noise = '{"level":"WARN","fields":{"message":"IO error A connection attempt failed because the connected party did not properly respond after a period of time (os error 10060)"},"target":"mainline::rpc::socket"}'
            lines = [noise] * 100
            lines.insert(10, '{"level":"INFO","fields":{"message":"main window created"},"target":"app_tauri"}')
            (logs / "app.log").write_text("\n".join(lines) + "\n", encoding="utf-8")
            r = subprocess.run([sys.executable, tool, d], capture_output=True, text=True, env=env)
            log = next(n for n in r.stdout.splitlines() if " log::" in n)
            self.assertIn("main window created", log)
            self.assertIn("×100 ", log)

    def test_e2e_postmortem_keeps_distinct_lines_apart(self):
        # 決め53 の SM4：水準と文の無い JSON の行は字が同じ物だけまとめる（違う行を1つにして消さない）
        tool = str(ROOT / "tools/e2e_postmortem.py")
        env = {**os.environ, "GITHUB_ACTIONS": "true"}
        env.pop("LOCALAPPDATA", None)
        with tempfile.TemporaryDirectory() as d:
            logs = Path(d) / "c2pa4cosplayer-e2e-x5" / "data" / "jp.nrsd.c2pa4cosplayer" / "logs"
            logs.mkdir(parents=True)
            lines = ['{"app_version":"0.1.0"}', '{"step":"one"}', '{"step":"two"}', "plain", "plain"]
            (logs / "app.log").write_text("\n".join(lines) + "\n", encoding="utf-8")
            r = subprocess.run([sys.executable, tool, d], capture_output=True, text=True, env=env)
            log = next(n for n in r.stdout.splitlines() if " log::" in n)
            self.assertIn('{"step":"one"}', log)
            self.assertIn('{"step":"two"}', log)
            self.assertIn("×2 plain", log)
            self.assertNotIn("×3 ", log)

    def test_known_red_annotates_through_a_windows_code_page(self):
        # 決め54：Windows の Python はパイプへの出力を ANSI のコードページで書く。日本語の題の注記で落ちず、UTF-8 で出す
        tool = str(ROOT / "tools/known_red.py")
        env = {**os.environ, "GITHUB_ACTIONS": "true", "PYTHONIOENCODING": "cp1252"}
        log = [
            "[0-0] RUNNING in tauri - file:///D:/a/c2pa4cosplayer/c2pa4cosplayer/ui/e2e/specs/01_first_run.e2e.ts",
            "[0-0] Error: session not created: DevToolsActivePort file doesn't exist",
            "[0-0] FAILED in tauri - file:///D:/a/c2pa4cosplayer/c2pa4cosplayer/ui/e2e/specs/01_first_run.e2e.ts",
            '"spec" Reporter:',
            "[tauri Windows #0-0] » ui/e2e/specs/01_first_run.e2e.ts",
            "[tauri Windows #0-0] 流れ1 初めての起動",
            "[tauri Windows #0-0] 1) 流れ1 初めての起動 同意から身元の登録まで",
            "[tauri Windows #0-0] session not created: DevToolsActivePort file doesn't exist",
            "known_red-exit: 1",
        ]
        with tempfile.TemporaryDirectory() as d:
            p = Path(d) / "e2e.log"
            p.write_text("\n".join(log) + "\n", encoding="utf-8")
            r = subprocess.run([sys.executable, tool, str(p)], capture_output=True, env=env)
            out = r.stdout.decode("utf-8")
            self.assertEqual(r.returncode, 1, r.stderr.decode("utf-8", "replace"))
            self.assertIn("::error title=UNEXPECTED RED", out)
            self.assertIn("流れ1 初めての起動", out)

    def test_e2e_postmortem_prints_through_a_windows_code_page(self):
        # 決め54：記録の日本語（利用者のフォルダーの名など）を注記に出しても落ちない
        tool = str(ROOT / "tools/e2e_postmortem.py")
        env = {**os.environ, "GITHUB_ACTIONS": "true", "PYTHONIOENCODING": "cp1252"}
        env.pop("LOCALAPPDATA", None)
        with tempfile.TemporaryDirectory() as d:
            logs = Path(d) / "c2pa4cosplayer-e2e-x6" / "data" / "jp.nrsd.c2pa4cosplayer" / "logs"
            logs.mkdir(parents=True)
            line = '{"level":"ERROR","fields":{"message":"export failed","path":"/home/利用者/写真"},"target":"app_client"}'
            (logs / "app.log").write_text(line + "\n", encoding="utf-8")
            r = subprocess.run([sys.executable, tool, d], capture_output=True, env=env)
            out = r.stdout.decode("utf-8")
            self.assertEqual(r.returncode, 0, r.stderr.decode("utf-8", "replace"))
            log = next(n for n in out.splitlines() if " log::" in n)
            self.assertIn("/home/利用者/写真", log)

    def test_e2e_postmortem_reads_the_app_folder_outside_the_home(self):
        # 決め49：Windows の殻は Known Folder の LOCALAPPDATA に書く（wdio の環境変数は効かない）。その置き場も調べる
        tool = str(ROOT / "tools/e2e_postmortem.py")
        with tempfile.TemporaryDirectory() as d, tempfile.TemporaryDirectory() as local:
            logs = Path(local) / "jp.nrsd.c2pa4cosplayer" / "logs"
            logs.mkdir(parents=True)
            (logs / "app.log").write_text('{"level":"ERROR","fields":{"message":"webview creation failed"}}\n', encoding="utf-8")
            env = {**os.environ, "GITHUB_ACTIONS": "true", "LOCALAPPDATA": local}
            r = subprocess.run([sys.executable, tool, d], capture_output=True, text=True, env=env)
            self.assertEqual(r.returncode, 0)
            notes = [line for line in r.stdout.splitlines() if line.startswith("::error ")]
            self.assertEqual(len(notes), 3, r.stdout)
            errors = next(n for n in notes if " errors::" in n)
            self.assertIn("E2E POSTMORTEM jp.nrsd.c2pa4cosplayer errors", errors)
            self.assertIn("webview creation failed", errors)

    def test_known_red_fits_annotations_in_4000_bytes(self):
        # 決め47：注記の文は 4,096バイトで切れるので、先頭の数行と末尾を残して 4,000バイトに収める
        kr = load("known_red")
        body = "".join(f"行 {i} {'あ' * 80}\n" for i in range(60))
        log = (
            "     Running unittests src/lib.rs (dev/src/target/debug/deps/repo_check-1234abcd)\n"
            "test tests_tools::tools_unit_tests_pass ... FAILED\n\nfailures:\n\n"
            "---- tests_tools::tools_unit_tests_pass stdout ----\n"
            "thread 'tests_tools::tools_unit_tests_pass' (1) panicked at repo-check/src/tests_tools.rs:20:5:\n"
            + body
            + "FAIL: test_last (test_ci.FirstCiRun.test_last)\n\nfailures:\n    tests_tools::tools_unit_tests_pass\n"
        )
        code, out = run_known_red(kr, log, github=True)
        note = next(line for line in out.splitlines() if line.startswith("::error "))
        text = note.split("::", 2)[2].replace("%0A", "\n").replace("%0D", "\r").replace("%25", "%")
        self.assertLessEqual(len(text.encode("utf-8")), 4000)
        self.assertIn("panicked at repo-check/src/tests_tools.rs:20:5", text)
        self.assertIn("FAIL: test_last (test_ci.FirstCiRun.test_last)", text)

    def test_known_red_drops_tauri_service_window_warnings(self):
        # 決め47：worker の行から tauri-service の窓の状態の WARN と stack を除き、末尾の誤りを残す
        kr = load("known_red")
        warn = (
            "[0-4] 2026-12-13T10:10:53.413Z WARN tauri-service:window: Failed to get window states: "
            "Error: Direct eval HTTP error: 404 Not Found\n"
            "[0-4]     at DirectEvalClient.eval (/w/ui/node_modules/@wdio/tauri-service/dist/esm/index.js:2878:19)\n"
            "[0-4]     at async getWindowStates (/w/ui/node_modules/@wdio/tauri-service/dist/esm/index.js:3050:24)\n"
        )
        log = (
            "[0-4] RUNNING in tauri - file:///w/ui/e2e/specs/05_capture.e2e.ts\n"
            + warn * 40
            + '[0-4] Error in "流れ5 拡張からの受け渡し.帯から G-14 に入る"\n'
            "[0-4] 2026-12-13T10:10:55.527Z ERROR webdriver: WebDriverError: Request failed with error code UND_ERR_SOCKET\n"
            "[0-4] FAILED in tauri - file:///w/ui/e2e/specs/05_capture.e2e.ts\n"
            "known_red-exit: 1\n"
        )
        code, out = run_known_red(kr, log, github=True)
        note = next(line for line in out.splitlines() if line.startswith("::error "))
        self.assertIn("UND_ERR_SOCKET", note)
        self.assertIn("Error in", note)
        self.assertNotIn("Direct eval", note)

    def test_macos_jobs_pack_the_update_tarball(self):
        # 決め68（P-12 の決め15、第9章 DD-9-4）：CI の包みはファイルの許しを保たないので、公証済みの .app から CI で固める
        for wf in ("release.yml", "preview.yml"):
            steps = steps_of(workflows()[wf]["jobs"]["build"])
            st = [s for s in steps if "-p app-operator -- app-tar" in str(s.get("run", ""))]
            self.assertEqual([s.get("if") for s in st], ["matrix.name == 'macos'"], wf)
            self.assertIn("_aarch64.app.tar.gz", st[0]["run"], wf)
        att = next(s for s in steps_of(workflows()["release.yml"]["jobs"]["build"]) if "attest-build-provenance" in str(s.get("uses", "")))
        self.assertIn("*.app.tar.gz", att["with"]["subject-path"])

    def test_release_and_preview_notarize_the_dmg(self):
        # 決め71（第9章 3.1）：bundler は .app だけを公証して staple し、DMG は署名だけ。DMG の公証と staple は組み立ての後、
        # 集める段の前（staple は DMG を変えるので、集め・出どころの証明・SHA256SUMS より前）
        for wf in ("release.yml", "preview.yml"):
            steps = steps_of(workflows()[wf]["jobs"]["build"])
            runs = [str(s.get("run", "")) for s in steps]
            build = next(i for i, r in enumerate(runs) if "cargo tauri build" in r)
            collect = next(i for i, r in enumerate(runs) if "tools/collect_dist.sh" in r)
            nt = [i for i, r in enumerate(runs) if "tools/notarize_dmg.sh" in r]
            self.assertEqual(len(nt), 1, wf)
            self.assertTrue(build < nt[0] < collect, f"{wf}: {build} {nt[0]} {collect}")
            s = steps[nt[0]]
            # 公証は Developer ID の資格がある時だけ（P-10 の段1設計 決め109 の (b)）
            self.assertEqual(s.get("if"), "matrix.name == 'macos' && steps.signing.outputs.mode == 'developer-id'", wf)
            self.assertEqual(set(s.get("env", {})), {"APPLE_API_KEY", "APPLE_API_ISSUER"}, wf)

    def test_onnx_round_trip_runs_on_a_cpu_without_avx(self):
        # 決め83・84：x86-64-v3 の要件の前提を確かめる。qemu の user mode の CPU の型 Westmere（AVX なし）を cargo の runner に
        # 置き、同梱の ONNX ランタイムで core-mark の埋めと読みを流す。ubuntu-26.04 の runner は系の部品が x86-64-v3 の変種
        # （runner-images #15409）で、その上では始める時に落ちるので、配る物を組むのと同じ 22.04 の容器の job で流す
        jobs = workflows()["ci.yml"]["jobs"]
        test_runs = [str(s.get("run", "")) for s in steps_of(jobs["test"])]
        self.assertFalse(any("qemu" in r for r in test_runs), test_runs)
        job = jobs["cpu-baseline"]
        self.assertEqual(job.get("container"), "ubuntu:22.04")
        steps = steps_of(job)
        runs = [str(s.get("run", "")) for s in steps]
        self.assertTrue(any("/tmp/apt_get.sh" in r and "qemu-user" in r for r in runs), runs)
        self.assertTrue(any("tools/fetch_onnxruntime.sh" in r for r in runs), runs)
        q = [s for s in steps if 'CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER="qemu-x86_64 -cpu Westmere"' in str(s.get("run", ""))]
        self.assertEqual(len(q), 1, runs)
        self.assertIn("cargo test --manifest-path dev/src/Cargo.toml -p core-mark --lib roundtrip_small_image", q[0]["run"])
        self.assertIn("python3 tools/known_red.py", q[0]["run"])
        # 決め85：要件の x86-64-v2 の確かめ（core-mark の cpu）を、持つ型（Westmere）で真、持たない型（core2duo）で偽
        run = q[0]["run"]
        self.assertIn(
            'CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER="qemu-x86_64 -cpu Westmere" NRSD_EXPECT_CPU_V2=1 '
            "cargo test --manifest-path dev/src/Cargo.toml -p core-mark --lib cpu_level_matches_the_expectation",
            run,
        )
        self.assertIn(
            'CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER="qemu-x86_64 -cpu core2duo" NRSD_EXPECT_CPU_V2=0 '
            "cargo test --manifest-path dev/src/Cargo.toml -p core-mark --lib cpu_level_matches_the_expectation",
            run,
        )

    def test_core_mark_tests_run_on_windows_and_macos(self):
        # 決め72：test の job は Linux だけで、core-mark の試験（macOS の Mach-O の署名の読みを Apple の codesign と突き合わせる
        # 試験を含む。core-mark の段1設計 決め22）は Windows・macOS で流れていなかった。pixels の job で Windows・macOS にだけ流す
        steps = steps_of(workflows()["ci.yml"]["jobs"]["pixels"])
        st = [s for s in steps if "-p core-mark" in str(s.get("run", ""))]
        self.assertEqual(len(st), 1, st)
        self.assertEqual(st[0].get("if"), "runner.os != 'Linux'")
        self.assertEqual(st[0].get("shell"), "bash")
        self.assertIn("python3 tools/known_red.py mark-test.log", st[0]["run"])
        # 空いている記憶を Windows・macOS で読む試験も同じ段で流す（core-work の段1設計 決め64）
        self.assertIn("-p core-work --lib available_memory_is_read_on_this_os", st[0]["run"])
        # 取り外せる媒体の検出の口も同じ段で流す（core-backup の段1設計 決め53）
        self.assertIn("-p core-backup --lib detect_removable_runs_on_this_os", st[0]["run"])
        # 異常検出の minidump を本物の子で書く試験も同じ段で流す（core-common の段1設計 決め51）
        self.assertIn("-p core-common --lib live_dump_writes_a_minidump", st[0]["run"])
        # Windows の長いパスの置き換えも同じ段で（core-common の段1設計 決め53）
        self.assertIn("-p core-common --lib long_path_replace_on_this_os", st[0]["run"])
        # 本当に落ちた時の報告（落ちる役を起こす）も同じ段で（core-common の段1設計 決め54）
        self.assertIn("-p core-common --lib os_crash_writes_a_minidump", st[0]["run"])
        # OS の表示の言語の口（Windows の FFI。app-client の段1設計 決め143）も同じ段で
        self.assertIn("-p app-client --test os_lang", st[0]["run"])
        # 更新を入れ替えられない場所（macOS の読むだけの mount と DMG。app-client の段1設計 決め144）も同じ段で
        self.assertIn("-p app-client --test os_location", st[0]["run"])
        # OS の本人の確かめの可否の問い（窓を出さない。core-identity の段1設計 決め45）も同じ段で
        self.assertIn("-p core-identity --lib probe_answers_without_a_dialog", st[0]["run"])
        # Windows・macOS の網の口の試験も同じ段で流す（core-net の段1設計 決め22）
        self.assertIn("-p core-net --lib platform_watch_and_state_on_this_os", st[0]["run"])
        # OS のごみ箱へ移す試験も同じ段で流す（本物のごみ箱に触るので既定では流さない。core-case の段1設計 決め58）
        self.assertIn(
            "-p core-case --lib os_trash_moves_a_folder_on_this_os -- --ignored", st[0]["run"]
        )
        # OS の鍵保管の書き・読み・消しも同じ段で（本物の鍵保管に触るので既定では流さない。core-identity の決め44）
        self.assertIn(
            "-p core-identity --lib os_keystore_round_trip_on_this_os -- --ignored", st[0]["run"]
        )

    def test_workflows_do_not_pipe_downloads_into_a_shell(self):
        # 決め65：取った台本を直に流す形は版も中身も固定しない（OpenSSF Scorecard の Pinned-Dependencies）
        for wf, d in workflows().items():
            for name, job in d["jobs"].items():
                for s in steps_of(job):
                    self.assertIsNone(re.search(r"\|\s*(sudo\s+)?(bash|sh)\b", str(s.get("run", ""))), f"{wf} {name}")
        runs = "\n".join(str(s.get("run", "")) for s in steps_of(workflows()["pages.yml"]["jobs"]["tuf"]))
        self.assertIn('tools/fetch_ossutil.sh "$RUNNER_TEMP/ossutil"', runs)

    def test_perf_frees_runner_disk_before_the_tests(self):
        # 決め61：T-P-06 は原本 5GiB と控え約 5GiB を持つ。標準の runner の SSD は 14GB（説明書）なので使わない道具を消す
        steps = [str(s.get("run", "")) for s in steps_of(workflows()["perf.yml"]["jobs"]["perf"])]
        free = next(i for i, r in enumerate(steps) if "rm -rf" in r)
        test = next(i for i, r in enumerate(steps) if "--test perf" in r)
        self.assertLess(free, test)
        for p in ("/usr/local/lib/android", "/usr/share/dotnet", "/usr/local/.ghcup"):
            self.assertIn(p, steps[free].split())

    def test_perf_reports_failures_and_values_as_annotations(self):
        # P-10 の決め108：perf の最初の流れは注記が「exit code 101」だけで、落ちた試験と測った秒を読めなかった。
        # ci.yml の試験の段と同じく終了の値を記録に書き、測った秒（perf: の行）を注記に出し、known_red.py が一覧に無い赤を
        # 注記にして落とす。取り出しと上げは落ちても流す
        steps = steps_of(workflows()["perf.yml"]["jobs"]["perf"])
        runs = [str(s.get("run", "")) for s in steps]
        test = next(i for i, r in enumerate(runs) if "--test perf" in r)
        self.assertIn("known_red-exit", runs[test])
        self.assertIn("tee perf.log", runs[test])
        notice = next(i for i, r in enumerate(runs) if "::notice title=perf::" in r)
        # --nocapture・1本ずつでは、試験の名の後ろに同じ行で perf: が続く（`test t_p_03_… ... perf: …`）ので、行の頭で
        # 絞らず perf: から後を取る（P-10 の決め108 の (396)。手元の記録で見た）
        self.assertIn("grep -o 'perf: .*' perf.log", runs[notice])
        self.assertNotIn("'^perf:'", runs[notice])
        red = next(i for i, r in enumerate(runs) if "tools/known_red.py perf.log" in r)
        self.assertLess(test, notice)
        self.assertLess(notice, red)
        self.assertIn("always()", str(steps[notice].get("if", "")))
        upload = next(s for s in steps if "upload-artifact" in str(s.get("uses", "")))
        self.assertIn("always()", str(upload.get("if", "")))

    def test_perf_runs_on_feature_branches_when_its_definition_changes(self):
        # P-10 の決め107：定時と手で起こす道は既定の枝の物だけなので、性能の試験の定めか試験を変えた feat の枝の push でも
        # 流す（WP-10 の閉じる試験を合流の前に見る）。ふつうの push では流さない
        pf = workflows()["perf.yml"]
        on = pf.get("on", pf.get(True))
        push = on.get("push") or {}
        self.assertEqual(push.get("branches"), ["feat/**"])
        self.assertEqual(
            sorted(push.get("paths") or []),
            [".github/workflows/perf.yml", "dev/src/app-client/tests/perf.rs"],
        )
        self.assertIn("schedule", on)
        self.assertIn("workflow_dispatch", on)

    def test_container_jobs_that_pip_install_have_pip(self):
        # 決め60：ubuntu:22.04 の容器は apt の python3（--no-install-recommends）だけでは pip を持たない
        for wf, d in workflows().items():
            for name, job in d["jobs"].items():
                if not job.get("container"):
                    continue
                steps = steps_of(job)
                pip = [s for s in steps if "pip install" in str(s.get("run", "")) and "!= 'linux'" not in str(s.get("if", ""))]
                if not pip:
                    continue
                apt = " ".join(str(s.get("run", "")) for s in steps if "/tmp/apt_get.sh" in str(s.get("run", "")))
                self.assertIn("python3-pip", apt.split(), f"{wf} {name}")

    def test_windows_builds_use_a_batch_runner(self):
        # 決め59：tauri-cli は runner を直に起こすので、Windows では .sh を起こせない（.bat は cmd.exe を通して起こせる）
        for wf in ("release.yml", "preview.yml"):
            steps = steps_of(workflows()[wf]["jobs"]["build"])
            build = next(str(s.get("run", "")) for s in steps if "cargo tauri build" in str(s.get("run", "")))
            self.assertIn('= windows ]; then RUNNER=../../../tools/cargo_auditable_runner.bat', build, wf)
            self.assertIn('--runner "$RUNNER"', build, wf)
        bat = (ROOT / "tools/cargo_auditable_runner.bat").read_text(encoding="utf-8")
        self.assertIn("cargo auditable %*", bat)
        # 見出しの字句をそのまま書くと reuse がこのファイルの見出しと読むので割る
        self.assertIn("SPDX-License-" + "Identifier: Apache-2.0", bat)

    def test_release_sbom_names_without_a_path_and_moves_it(self):
        # 決め58：cargo-cyclonedx 0.5.10 は --override-filename に「/」を断り、crate のフォルダーに <名>.json を書く
        runs = "\n".join(str(s.get("run", "")) for s in steps_of(workflows()["release.yml"]["jobs"]["build"]))
        names = re.findall(r'--override-filename\s+"?([^"\s)]+)', runs)
        self.assertTrue(names, runs)
        self.assertTrue(all("/" not in n for n in names), names)
        self.assertRegex(runs, r'mv "dev/src/app-tauri/sbom-rust-\$\{\{ matrix\.name \}\}\.json" "dist/\$V/"')

    def test_release_sbom_drops_machine_paths_and_records_the_vendored_crate(self):
        # 決め98：cargo-cyclonedx は path の部品に組む機械の道（file://）を書くので、移した後に repo の URL と commit の道に替え、
        # 直した写しに pedigree を足す（tools/sbom_local.py。替えた後に file:// が残れば落ちる）
        sbom = next(str(s["run"]) for s in steps_of(workflows()["release.yml"]["jobs"]["build"]) if "cargo cyclonedx" in str(s.get("run", "")))
        cmd = ('python3 tools/sbom_local.py "dist/$V/sbom-rust-${{ matrix.name }}.json" '
               '--repo "${{ github.server_url }}/${{ github.repository }}" --commit "${{ github.sha }}" --top dev/src/app-tauri')
        self.assertIn(cmd, sbom)
        self.assertLess(sbom.index('mv "dev/src/app-tauri/sbom-rust-'), sbom.index(cmd))

    def test_ci_dist_builds_the_three_os_distributables(self):
        # 決め57：第17稿 1.1 の1（3つの OS の配布物が CI で組める）と試験の設計書 04 の E-3（Windows・macOS の L5）
        job = workflows()["ci.yml"]["jobs"]["dist"]
        include = job["strategy"]["matrix"]["include"]
        self.assertEqual([(m["name"], m["os"]) for m in include], [("linux", "ubuntu-latest"), ("windows", "windows-latest"), ("macos", "macos-latest")])
        self.assertIn("ubuntu:22.04", str(job["container"]))
        self.assertIn("matrix.name == 'linux'", str(job["container"]))
        steps = steps_of(job)
        runs = "\n".join(str(s.get("run", "")) for s in steps)
        # 集める処理は台本に1つ（決め62）。3つの workflow が呼ぶ
        script = (ROOT / "tools/collect_dist.sh").read_text(encoding="utf-8")
        for form in ("*.exe", "*.dmg", "*.AppImage"):
            self.assertIn(form, script)
        for wf, jb in (("ci.yml", "dist"), ("release.yml", "build"), ("preview.yml", "build")):
            text = "\n".join(str(s.get("run", "")) for s in steps_of(workflows()[wf]["jobs"][jb]))
            self.assertIn("tools/collect_dist.sh", text, wf)
        self.assertIn("APP=--app", runs)
        minos = [s for s in steps if "check_macos_minos.sh" in str(s.get("run", ""))]
        self.assertEqual([s.get("if") for s in minos], ["matrix.name == 'macos'"])
        for needle in ("/tmp/apt_get.sh", "tauri-driver@2.0.6", "xvfb-run"):
            hits = [s for s in steps if needle in str(s.get("run", ""))]
            self.assertTrue(hits, needle)
            self.assertTrue(all(s.get("if") == "matrix.name == 'linux'" for s in hits), needle)

    def test_e2e_jobs_run_the_postmortem_on_failure(self):
        # 決め45：e2e と dist の job は known_red の段が落ちた時に調べの道具を流す
        for job in ("e2e", "dist"):
            steps = steps_of(workflows()["ci.yml"]["jobs"][job])
            i = max(k for k, s in enumerate(steps) if "tools/known_red.py" in str(s.get("run", "")))
            after = steps[i + 1]
            # dist で e2e を流すのは Linux だけ（AppImage の L4）なので、調べも Linux だけ（決め69）
            want = "failure() && matrix.name == 'linux'" if job == "dist" else "failure()"
            self.assertEqual(after.get("if"), want, job)
            self.assertIn("tools/e2e_postmortem.py", str(after.get("run", "")), job)

    def test_appimage_containers_install_xdg_utils(self):
        # 決め48：deep link を持つアプリの AppImage は組む機械の /usr/bin/xdg-mime を写す（tauri-bundler）。容器には無い
        for wf, job in (("ci.yml", "dist"), ("release.yml", "build"), ("preview.yml", "build")):
            runs = [str(s.get("run", "")) for s in steps_of(workflows()[wf]["jobs"][job])]
            apt = [r for r in runs if "/tmp/apt_get.sh" in r and "libwebkit2gtk-4.1-dev" in r]
            self.assertTrue(apt, f"{wf} {job}")
            self.assertTrue(all(re.search(r"\bxdg-utils\b", r) for r in apt), f"{wf} {job}")

    def test_pixels_compare_runs_every_image_with_a_pinned_pillow(self):
        # 決め46：比べの job は版を固定した Pillow で、全部の画像を比べてから成否を返す
        runs = [str(s.get("run", "")) for s in steps_of(workflows()["ci.yml"]["jobs"]["pixels-compare"])]
        self.assertTrue(any("pillow==13.0.0" in r for r in runs), runs)
        cmp = next(r for r in runs if "tools/pixel_diff.py" in r)
        self.assertNotIn("set -e", cmp)
        self.assertIn("exit $rc", cmp)

    def test_pixels_compare_allows_the_fuzz_of_the_watermark(self):
        # 決め50：透かしの推論の浮動小数の違いを JPEG が広げる分を、差の最大2・1を超える画素0.1%以下で許す（第1章 14.2 の5）
        runs = [str(s.get("run", "")) for s in steps_of(workflows()["ci.yml"]["jobs"]["pixels-compare"])]
        cmp = next(r for r in runs if "tools/pixel_diff.py" in r)
        self.assertIn("--max 2 --over 1 --share 0.001", cmp)


# 署名の形を決める秘密の組（手順書 01 の environment `release` の秘密。P-10 の段1設計 決め109 の (a)）
SIGNING_SECRETS = {
    "signed": ("AZURE_CLIENT_ID", "AZURE_TENANT_ID", "AZURE_SUBSCRIPTION_ID", "NRSD_ARTIFACT_SIGNING_ACCOUNT", "NRSD_CERTIFICATE_PROFILE"),
    "developer-id": ("APPLE_CERTIFICATE_P12", "APPLE_CERTIFICATE_PASSWORD", "APPLE_SIGNING_IDENTITY", "APPLE_TEAM_ID", "APPLE_API_KEY_BASE64", "APPLE_API_KEY", "APPLE_API_ISSUER"),
    "self-signed": ("NRSD_MACOS_SELF_SIGNED_P12", "NRSD_MACOS_SELF_SIGNED_PASSWORD", "NRSD_MACOS_SELF_SIGNED_IDENTITY"),
}
SECRET_VALUE = "s3cr3t-value"


class SigningMode(unittest.TestCase):
    """資格がある時だけ署名する（第9章 DD-9-1・3.1。P-10 の段1設計 決め109、段2設計 (410) の項1〜4）。"""

    def setUp(self):
        self.sm = load("signing_mode")

    @staticmethod
    def env(*names):
        return {n: SECRET_VALUE for n in names}

    def test_groups_are_the_workflow_secrets(self):
        self.assertEqual(dict(self.sm.GROUPS["windows"]), {"signed": SIGNING_SECRETS["signed"]})
        self.assertEqual(dict(self.sm.GROUPS["macos"]), {k: SIGNING_SECRETS[k] for k in ("developer-id", "self-signed")})
        # 先に見る組が勝つ（Developer ID と自己署名が両方在れば Developer ID）
        self.assertEqual([m for m, _ in self.sm.GROUPS["macos"]], ["developer-id", "self-signed"])

    def test_windows_signs_only_with_the_whole_group(self):
        w = SIGNING_SECRETS["signed"]
        self.assertEqual(self.sm.decide("windows", self.env(*w)), ("signed", None))
        self.assertEqual(self.sm.decide("windows", {}), ("unsigned", None))
        # GitHub は置いていない秘密を空の字にする。空は無いのと同じ
        self.assertEqual(self.sm.decide("windows", {n: "" for n in w}), ("unsigned", None))
        mode, err = self.sm.decide("windows", self.env(*w[:2]))
        self.assertIsNone(mode)
        self.assertIn("NRSD_CERTIFICATE_PROFILE", err)
        self.assertNotIn(SECRET_VALUE, err)

    def test_macos_prefers_developer_id_then_self_signed_then_adhoc(self):
        d, s = SIGNING_SECRETS["developer-id"], SIGNING_SECRETS["self-signed"]
        self.assertEqual(self.sm.decide("macos", self.env(*d)), ("developer-id", None))
        self.assertEqual(self.sm.decide("macos", self.env(*d, *s)), ("developer-id", None))
        self.assertEqual(self.sm.decide("macos", self.env(*s)), ("self-signed", None))
        self.assertEqual(self.sm.decide("macos", {}), ("adhoc", None))
        # 組の一部だけは誤り。Developer ID の一部は、自己署名の組が全部在っても止める（公証しない DMG を黙って作らない）
        mode, err = self.sm.decide("macos", self.env(*d[:3], *s))
        self.assertIsNone(mode)
        self.assertIn("APPLE_API_ISSUER", err)
        mode, err = self.sm.decide("macos", self.env(s[0]))
        self.assertIsNone(mode)
        self.assertIn("NRSD_MACOS_SELF_SIGNED_IDENTITY", err)
        self.assertNotIn(SECRET_VALUE, err)

    def test_command_writes_the_output_and_the_env(self):
        names = {n for v in SIGNING_SECRETS.values() for n in v}
        base = {k: v for k, v in os.environ.items() if k not in names}
        with tempfile.TemporaryDirectory() as d:
            out, env_file = Path(d) / "out", Path(d) / "env"
            env = {**base, "GITHUB_OUTPUT": str(out), "GITHUB_ENV": str(env_file)}
            cmd = [sys.executable, str(ROOT / "tools" / "signing_mode.py"), "macos"]
            r = subprocess.run(cmd, env=env, capture_output=True, text=True, encoding="utf-8")
            self.assertEqual(r.returncode, 0, r.stderr)
            self.assertIn("mode=adhoc", out.read_text(encoding="utf-8").splitlines())
            self.assertIn("C2PA4COSPLAYER_SIGNING_MACOS=adhoc", env_file.read_text(encoding="utf-8").splitlines())
            r = subprocess.run(cmd, env={**env, "APPLE_TEAM_ID": SECRET_VALUE}, capture_output=True, text=True, encoding="utf-8")
            self.assertEqual(r.returncode, 1)
            self.assertIn("::error title=署名::", r.stdout)
            self.assertNotIn(SECRET_VALUE, r.stdout + r.stderr)

    def test_release_and_preview_choose_the_signing_steps_by_the_mode(self):
        every = {n for v in SIGNING_SECRETS.values() for n in v}
        when = lambda mode, os_name: f"matrix.name == '{os_name}' && steps.signing.outputs.mode == '{mode}'"  # noqa: E731
        for wf in ("release.yml", "preview.yml"):
            steps = steps_of(workflows()[wf]["jobs"]["build"])
            sig = [s for s in steps if s.get("id") == "signing"]
            self.assertEqual(len(sig), 1, wf)
            self.assertEqual(sig[0].get("if"), "matrix.name != 'linux'", wf)
            self.assertIn("python3 tools/signing_mode.py ${{ matrix.name }}", sig[0]["run"], wf)
            self.assertEqual(set(sig[0]["env"]), every, wf)
            first = steps.index(sig[0])
            for s in steps:
                if "steps.signing.outputs.mode" in str(s.get("if", "")):
                    self.assertGreater(steps.index(s), first, f"{wf}: {s.get('name') or s.get('uses')}")
            self.assertEqual([s.get("if") for s in steps if str(s.get("uses", "")).startswith("azure/login@")], [when("signed", "windows")], wf)
            self.assertEqual([s.get("if") for s in steps if s.get("name") == "SignTool と Artifact Signing の dlib"], [when("signed", "windows")], wf)
            imports = {s.get("if"): s["with"]["p12-file-base64"] for s in steps if str(s.get("uses", "")).startswith("apple-actions/import-codesign-certs@")}
            self.assertEqual(
                imports,
                {when("developer-id", "macos"): "${{ secrets.APPLE_CERTIFICATE_P12 }}", when("self-signed", "macos"): "${{ secrets.NRSD_MACOS_SELF_SIGNED_P12 }}"},
                wf,
            )
            self.assertEqual([s.get("if") for s in steps if "AuthKey.p8" in str(s.get("run", ""))], [when("developer-id", "macos")], wf)
            # 組み立ての段：Tauri の名の Apple の環境変数は置かない（空でも在ると読まれる。P-9 の段2設計 (410) の (i)(ii)）
            build = next(s for s in steps if "cargo tauri build" in str(s.get("run", "")))
            self.assertEqual(sorted(k for k in build.get("env", {}) if k.startswith("APPLE_")), [], wf)
            self.assertEqual(build["env"].get("NRSD_SIGNING_MODE"), "${{ steps.signing.outputs.mode }}", wf)
            for overlay in ("tauri.windows-unsigned.conf.json", "tauri.macos-adhoc.conf.json", "tauri.macos-selfsigned.conf.json"):
                self.assertIn(overlay, build["run"], f"{wf}: {overlay}")
            self.assertIn("$CONFIG", build["run"], wf)
            # macOS の /bin/bash は 3.2：配列を使わない（collect_dist.sh の注と同じ）
            self.assertNotIn("CONFIG=(", build["run"], wf)
            # case の語は環境変数で渡す（式を台本に直に埋めない。P-10 の段1設計 決め114 (b)）
            self.assertEqual(build["env"].get("NRSD_OS"), "${{ matrix.name }}", wf)
            self.assertIn('case "$NRSD_OS:$NRSD_SIGNING_MODE" in', build["run"], wf)
            self.assertNotIn('case "${{ matrix.name }}', build["run"], wf)

    def test_ci_dist_builds_the_no_credential_forms_and_checks_a_self_signed_signature(self):
        jobs = workflows()["ci.yml"]["jobs"]
        dist = jobs["dist"]
        self.assertEqual(dist.get("env", {}).get("C2PA4COSPLAYER_SIGNING_WINDOWS"), "unsigned")
        self.assertEqual(dist.get("env", {}).get("C2PA4COSPLAYER_SIGNING_MACOS"), "adhoc")
        steps = steps_of(dist)
        runs = [str(s.get("run", "")) for s in steps]
        build = next(r for r in runs if "cargo tauri build" in r)
        self.assertIn("tauri.windows-unsigned.conf.json", build)
        self.assertIn("tauri.macos-adhoc.conf.json", build)
        for wf, text in ((p.name, p.read_text(encoding="utf-8")) for p in WF.glob("*.yml")):
            self.assertNotIn("C2PA4COSPLAYER_DIST_UNSIGNED", text, wf)
        cert = [i for i, r in enumerate(runs) if "tools/macos_self_signed_cert.sh" in r]
        imp = [i for i, s in enumerate(steps) if str(s.get("uses", "")).startswith("apple-actions/import-codesign-certs@")]
        check = [i for i, r in enumerate(runs) if "C2PA4COSPLAYER_SIGNING_MACOS=self-signed" in r]
        self.assertEqual((len(cert), len(imp), len(check)), (1, 1, 1))
        real = next(i for i, r in enumerate(runs) if "python3 -m unittest tools.tests.test_dist" in r and "self-signed" not in r)
        self.assertTrue(real < cert[0] < imp[0] < check[0], (real, cert, imp, check))
        for i in (cert[0], imp[0], check[0]):
            self.assertEqual(steps[i].get("if"), "matrix.name == 'macos'")
        r = runs[check[0]]
        self.assertIn("tools.tests.test_dist.RealArtifacts.test_t_l5_05_signatures_present", r)
        self.assertIn("hdiutil create", r)
        self.assertIn("known_red.py selfsigned-test.log", r)
        self.assertNotIn("--options runtime", r)
        rel = next(s["uses"] for s in steps_of(workflows()["release.yml"]["jobs"]["build"]) if str(s.get("uses", "")).startswith("apple-actions/import-codesign-certs@"))
        self.assertEqual(steps[imp[0]]["uses"], rel)


class WorkflowLint(unittest.TestCase):
    """workflow の静的な確かめと、空のまま通らない比べ（P-10 の段1設計 決め114）。"""

    def test_lint_job_runs_actionlint_with_shellcheck(self):
        runs = [str(s.get("run", "")) for s in steps_of(workflows()["ci.yml"]["jobs"]["lint"])]
        sc = [i for i, r in enumerate(runs) if "tools/apt_get.sh" in r and "shellcheck" in r.split()]
        al = [i for i, r in enumerate(runs) if r.strip() == "tools/actionlint.sh"]
        self.assertEqual((len(sc), len(al)), (1, 1), runs)
        self.assertLess(sc[0], al[0])
        script = (ROOT / "tools" / "actionlint.sh").read_text(encoding="utf-8")
        self.assertIn("V=1.7.7", script)
        self.assertRegex(script, r"\nSHA=[0-9a-f]{64}\n")
        self.assertIn("sha256sum -c", script)
        self.assertIn("--severity=warning", script)
        self.assertIn(".github/workflows/*.yml", script)

    def test_pixels_compare_refuses_an_empty_or_uneven_set(self):
        # 第4章 3.5：写真1枚の SNS 用と受け渡し用と見本の札10枚。置き場の名の並びが3つの OS で同じで12枚以上
        run = next(str(s.get("run", "")) for s in steps_of(workflows()["ci.yml"]["jobs"]["pixels-compare"]) if "tools/pixel_diff.py" in str(s.get("run", "")))
        self.assertIn('-lt 12', run)
        self.assertIn('[ "$la" != "$lb" ]', run)
        self.assertIn('[ "$la" != "$lc" ]', run)
        self.assertNotIn("$(ls ", run)

    def test_appimage_host_packages_go_through_a_variable(self):
        runs = [str(s.get("run", "")) for s in steps_of(workflows()["ci.yml"]["jobs"]["appimage-2404"])]
        apt = next(r for r in runs if "tools/apt_get.sh" in r)
        self.assertIn("pkgs=$(awk", apt)
        self.assertNotIn("dbus $(awk", apt)


if __name__ == "__main__":
    sys.exit(unittest.main())
