// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-021：出力の確定（第1章 10.2）。置き換えの手順と上書きしない置き換えの本体は core-common の B-017。

use std::path::{Path, PathBuf};

use core_common::error::{Category, Event};

/// 一時の名前で書いたものを正式の名前に。既にあれば上書きせず STO-011（番号を足す規則は core-sign）。
/// 「既にあるか」を見てから rename するのでなく、OS の上書きしない置き換えで保証する（段1設計 20）。
pub fn rename_final(temp: &Path, final_path: &Path) -> Result<(), Event> {
    core_common::atomic::rename_noreplace(temp, final_path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            Event::new(Category::STO, 11)
        } else {
            tracing::warn!(error = %e, "rename_final");
            Event::new(Category::STO, 6)
        }
    })
}

fn is_temp_name(name: &std::ffi::OsStr) -> bool {
    let s = name.to_string_lossy();
    s.starts_with("~$") && s.ends_with(".tmp")
}

/// 起動の時に残った `~$*.tmp` を消す（第1章 8.4、7.8）。`exclude` の下（出力フォルダー）は触らない。Retention の中から。
/// 残った物＝変わった時刻が `before`（工程の始まり）より前の物。後の物はこの工程の書き手が置き換える前の物なので
/// 消さない（裏の仕事の時機に依らない。時刻が読めない物も消さない。段1設計 決め65）。
pub(crate) fn sweep_temps(
    root: &Path,
    exclude: &[PathBuf],
    before: std::time::SystemTime,
) -> Vec<PathBuf> {
    let mut removed = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if exclude.iter().any(|e| dir.starts_with(e)) {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                stack.push(p);
            } else if ft.is_file()
                && is_temp_name(&e.file_name())
                && e.metadata()
                    .and_then(|m| m.modified())
                    .is_ok_and(|t| t < before)
                && std::fs::remove_file(&p).is_ok()
            {
                removed.push(p);
            }
        }
    }
    removed
}
