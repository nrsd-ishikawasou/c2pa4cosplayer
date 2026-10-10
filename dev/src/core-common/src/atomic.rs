// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 置き換えの本体（第1章 10.2。段1設計 8）。名前の規則と掃除は core-store が上に重ねる。

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;

/// 一時の名前 `~$<最終の名前>.tmp`（第1章 10.2 の1。Dropbox・OneDrive が同期しない形）。
pub fn temp_path(path: &Path) -> std::io::Result<std::path::PathBuf> {
    let dir = path
        .parent()
        .ok_or_else(|| std::io::Error::other("no parent"))?;
    let name = path
        .file_name()
        .ok_or_else(|| std::io::Error::other("no file name"))?;
    let mut tmp_name = std::ffi::OsString::from("~$");
    tmp_name.push(name);
    tmp_name.push(".tmp");
    Ok(dir.join(tmp_name))
}

/// 一時のファイルに書き切り、fsync し、置き換え、フォルダーを fsync する（第1章 10.2 の1〜4）。
pub fn replace_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| std::io::Error::other("no parent"))?;
    let tmp = temp_path(path)?;
    {
        let mut f = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)?;
    #[cfg(unix)]
    {
        File::open(dir)?.sync_all()?;
    }
    Ok(())
}
