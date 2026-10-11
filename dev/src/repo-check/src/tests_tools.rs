// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 手順9：P-12 運営の道具と手順の試験（段1設計 5）。中身は `tools/tests/test_tools.py`（unittest）。Python 3.12 と PyYAML が要る（無ければ落ちる）。

use std::process::Command;

use crate::repo_root;

#[test]
fn tools_unit_tests_pass() {
    let out = Command::new("python3")
        .args(["-m", "unittest", "discover", "-s", "tools/tests", "-v"])
        // __pycache__ を作らない（reuse lint が未追跡のフォルダーの中の .pyc を数える）
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .current_dir(repo_root())
        .output()
        .expect("python3 が要る");
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// 手順書の索引が受ける節の表を持ち、各手順書に SPDX の見出しがある。
#[test]
fn runbooks_have_headers_and_are_indexed() {
    let root = repo_root();
    let index = std::fs::read_to_string(root.join("tools/README.md")).unwrap();
    let mut n = 0;
    for e in std::fs::read_dir(root.join("tools/runbooks")).unwrap() {
        let p = e.unwrap().path();
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        let s = std::fs::read_to_string(&p).unwrap();
        // 札の字句をそのまま書くと reuse が見出しと読むので割る。
        let tag = ["SPDX-License-", "Identifier: Apache-2.0"].concat();
        assert!(s.contains(&tag), "{name}");
        assert!(index.contains(&name), "{name} が索引に無い");
        n += 1;
    }
    assert_eq!(n, 11, "手順書は 00〜10 の11本");
}
