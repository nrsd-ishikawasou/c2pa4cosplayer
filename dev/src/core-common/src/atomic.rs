// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-017：置き換えの手順そのもの（第1章 10.2 の1〜4。段1設計 8）。全 crate が使う。
//! 出力の確定と後始末は core-store の B-021 が上に重ねる。

use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;

/// 一時の名前 `~$<最終の名前>.<pid>-<連番>.tmp`（第1章 10.2 の1。Dropbox・OneDrive が同期しない `~$` の形）。
/// 同じファイルへ2つの書き手が同時に書くと、一時の名前が同じでは片方の rename が先に消えた一時のファイルを掴んで失敗する
/// （core-sync の試験で露呈。2026-10-10）ので、書き手ごとに別の名前にする。掃除は `~$` で始まり `.tmp` で終わる名前を拾う（core-store）。
pub fn temp_path(path: &Path) -> std::io::Result<std::path::PathBuf> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let dir = path
        .parent()
        .ok_or_else(|| std::io::Error::other("no parent"))?;
    let name = path
        .file_name()
        .ok_or_else(|| std::io::Error::other("no file name"))?;
    let mut tmp_name = std::ffi::OsString::from("~$");
    tmp_name.push(name);
    tmp_name.push(format!(
        ".{}-{}.tmp",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    Ok(dir.join(tmp_name))
}

/// 一時のファイルに書き切り（1・2）、置き換え（3）、フォルダーを書き切る（4）。
/// どこで失敗しても一時のファイルを消してから誤りを返す（段2設計 2026-12-09）。
pub fn replace_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| std::io::Error::other("no parent"))?;
    let tmp = temp_path(path)?;
    if let Err(e) = write_then_replace(&tmp, path, bytes) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    #[cfg(unix)]
    {
        std::fs::File::open(dir)?.sync_all()?;
    }
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

fn write_then_replace(tmp: &Path, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    {
        let mut f = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    rename_replace(tmp, path)
}

/// 第1章 10.2 の3（Windows）：`MoveFileExW` に置き換えと書き切りの指定。ERROR_ACCESS_DENIED（読み取り専用の属性、
/// 置き換える先が開かれている等）なら、Rust の `std::fs::rename` と同じく `FileRenameInfoEx` の POSIX の意味に任せる
/// （本ソフトの Rust 1.98.1 の std の sys/fs/windows.rs の rename は WRITE_THROUGH を付けないので、最初の試みは自前で呼ぶ）。
#[cfg(windows)]
fn rename_replace(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };
    /// winerror.h の ERROR_ACCESS_DENIED。
    const ERROR_ACCESS_DENIED: i32 = 5;
    let wide = |p: &Path| -> Vec<u16> {
        p.as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    };
    let (f, t) = (wide(from), wide(to));
    // SAFETY: f・t は NUL で終わる UTF-16 の列で、呼び出しの間は生きている。
    let ok = unsafe {
        MoveFileExW(
            f.as_ptr(),
            t.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if ok != 0 {
        return Ok(());
    }
    let e = std::io::Error::last_os_error();
    if e.raw_os_error() == Some(ERROR_ACCESS_DENIED) {
        return std::fs::rename(from, to);
    }
    Err(e)
}

/// 第1章 10.2 の3（macOS・Linux）：rename。
#[cfg(not(windows))]
fn rename_replace(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::rename(from, to)
}
