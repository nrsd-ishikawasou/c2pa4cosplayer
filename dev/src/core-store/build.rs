// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! `dev/schemas/*.json`（第1章 8.3）を全部埋め込む。各ファイルを書くのは本文を定めるブロック（段1設計 8）。

use std::{env, fs, path::PathBuf};

fn main() {
    let dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../schemas");
    println!("cargo:rerun-if-changed={}", dir.display());
    // フォルダーの mtime だけでは追加を拾わないことがあるので、各ファイルも挙げる。
    if let Ok(rd) = fs::read_dir(&dir) {
        for e in rd.flatten() {
            println!("cargo:rerun-if-changed={}", e.path().display());
        }
    }
    let mut names: Vec<String> = fs::read_dir(&dir)
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| e.file_name().to_str().map(str::to_string))
                .filter(|n| n.ends_with(".json"))
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    let mut out = String::from(
        "/// (schema の名前 `nrsd.x/1`, JSON の本文)\npub const SCHEMAS: &[(&str, &str)] = &[\n",
    );
    for n in &names {
        let stem = n.trim_end_matches(".json");
        let (name, ver) = stem.rsplit_once('.').expect("<名前>.<版>.json");
        let abs = dir.join(n);
        out.push_str(&format!(
            "    ({:?}, include_str!({:?})),\n",
            format!("{name}/{ver}"),
            abs.display().to_string()
        ));
    }
    out.push_str("];\n");
    fs::write(
        PathBuf::from(env::var("OUT_DIR").unwrap()).join("schemas.rs"),
        out,
    )
    .unwrap();
}
