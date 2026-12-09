// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-043：要求の見出し（第1章 4.2、第6章 DD-6-8）。Cookie・Referer は型として持てない。

/// 送る見出し（名前と値）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Headers {
    pub user_agent: String,
    pub accept_language: Option<String>,
    pub accept: Option<String>,
    pub content_type: Option<String>,
    /// RFC 7617 の Basic（`user:pass` を base64 にする前）。TSA だけ。
    pub basic_auth: Option<(String, String)>,
}

impl Headers {
    /// 転載ページ：画面の部品（WebView）の値に揃える。本システムを名乗らない。
    pub fn for_page(user_agent: &str, accept_language: &str) -> Headers {
        Headers {
            user_agent: user_agent.to_string(),
            accept_language: Some(accept_language.to_string()),
            accept: Some(
                "text/html,application/xhtml+xml,image/avif,image/webp,*/*;q=0.8".to_string(),
            ),
            ..Default::default()
        }
    }
    /// 公開リポジトリ・TSA・RDAP：`c2pa4cosplayer/<版>`。
    pub fn for_app(app_version: &str) -> Headers {
        Headers {
            user_agent: format!("c2pa4cosplayer/{app_version}"),
            ..Default::default()
        }
    }
    pub fn with_accept(mut self, accept: &str) -> Headers {
        self.accept = Some(accept.to_string());
        self
    }
    /// 見出しの行（記録用。`名前: 値` の並び。認証は値を伏せる）。
    pub(crate) fn lines(&self) -> Vec<String> {
        let mut v = vec![format!("User-Agent: {}", self.user_agent)];
        if let Some(a) = &self.accept {
            v.push(format!("Accept: {a}"));
        }
        if let Some(a) = &self.accept_language {
            v.push(format!("Accept-Language: {a}"));
        }
        if let Some(c) = &self.content_type {
            v.push(format!("Content-Type: {c}"));
        }
        if self.basic_auth.is_some() {
            v.push("Authorization: Basic <伏せた>".to_string());
        }
        v
    }
}
