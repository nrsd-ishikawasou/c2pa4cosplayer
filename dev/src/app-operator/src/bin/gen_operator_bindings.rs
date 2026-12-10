// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 運営者ツールの画面の型の生成（段1設計 決め14）。feature `bindings` の下だけ。
//! 使い方：`cargo run -p app-operator --features bindings --bin gen-operator-bindings -- <リポジトリの根>`（根を省けば `dev/src` の2つ上）。
//! 書く物：`ui/operator/src/lib/bindings.ts`。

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
    let text = app_operator::bindings::generate().unwrap_or_else(|e| {
        eprintln!("gen-operator-bindings: {e}");
        std::process::exit(1);
    });
    let p = root.join(app_operator::bindings::OUT);
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    std::fs::write(&p, text).unwrap_or_else(|e| {
        eprintln!("gen-operator-bindings: {}: {e}", p.display());
        std::process::exit(1);
    });
    println!("wrote {}", p.display());
}
