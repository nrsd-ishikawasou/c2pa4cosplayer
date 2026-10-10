// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-021：保存（第1章 10.2）。本体は core-common の `atomic::replace_file`（段1設計 2）。

use std::path::{Path, PathBuf};

use core_common::error::{Category, Event};

pub fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    core_common::atomic::replace_file(path, bytes)
}

/// 一時の名前で書いたものを正式の名前に。既にあれば上書きしない（STO-011。番号を足す規則は core-sign）。
pub fn rename_final(temp: &Path, final_path: &Path) -> Result<(), Event> {
    if final_path.exists() {
        return Err(Event::new(Category::STO, 11));
    }
    std::fs::rename(temp, final_path).map_err(|e| {
        tracing::warn!(error = %e, "rename_final");
        Event::new(Category::STO, 6)
    })
}

fn is_temp_name(name: &std::ffi::OsStr) -> bool {
    let s = name.to_string_lossy();
    s.starts_with("~$") && s.ends_with(".tmp")
}

/// 起動の時に残った `~$*.tmp` を消す（第1章 8.4、7.8）。`exclude` の下（出力フォルダー）は触らない。
pub fn sweep_temps(root: &Path, exclude: &[PathBuf]) -> Vec<PathBuf> {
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
                && std::fs::remove_file(&p).is_ok()
            {
                removed.push(p);
            }
        }
    }
    removed
}
