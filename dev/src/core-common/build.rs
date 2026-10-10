// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! エラーの台帳 `dev/errors.yaml`（第1章 10.3）から分類と番号の表を生成する。
//! 台帳が無い間は空の表を出す（番号は `<分類>-000` だけ）。

use std::{env, fs, path::PathBuf};

#[derive(serde::Deserialize)]
struct Ledger {
    #[serde(default)]
    entries: Vec<Entry>,
}

#[derive(serde::Deserialize)]
struct Entry {
    number: String, // 例 "SIG-012"
    kind: String,   // "normal" | "fault"
    #[serde(default)]
    retired: bool,
}

fn main() {
    let ledger = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../errors.yaml");
    println!("cargo:rerun-if-changed={}", ledger.display());
    let entries = match fs::read_to_string(&ledger) {
        Ok(text) => {
            serde_yaml::from_str::<Ledger>(&text)
                .expect("errors.yaml の形")
                .entries
        }
        Err(_) => Vec::new(),
    };
    let mut out = String::from(
        "/// (番号, 正常系か, 退役か)\npub const LEDGER: &[(&str, bool, bool)] = &[\n",
    );
    for e in entries {
        out.push_str(&format!(
            "    ({:?}, {}, {}),\n",
            e.number,
            e.kind == "normal",
            e.retired
        ));
    }
    out.push_str("];\n");
    let dest = PathBuf::from(env::var("OUT_DIR").unwrap()).join("errors_ledger.rs");
    fs::write(dest, out).unwrap();

    // ビルドの日時（第1章 10.7 の「ビルドの日時より前」の判定に使う）。再現可能ビルドでは SOURCE_DATE_EPOCH。
    let build_time = env::var("SOURCE_DATE_EPOCH")
        .ok()
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs() as i64
        });
    println!("cargo:rustc-env=BUILD_TIME_UNIX={build_time}");
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");
}
