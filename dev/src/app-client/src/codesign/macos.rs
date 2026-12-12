// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-341 の macOS：OS の `codesign` でコード署名を確かめ、署名の表示を得る（段1設計 決め124 の CS3）。出力の読みは
//! OS に依らない mod.rs の `parse_codesign_display`。依存は std だけ（他の OS のターゲットの型の確かめ。段2設計 (56l) 9）。

use std::path::{Path, PathBuf};
use std::process::Command;

const CODESIGN: &str = "/usr/bin/codesign";

/// 動いている自身を包む `.app`（`<名>.app/Contents/MacOS/<実行ファイル>`）。`.app` の外で動いている（開発）時は無し。
pub fn own_app() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.ancestors()
        .find(|p| p.extension().is_some_and(|e| e == "app"))
        .map(Path::to_path_buf)
}

/// `codesign --verify --deep --strict`（中の実行ファイル・ライブラリまで）が通るか。
pub fn verify(app: &Path) -> bool {
    Command::new(CODESIGN)
        .args(["--verify", "--deep", "--strict"])
        .arg(app)
        .output()
        .is_ok_and(|o| o.status.success())
}

/// `codesign -dv --verbose=2` の表示（codesign は stderr に書く）。動かせない時は無し。
pub fn display(app: &Path) -> Option<String> {
    let out = Command::new(CODESIGN)
        .args(["-dv", "--verbose=2"])
        .arg(app)
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stderr).into_owned())
}
