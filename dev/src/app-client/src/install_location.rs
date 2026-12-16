// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 更新を入れ替えられない場所の見分け（第9章 2.1。段1設計 決め144 (a)）。std と libc だけに依る（macOS の target に
//! 使い捨ての箱で当てられるように分けた）。`updater` が引き継いで見せる。

use std::path::Path;

/// 更新を入れ替えられない場所から起動しているか。macOS で、`.app` の置かれたフォルダーが読むだけの mount（ディスク
/// イメージの中、Gatekeeper の App Translocation の場所）の時に真。tauri-plugin-updater は `.app` と同じ volume に一時の
/// フォルダーを作って入れ替えるので、そこでは必ず落ちる。殻が実行物の道で呼ぶ。
pub fn read_only_install(exe: &Path) -> bool {
    app_bundle(exe)
        .and_then(Path::parent)
        .is_some_and(mount_read_only)
}

/// 実行物の道 `<名>.app/Contents/MacOS/<実行物>` の `<名>.app`（形が違えば無し）。
pub fn app_bundle(exe: &Path) -> Option<&Path> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    (macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && bundle.extension()? == "app")
        .then_some(bundle)
}

/// フォルダーの mount が読むだけか（`statfs` の `MNT_RDONLY`。読めなければ偽：誤って更新を止めない。決め144 の AL4）。
#[cfg(target_os = "macos")]
fn mount_read_only(dir: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(c) = std::ffi::CString::new(dir.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY: `statfs` は C の字の道と、書き込める `statfs` の領域を受ける（libc 0.2 の macOS の宣言）。領域は0で初めて置く
    let mut st: libc::statfs = unsafe { std::mem::zeroed() };
    // SAFETY: `c` は NUL で終わる道、`st` は上で用意した領域
    if unsafe { libc::statfs(c.as_ptr(), &mut st) } != 0 {
        return false;
    }
    st.f_flags & (libc::MNT_RDONLY as u32) != 0
}

/// macOS でない OS は当てない（仕様が挙げるのは macOS の DMG だけ。決め144 (a)）。
#[cfg(not(target_os = "macos"))]
fn mount_read_only(_dir: &Path) -> bool {
    false
}
