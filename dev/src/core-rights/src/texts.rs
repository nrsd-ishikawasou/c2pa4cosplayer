// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 参照情報の文言（`texts/<名前>.<言語>.md`。第5章 4）を読む側（段1設計 2〜4）。

use std::collections::BTreeMap;

use core_common::error::Event;
use core_common::Hash;
use core_ref::bundle::Document;
use core_ref::RefBundle;

use crate::r#ref;

/// 読んだ文言のファイル（ハッシュは作品データの `text_file_hashes` に入る）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextFile {
    pub path: String,
    pub sha256: Hash,
    pub doc: Document,
}

pub fn text_path(name: &str, lang: &str) -> String {
    format!("texts/{name}.{lang}.md")
}

/// 無ければ REF-012（名前と言語を引数に）。
pub fn load(bundle: &RefBundle, name: &str, lang: &str) -> Result<TextFile, Event> {
    let path = text_path(name, lang);
    let bytes = bundle.read(&path).ok_or_else(|| {
        let mut e = r#ref(12);
        e.args.push(core_common::error::Arg::Text(path.clone()));
        e
    })?;
    let doc = core_ref::bundle::parse_front_matter(&String::from_utf8_lossy(&bytes));
    Ok(TextFile {
        path,
        sha256: core_hash::sha256::sha256_bytes(&bytes),
        doc,
    })
}

pub fn exists(bundle: &RefBundle, name: &str, lang: &str) -> bool {
    bundle.has(&text_path(name, lang))
}

/// `## <鍵>` の節に分ける（`scope`・`notice`。段1設計 3・4）。本文は節の見出しの次の行から次の見出しの前まで（末尾の空行は落とす）。
pub fn sections(body: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut key: Option<String> = None;
    let mut buf: Vec<&str> = Vec::new();
    let flush = |key: &Option<String>, buf: &mut Vec<&str>, out: &mut BTreeMap<String, String>| {
        if let Some(k) = key {
            while buf.last().is_some_and(|l| l.trim().is_empty()) {
                buf.pop();
            }
            out.insert(k.clone(), buf.join("\n"));
        }
        buf.clear();
    };
    for line in body.lines() {
        if let Some(h) = line.strip_prefix("## ") {
            flush(&key, &mut buf, &mut out);
            key = Some(h.trim().to_string());
        } else if key.is_some() {
            buf.push(line);
        }
    }
    flush(&key, &mut buf, &mut out);
    out
}

/// 節の1行目（名前）と残り（説明）。
pub fn name_and_body(section: &str) -> (String, String) {
    let mut lines = section.lines();
    let name = lines.next().unwrap_or("").trim().to_string();
    let rest: Vec<&str> = lines.collect();
    (name, rest.join("\n").trim().to_string())
}

/// 前書きの `version`（無ければ 0）。
pub fn version_of(doc: &Document) -> u32 {
    doc.front
        .get("version")
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(0)
}

/// `\n` を `\r\n` に揃える（TXT は CRLF。第5章 3.1）。
pub fn crlf(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 40);
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.push_str("\r\n");
        }
        out.push_str(line.strip_suffix('\r').unwrap_or(line));
    }
    out
}
