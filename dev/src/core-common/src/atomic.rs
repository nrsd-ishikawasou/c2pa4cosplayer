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

/// OS の一時のフォルダーの下の、ほかの呼び手と重ならない名 `<prefix><UUID v7>`（作らない。作って使い終わりに消すのは
/// 呼び手）。名を工程の番号と時刻で作ると、同じ工程で並んだ呼び手が同じ名を引き、片方の後始末がもう片方の物を消す
/// （段1設計 決め58。2026-12-27）。v7 は時刻に乱数を足すので同じ時刻でも重ならない。拡張子は呼び手が足す。
pub fn unique_temp_path(prefix: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("{prefix}{}", uuid::Uuid::now_v7()))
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
    use windows_sys::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };
    /// winerror.h の ERROR_ACCESS_DENIED。
    const ERROR_ACCESS_DENIED: i32 = 5;
    let (f, t) = (wide_verbatim(from)?, wide_verbatim(to)?);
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

/// 長いパスの接頭（第3章 10.1。段1設計 36）：正規化した絶対のパスの UTF-16 の列に `\\?\`（`\\server\share` は
/// `\\?\UNC\server\share`）を付ける。既に `\\?\` か機器のパス `\\.\` なら触らない。std の fs は `with_native_path` →
/// `maybe_verbatim` で同じことをするが、本ブロックの `MoveFileExW` は std を通らないので自分で付ける。
#[cfg(any(windows, test))]
pub(crate) fn verbatim_wide(abs: &[u16]) -> Vec<u16> {
    let w = |s: &str| -> Vec<u16> { s.encode_utf16().collect() };
    if abs.starts_with(&w(r"\\?\")) || abs.starts_with(&w(r"\\.\")) {
        return abs.to_vec();
    }
    if abs.starts_with(&w(r"\\")) {
        let mut v = w(r"\\?\UNC\");
        v.extend_from_slice(&abs[2..]);
        return v;
    }
    let mut v = w(r"\\?\");
    v.extend_from_slice(abs);
    v
}

/// `std::path::absolute`（Windows は GetFullPathNameW で `.`・`..`・`/` を正規化する）の後に接頭を付け、NUL で終える。
#[cfg(windows)]
fn wide_verbatim(p: &Path) -> std::io::Result<Vec<u16>> {
    use std::os::windows::ffi::OsStrExt;
    let abs = std::path::absolute(p)?;
    let wide: Vec<u16> = abs.as_os_str().encode_wide().collect();
    Ok(verbatim_wide(&wide)
        .into_iter()
        .chain(std::iter::once(0))
        .collect())
}

/// 上書きしない置き換え（段1設計 35）。`to` が既にあれば `ErrorKind::AlreadyExists`。
/// 上書きし得る rename へは落ちない。成功したら（Unix は）置く先のフォルダーを書き切る。
/// 順は tempfile 3.27.0 の `persist_noclobber` に、macOS の ENOTSUP と書き切りを足したもの（段2設計 2回目）。
pub fn rename_noreplace(from: &Path, to: &Path) -> std::io::Result<()> {
    rename_noreplace_os(from, to)?;
    #[cfg(unix)]
    {
        let dir = to
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        std::fs::File::open(dir)?.sync_all()?;
    }
    Ok(())
}

/// 退けた先の道（工程全体。知らせる側が `take_set_aside` で取り出す。台帳 STO-002「知らせる」。段1設計 決め44）。
static SET_ASIDE: std::sync::Mutex<std::collections::VecDeque<std::path::PathBuf>> =
    std::sync::Mutex::new(std::collections::VecDeque::new());
/// 残す道の数の上限（古い物から捨てる）。
const SET_ASIDE_KEEP: usize = 100;

/// 読めない記録（第1章 8.3）を同じフォルダーの `<名前>.bad`（あれば `.bad.2`〜`.bad.1000`）へ移し、移した先を返す。
pub fn set_aside(path: &Path) -> std::io::Result<std::path::PathBuf> {
    let name = path
        .file_name()
        .ok_or_else(|| std::io::Error::other("no file name"))?;
    for n in 1..=1000u32 {
        let mut bad = name.to_os_string();
        if n == 1 {
            bad.push(".bad");
        } else {
            bad.push(format!(".bad.{n}"));
        }
        let dest = path.with_file_name(bad);
        match rename_noreplace(path, &dest) {
            Ok(()) => {
                let mut kept = SET_ASIDE.lock().unwrap_or_else(|p| p.into_inner());
                kept.push_back(dest.clone());
                while kept.len() > SET_ASIDE_KEEP {
                    kept.pop_front();
                }
                return Ok(dest);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::from(std::io::ErrorKind::AlreadyExists))
}

/// この工程で `root` の下に退けた記録の道を取り出す（取り出した物は並びから消える。app-client が自分のデータの置き場
/// で取り出して知らせる。1つの工程に2つの App がある試験でも、互いの物を取らない。段1設計 決め44）。
pub fn take_set_aside_under(root: &Path) -> Vec<std::path::PathBuf> {
    let mut kept = SET_ASIDE.lock().unwrap_or_else(|p| p.into_inner());
    let (mine, rest): (Vec<_>, Vec<_>) = kept.drain(..).partition(|p| p.starts_with(root));
    kept.extend(rest);
    mine
}

#[cfg(unix)]
fn c_path(p: &Path) -> std::io::Result<std::ffi::CString> {
    use std::os::unix::ffi::OsStrExt;
    std::ffi::CString::new(p.as_os_str().as_bytes())
        .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidInput))
}

/// ファイルシステムが上書きしない rename を受けない時の番号（Linux の EINVAL・ENOSYS、macOS の ENOTSUP）。
#[cfg(unix)]
fn noreplace_unsupported(e: &std::io::Error) -> bool {
    matches!(e.raw_os_error(), Some(n) if n == libc::EINVAL
        || n == libc::ENOSYS
        || n == libc::ENOTSUP
        || n == libc::EOPNOTSUPP)
}

/// hard link（既にあれば EEXIST）で名前を作り、元の名前を消す。元が消せなければ作った名前を消して戻す（監査 M10）。
#[cfg(unix)]
fn link_then_remove(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::hard_link(from, to)?;
    if let Err(e) = std::fs::remove_file(from) {
        let _ = std::fs::remove_file(to);
        return Err(e);
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn rename_noreplace_os(from: &Path, to: &Path) -> std::io::Result<()> {
    let (f, t) = (c_path(from)?, c_path(to)?);
    // SAFETY: f・t は NUL で終わる C の文字列で、呼び出しの間は生きている。
    let r = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            f.as_ptr(),
            libc::AT_FDCWD,
            t.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if r == 0 {
        return Ok(());
    }
    let e = std::io::Error::last_os_error();
    if noreplace_unsupported(&e) {
        return link_then_remove(from, to);
    }
    Err(e)
}

/// macOS：`renamex_np(RENAME_EXCL)`。対応しないボリュームは ENOTSUP（Apple の rename(2)）。
#[cfg(target_os = "macos")]
fn rename_noreplace_os(from: &Path, to: &Path) -> std::io::Result<()> {
    let (f, t) = (c_path(from)?, c_path(to)?);
    // SAFETY: f・t は NUL で終わる C の文字列で、呼び出しの間は生きている。
    let r = unsafe { libc::renamex_np(f.as_ptr(), t.as_ptr(), libc::RENAME_EXCL) };
    if r == 0 {
        return Ok(());
    }
    let e = std::io::Error::last_os_error();
    if noreplace_unsupported(&e) {
        return link_then_remove(from, to);
    }
    Err(e)
}

#[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
fn rename_noreplace_os(from: &Path, to: &Path) -> std::io::Result<()> {
    link_then_remove(from, to)
}

/// Windows：`MoveFileExW` を置き換えの指定なしで（既にあれば失敗）、書き切りの指定つきで。
#[cfg(windows)]
fn rename_noreplace_os(from: &Path, to: &Path) -> std::io::Result<()> {
    use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_WRITE_THROUGH};
    /// winerror.h の ERROR_FILE_EXISTS と ERROR_ALREADY_EXISTS（windows-sys 0.61.2 の Win32::Foundation と同じ値）。
    const ERROR_FILE_EXISTS: i32 = 80;
    const ERROR_ALREADY_EXISTS: i32 = 183;
    let (f, t) = (wide_verbatim(from)?, wide_verbatim(to)?);
    // SAFETY: f・t は NUL で終わる UTF-16 の列で、呼び出しの間は生きている。
    let ok = unsafe { MoveFileExW(f.as_ptr(), t.as_ptr(), MOVEFILE_WRITE_THROUGH) };
    if ok != 0 {
        return Ok(());
    }
    let e = std::io::Error::last_os_error();
    match e.raw_os_error() {
        Some(ERROR_FILE_EXISTS) | Some(ERROR_ALREADY_EXISTS) => {
            Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, e))
        }
        _ => Err(e),
    }
}
