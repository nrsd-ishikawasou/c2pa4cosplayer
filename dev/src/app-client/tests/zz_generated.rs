// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! T-L1-16（第17稿 5.1・5.7）：生成物の鮮度（`bindings_up_to_date`）と、全命令に fixture があること。
//! `zz_` は integration test の実行の順で最後に来るため（fixtures は他の試験が書く）。

use std::path::Path;

fn root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .unwrap()
}

/// 生成し直した3つが Git の物と同じ（違えば `cargo run -p app-client --features bindings --bin gen-bindings`）。
#[test]
fn bindings_up_to_date() {
    let g = app_client::bindings::generate().unwrap();
    for (rel, text) in [
        ("ui/src/lib/bindings.ts", &g.bindings_ts),
        ("dev/generated/commands.json", &g.commands_json),
        ("dev/generated/screens.json", &g.screens_json),
    ] {
        let on_disk = std::fs::read_to_string(root().join(rel)).unwrap_or_default();
        if on_disk != *text {
            let _ = std::fs::write(
                std::env::temp_dir().join(format!("gen_{}", rel.replace('/', "_"))),
                text,
            );
            let first = on_disk.lines().zip(text.lines()).position(|(a, b)| a != b);
            let a = first.and_then(|i| on_disk.lines().nth(i)).unwrap_or("");
            let b = first.and_then(|i| text.lines().nth(i)).unwrap_or("");
            panic!("{rel} が古い。gen-bindings で作り直す。最初に違う行 {first:?}:\n Git: {a}\n 生成: {b}");
        }
    }
}

/// 全命令に `dev/generated/fixtures/<命令>.json` がある（L1 の試験が書く）。
#[test]
fn all_commands_have_fixture() {
    let cj: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(root().join("dev/generated/commands.json")).unwrap(),
    )
    .unwrap();
    let dir = root().join("dev/generated/fixtures");
    let mut missing = Vec::new();
    for c in cj["commands"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        if !dir.join(format!("{name}.json")).exists() {
            missing.push(name.to_string());
        }
    }
    assert!(
        missing.is_empty(),
        "fixture の無い命令 {}: {missing:?}",
        missing.len()
    );
}
