// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 利用者の Downloads の Windows での求め方（Known Folder の FOLDERID_Downloads。利用者が Downloads を移した時もその場所。
//! 第6章 2.2.2「利用者の Downloads」。P-14 の段1設計 決め15）。この機械では動かせないので、型と lint は使い捨ての箱
//! （`--target x86_64-pc-windows-gnu`。CLAUDE.local.md 8.7）で見る。

use std::path::PathBuf;

/// `SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None)`。返った文字列は `CoTaskMemFree` で放す。
pub fn downloads() -> Option<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    // SAFETY: 成功の時に返る PWSTR は呼び手が CoTaskMemFree で放す（Win32 の SHGetKnownFolderPath の決まり）。
    // 文字列にしてから放し、放した後は触らない。
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const core::ffi::c_void));
        s.map(PathBuf::from)
    }
}
