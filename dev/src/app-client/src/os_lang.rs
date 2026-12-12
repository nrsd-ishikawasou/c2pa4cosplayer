// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! OS の表示の言語（第1章 7.1 の1「言語を OS の言語から選ぶ」、第10章 5 の既定）。画面の窓が開く前の窓（対応外の CPU。
//! 第10章 3.7）が使う。画面が開いた後は WebView の言語（`webview_info`）を使う。段1設計 決め114、段2設計 決め114 の1。
//! Windows の枝はこの機械で動かせないので、型と lint は使い捨ての箱（`--target x86_64-pc-windows-gnu`。CLAUDE.local.md
//! 8.7）で見る。

/// POSIX と GNU gettext の順で表示の言語を選ぶ。`LC_ALL`・`LC_MESSAGES`・`LANG` の最初の空でない値が C のロケール
/// （`C`・`C.*`・`POSIX`）か、どれも無ければ無し。そうでなければ `LANGUAGE`（`:` で区切った並び）の最初の名を先に使い、
/// 無ければその値。環境は `get` で受ける（試験は環境変数を置かない）。
pub fn posix_lang(get: impl Fn(&str) -> Option<String>) -> Option<String> {
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|k| get(k).filter(|v| !v.is_empty()))?;
    if locale == "C" || locale == "POSIX" || locale.starts_with("C.") {
        return None;
    }
    get("LANGUAGE")
        .and_then(|v| v.split(':').find(|s| !s.is_empty()).map(str::to_string))
        .or(Some(locale))
}

/// OS の表示の言語の名（例 `ja-JP`、`zh_CN.UTF-8`）。分からなければ無し。
#[cfg(windows)]
pub fn os_ui_lang() -> Option<String> {
    use windows::core::PWSTR;
    use windows::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
    let mut count = 0u32;
    let mut len = 0u32;
    // SAFETY: 1回目は大きさだけを聞く（buffer は None）。2回目は聞いた大きさの buffer を渡す。返るのは NUL で区切った
    // 名の並び（最後は NUL が2つ）で、buffer の外は触らない。
    unsafe {
        GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, None, &mut len).ok()?;
        let mut buf = vec![0u16; len as usize];
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut count,
            Some(PWSTR(buf.as_mut_ptr())),
            &mut len,
        )
        .ok()?;
        let first = buf.split(|c| *c == 0).next()?;
        if first.is_empty() {
            return None;
        }
        String::from_utf16(first).ok()
    }
}

/// OS の表示の言語の名（Linux 等の unix は POSIX の環境変数）。
#[cfg(all(unix, not(target_os = "macos")))]
pub fn os_ui_lang() -> Option<String> {
    posix_lang(|k| std::env::var(k).ok())
}

/// macOS は対応外の CPU の窓が出ない（CPU の確かめは x86_64 だけで、macOS は Apple の CPU のみ。第11章 3.1）。
#[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
pub fn os_ui_lang() -> Option<String> {
    None
}
