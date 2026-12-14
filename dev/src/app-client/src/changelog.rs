// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 新しい版の初回の起動の変更点（第9章 4.1 の段6・6.4、第10章 3.7。段1設計 決め140）：アプリに組み込んだ
//! CHANGELOG.md の版の節から、利用者の言語の見出しと行を選ぶ。

use serde::Serialize;

/// リポジトリの直下の CHANGELOG.md（Keep a Changelog の形。版ごとの見出しは `English / 日本語 / 中文`）。
pub const CHANGELOG: &str = include_str!("../../../../CHANGELOG.md");

/// 見出し1つ分（利用者の言語の見出しの字と行）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ChangeGroup {
    pub heading: String,
    pub items: Vec<String>,
}

/// `text` の `## [<version>]` の節から、`lang`（ja・zh・en）の見出しと行。節が無ければ空。行の無い見出しは出さない。
pub fn changes(text: &str, version: &str, lang: &str) -> Vec<ChangeGroup> {
    let start = format!("## [{version}]");
    let prefix = match lang {
        "ja" => "- 日本語：",
        "zh" => "- 中文：",
        _ => "- English:",
    };
    let mut out: Vec<ChangeGroup> = Vec::new();
    let mut inside = false;
    for line in text.lines() {
        let l = line.trim_end();
        if l.starts_with("## [") {
            if inside {
                break;
            }
            inside = l == start || l.starts_with(&format!("{start} "));
            continue;
        }
        if !inside {
            continue;
        }
        if let Some(h) = l.strip_prefix("### ") {
            // 見出しの行は `English / 日本語 / 中文` の順
            let parts: Vec<&str> = h.split(" / ").map(str::trim).collect();
            let i = match lang {
                "ja" => 1,
                "zh" => 2,
                _ => 0,
            };
            let heading = parts.get(i).copied().unwrap_or(h.trim()).to_string();
            out.push(ChangeGroup {
                heading,
                items: Vec::new(),
            });
        } else if let Some(item) = l.strip_prefix(prefix) {
            let item = item.trim();
            if let (Some(g), false) = (out.last_mut(), item.is_empty()) {
                g.items.push(item.to_string());
            }
        }
    }
    out.retain(|g| !g.items.is_empty());
    out
}
