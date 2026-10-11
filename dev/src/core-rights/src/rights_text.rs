// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-123〜B-125・B-127：権利の記載の値（第3章 3.3・3.6）、告知の文例（第5章 6）、Deed（第5章 3.1）。段1設計 3・4・12。

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use core_common::error::Event;
use core_common::text::fill;
use core_ref::RefBundle;

use crate::enclosure::Holder;
use crate::scope::{Addon, PermittedScope};
use crate::texts;
use crate::BASE_URL;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum NoticeLevel {
    Short,
    Medium,
    Long,
}

impl NoticeLevel {
    fn key(self) -> &'static str {
        match self {
            NoticeLevel::Short => "short",
            NoticeLevel::Medium => "medium",
            NoticeLevel::Long => "long",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct NoticeText {
    pub text: String,
    /// Unicode のスカラー値の数。
    #[cfg_attr(feature = "specta", specta(type = core_common::specta::Num64))]
    pub chars: usize,
    /// 投稿先の上限（第2章 2.2）に収まるか。上限が無ければ `None`。
    pub fits: Option<bool>,
}

/// XMP・EXIF・cawg.metadata の値（第3章 3.6 の表）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RightsFields {
    pub dc_creator: Vec<String>,
    pub credit: String,
    pub dc_rights: String,
    pub web_statement: String,
    /// 言語の符号と要約（`en` は常に。第3章 3.3）。
    pub usage_terms: Vec<(String, String)>,
    pub licensor_urls: Vec<String>,
    pub exif_artist: String,
    pub exif_copyright: String,
    pub title: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeedTable {
    pub can: Vec<String>,
    pub conditions: Vec<String>,
    pub cannot: Vec<String>,
}

pub struct RightsText;
pub struct Deed;

/// 許可範囲の要約（名前の列）。`scope.<言語>.md` の名前を `+` でつなぎ、短い表記を添える。
fn summary(scope: &PermittedScope, bundle: &RefBundle, lang: &str) -> Result<String, Event> {
    let doc = texts::load(bundle, "scope", lang)?;
    let secs = texts::sections(&doc.doc.body);
    let names: Vec<String> = scope
        .selected_keys()
        .iter()
        .map(|k| {
            secs.get(*k)
                .map(|s| texts::name_and_body(s).0)
                .unwrap_or_else(|| k.to_string())
        })
        .collect();
    Ok(format!("{} ({})", names.join(" + "), scope.short()))
}

impl RightsText {
    /// B-124。`lang` は画面の言語（`ja`・`zh`・`en`）。
    pub fn rights_fields(
        scope: &PermittedScope,
        lang: &str,
        holder: &Holder,
        title: Option<&str>,
        year: i32,
        bundle: &RefBundle,
    ) -> Result<RightsFields, Event> {
        let mut dc_creator = vec![holder.handle.clone()];
        if let Some(c) = &holder.co_rights_holder {
            dc_creator.push(c.handle.clone());
        }
        let first = holder.accounts.first().map(|u| u.to_string());
        let credit = match &first {
            Some(a) => format!("{}（{}）", holder.handle, a),
            None => holder.handle.clone(),
        };
        let dc_rights = format!("© {year} {}", holder.handle);
        let mut usage_terms = vec![("en".to_string(), summary(scope, bundle, "en")?)];
        if lang == "ja" || lang == "zh" {
            usage_terms.push((lang.to_string(), summary(scope, bundle, lang)?));
        }
        Ok(RightsFields {
            dc_creator: dc_creator.clone(),
            credit,
            dc_rights: dc_rights.clone(),
            web_statement: format!("{BASE_URL}en/rights/"),
            usage_terms,
            licensor_urls: holder.accounts.iter().map(|u| u.to_string()).collect(),
            exif_artist: dc_creator.join("; "),
            exif_copyright: dc_rights,
            title: title.map(|t| t.to_string()),
        })
    }

    /// B-123。`profile_limit` は `platforms` の列を呼ぶ側が渡す（第2章 2.2）。
    #[allow(clippy::too_many_arguments)]
    pub fn notice_texts(
        level: NoticeLevel,
        lang: &str,
        handle: &str,
        code: &str,
        platform: Option<&str>,
        profile_limit: Option<u32>,
        registration: Option<&str>,
        bundle: &RefBundle,
    ) -> Result<NoticeText, Event> {
        let doc = texts::load(bundle, "notice", lang)?;
        let secs = texts::sections(&doc.doc.body);
        let template = secs.get(level.key()).cloned().unwrap_or_default();
        let mut v: BTreeMap<String, Option<String>> = BTreeMap::new();
        v.insert("handle".into(), Some(handle.to_string()));
        v.insert("code".into(), Some(code.to_string()));
        v.insert("url".into(), Some(format!("{BASE_URL}{lang}/verify/")));
        v.insert("platform".into(), platform.map(|p| p.to_string()));
        v.insert("registration".into(), registration.map(|r| r.to_string()));
        let text = fill(&template, &v).text.trim().to_string();
        let chars = text.chars().count();
        Ok(NoticeText {
            fits: profile_limit.map(|l| chars <= l as usize),
            text,
            chars,
        })
    }

    /// B-127。
    pub fn license_short(scope: &PermittedScope) -> String {
        scope.short()
    }
}

impl Deed {
    /// B-125：できる・条件・できない（第5章 3.1。段1設計 3）。
    pub fn deed(
        scope: &PermittedScope,
        lang: &str,
        bundle: &RefBundle,
    ) -> Result<DeedTable, Event> {
        let doc = texts::load(bundle, "scope", lang)?;
        let secs = texts::sections(&doc.doc.body);
        let mut t = DeedTable::default();
        for k in scope.selected_keys() {
            if let Some(s) = secs.get(k) {
                t.can.push(texts::name_and_body(s).0);
            }
        }
        for k in PermittedScope::always_included() {
            if let Some(s) = secs.get(k) {
                t.conditions.push(s.trim().to_string());
            }
        }
        for a in Addon::ALL {
            if !scope.has(a) {
                if let Some(s) = secs.get(&format!("no.{}", a.id())) {
                    t.cannot.push(s.trim().to_string());
                }
            }
        }
        Ok(t)
    }
}
