// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 境界の型の生成（全体実装設計書 第17稿 5.1。段1設計 20）。feature `bindings` の下だけ。
//! 使い方：`cargo run -p app-client --features bindings --bin gen-bindings -- <リポジトリの根>`（根を省けば `dev/src` の2つ上）。
//! 書く物：`ui/src/lib/bindings.ts`、`dev/generated/commands.json`、`dev/generated/screens.json`。

use std::path::{Path, PathBuf};

fn main() {
    let root = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../..")
                .canonicalize()
                .unwrap()
        });
    let out = app_client::bindings::generate().unwrap_or_else(|e| {
        eprintln!("gen-bindings: {e}");
        std::process::exit(1);
    });
    for (rel, text) in [
        ("ui/src/lib/bindings.ts", &out.bindings_ts),
        ("dev/generated/commands.json", &out.commands_json),
        ("dev/generated/screens.json", &out.screens_json),
    ] {
        let p = root.join(rel);
        std::fs::write(&p, text).unwrap_or_else(|e| {
            eprintln!("gen-bindings: {}: {e}", p.display());
            std::process::exit(1);
        });
        println!("wrote {}", p.display());
    }
}
