// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! OS の表示の言語の口（`os_lang.rs`。画面の窓の前の文の言語）を、その OS の上で動かす（段1設計 決め143）。Windows の枝は
//! `GetUserPreferredUILanguages` の FFI で、CI の pixels の job の Linux でない段で流す。

use app_client::os_lang::os_ui_lang;

#[test]
fn os_ui_lang_on_this_os() {
    let got = os_ui_lang();
    #[cfg(windows)]
    {
        // MUI_LANGUAGE_NAME の形（例 en-US）
        let tag = got.expect("Windows の表示の言語が読める");
        assert!(
            tag.len() >= 2
                && tag.starts_with(|c: char| c.is_ascii_lowercase())
                && tag.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
            "{tag}"
        );
    }
    // macOS は対応外の CPU の窓が出ない（決め114）
    #[cfg(target_os = "macos")]
    assert_eq!(got, None);
    #[cfg(all(unix, not(target_os = "macos")))]
    assert_eq!(
        got,
        app_client::os_lang::posix_lang(|k| std::env::var(k).ok())
    );
}
