// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 運営者ツールの画面の型の生成物の鮮度（app-operator の段2設計 2026-12-10 の項2。app-client の `bindings_up_to_date` と同じ形）。

use std::path::Path;

/// 生成し直した物が Git の `ui/operator/src/lib/bindings.ts` と同じ（違えば
/// `cargo run -p app-operator --features bindings --bin gen-operator-bindings`）。
#[test]
fn operator_bindings_up_to_date() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .unwrap();
    let text = app_operator::bindings::generate().unwrap();
    let on_disk =
        std::fs::read_to_string(root.join(app_operator::bindings::OUT)).unwrap_or_default();
    if on_disk != text {
        let first = on_disk.lines().zip(text.lines()).position(|(a, b)| a != b);
        let a = first.and_then(|i| on_disk.lines().nth(i)).unwrap_or("");
        let b = first.and_then(|i| text.lines().nth(i)).unwrap_or("");
        panic!(
            "{} が古い（最初に違う行 {:?}：Git は {a:?}、生成は {b:?}）。gen-operator-bindings で作り直す",
            app_operator::bindings::OUT,
            first
        );
    }
}
