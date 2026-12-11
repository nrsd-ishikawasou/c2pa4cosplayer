# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""P-10 骨格と CI の試験（段1設計 14）。workflow の形、deny.toml、dependabot、CHANGELOG、XLIFF の往復、文言の平易さ、known_red、release_version。
repo-check の `tools_unit_tests_pass`（cargo test）からも回る。PyYAML が要る。"""
import importlib.util
import json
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
                    for w in (a for a in args if not a.startswith("-")):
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
        for name in ("appimage_libs.sh", "lgpl_sources.sh", "reproducible_compare.sh", "verapdf_check.sh", "check_macos_minos.sh", "cargo_auditable_runner.sh"):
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


if __name__ == "__main__":
    sys.exit(unittest.main())
