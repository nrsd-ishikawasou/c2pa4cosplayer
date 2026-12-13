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
import subprocess
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path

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
    def test_the_seven_workflows_exist_and_parse(self):
        names = set(workflows())
        self.assertEqual(names, {"ci.yml", "release.yml", "pages.yml", "scorecard.yml", "codeql.yml", "preview.yml", "perf.yml"})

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
        self.assertIn("tauri.unsigned.conf.json", dist_runs)
        self.assertIn("C2PA4COSPLAYER_DIST", dist_runs)
        self.assertIn("APPIMAGE_EXTRACT_AND_RUN=1", dist_runs)
        self.assertIn("known_red.py dist-test.log dist-e2e.log", dist_runs)
        self.assertEqual(sorted(jobs["pixels"]["strategy"]["matrix"]["os"]), ["macos-latest", "ubuntu-latest", "windows-latest"])
        self.assertIn("pixel_diff.py --max 1", "\n".join(str(st.get("run", "")) for st in jobs["pixels-compare"]["steps"]))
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
        self.assertEqual(on["push"]["tags"], ["v*"])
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

    def test_pages_separates_tuf_online_from_the_pages_environment(self):
        pg = workflows()["pages.yml"]
        self.assertEqual(pg["jobs"]["tuf"]["environment"], "tuf-online")
        self.assertEqual(pg["jobs"]["deploy"]["environment"]["name"], "github-pages")
        self.assertEqual(pg["jobs"]["deploy"]["needs"], "tuf")
        on = pg.get("on", pg.get(True))
        self.assertIn("schedule", on, "3日ごと（timestamp の期限 7 日の半分）")
        self.assertIn("*/3", on["schedule"][0]["cron"])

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
                    "BSL-1.0", "NCSA", "bzip2-1.0.6", "MIT-0", "Unlicense", "CC0-1.0", "CDLA-Permissive-2.0"}
        self.assertEqual(set(deny["licenses"]["allow"]), expected)
        self.assertEqual(set(about["accepted"]), expected)
        self.assertEqual(deny["sources"]["allow-registry"], ["https://github.com/rust-lang/crates.io-index"])
        self.assertEqual(deny["sources"]["unknown-git"], "deny")
        self.assertEqual(deny["advisories"]["yanked"], "deny")

    def test_dependabot_covers_cargo_npm_and_actions_monthly(self):
        d = yaml.safe_load((ROOT / ".github" / "dependabot.yml").read_text(encoding="utf-8"))
        eco = {(u["package-ecosystem"], u["directory"]) for u in d["updates"]}
        self.assertEqual(eco, {("cargo", "/dev/src"), ("npm", "/ui"), ("npm", "/extension"), ("github-actions", "/")})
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


class I18nTools(unittest.TestCase):
    def test_xliff_roundtrip_is_exact_for_all_languages(self):
        x = load("xliff")
        self.assertEqual(x.roundtrip(), [])
        src = {"a.b": "こんにちは {name}", "n": 1}
        trg = {"a.b": "Hello {name}"}
        lang, back = x.import_xliff(x.export_xliff("en", src, trg))
        self.assertEqual((lang, back), ("en", {"a.b": "Hello {name}"}))

    def test_plain_language_passes_on_the_current_wording(self):
        pl = load("plain_language")
        self.assertEqual(pl.check(), [])
        self.assertEqual(pl.length("one two three", "en"), 3)
        self.assertEqual(pl.length("あいう。", "ja"), 4)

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
        for name in ("appimage_libs.sh", "lgpl_sources.sh", "reproducible_compare.sh", "verapdf_check.sh", "check_macos_minos.sh", "cargo_auditable_runner.sh", "fetch_onnxruntime.sh"):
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


class FirstCiRun(unittest.TestCase):
    """初めての CI の赤（P-10 の段1設計 決め28〜33）。記録の見本は rustc 1.98.1 の cargo test --no-fail-fast の出力の形。"""

    KNOWN = "repo-check::tests::no_unfilled_markers_in_readme_and_security"
    KNOWN_ONLY = (
        "     Running unittests src/lib.rs (dev/src/target/debug/deps/repo_check-1234abcd)\n\nrunning 2 tests\n"
        "test tests::no_unfilled_markers_in_readme_and_security ... FAILED\ntest tests::other ... ok\n\nfailures:\n\n"
        "---- tests::no_unfilled_markers_in_readme_and_security stdout ----\n\n"
        "thread 'tests::no_unfilled_markers_in_readme_and_security' (7) panicked at repo-check/src/tests.rs:1:1:\n"
        "error: an error line inside the captured output\n\n\nfailures:\n    tests::no_unfilled_markers_in_readme_and_security\n\n"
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
                apt = next(s for s in steps if "apt-get install" in str(s.get("run", "")))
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


if __name__ == "__main__":
    sys.exit(unittest.main())
