// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 窓口の候補（第7章 2・5。B-200）。申立ての窓口（投稿先・CDN・ホスティング）だけを返す（段1設計 決め22）。

use core_case::cases::CaseView;
use core_case::model::{Standing, WhoisResult};
use core_ref::bundle::{PlatformRow, Text3, Window};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum VenueKind {
    Platform,
    Cdn,
    Hosting,
}

impl VenueKind {
    /// `deadlines.json` の `venue_kind`・状況の行の窓口の写しの名。
    pub fn key(self) -> &'static str {
        match self {
            VenueKind::Platform => "platform",
            VenueKind::Cdn => "cdn",
            VenueKind::Hosting => "hosting",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum NoticeType {
    Copyright,
    Portrait,
}

impl NoticeType {
    /// `deadlines.json` の `notice`・状況の行の窓口の写しの名。
    pub fn key(self) -> &'static str {
        match self {
            NoticeType::Copyright => "copyright",
            NoticeType::Portrait => "portrait",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Method {
    WebForm(String),
    Email(String),
    /// 事業者のアプリの中の通報（微博等）。
    App,
    /// 窓口の URL が参照情報に無い。
    None,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Venue {
    /// `<platform>:<copyright|copyright_jp|portrait>`、`rdap:<宛先>`。
    pub id: String,
    pub name: Text3,
    pub kind: VenueKind,
    pub notice: NoticeType,
    /// 申出の法の国（ISO 3166-1）。無ければ一般（`hosting` のひな形、期限なし）。
    pub country: Option<String>,
    pub method: Method,
    pub jp_article22: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default)]
    pub sources: Vec<String>,
}

fn text3(s: &str) -> Text3 {
    Text3 {
        ja: s.to_string(),
        zh: s.to_string(),
        en: s.to_string(),
    }
}

fn window_country(w: &Window) -> Option<String> {
    w.country
        .clone()
        .or_else(|| w.jp_art22.then(|| "JP".to_string()))
}

fn window_method(w: &Window) -> Method {
    match (w.method.as_str(), &w.url) {
        ("email", Some(u)) => Method::Email(u.trim_start_matches("mailto:").to_string()),
        ("app", _) => Method::App,
        (_, Some(u)) => Method::WebForm(u.clone()),
        _ => Method::None,
    }
}

pub(crate) fn venues_of_row(row: &PlatformRow, kind: VenueKind) -> Vec<Venue> {
    let mut out = Vec::new();
    for (notice, w, suffix) in [
        (NoticeType::Copyright, &row.windows.copyright, "copyright"),
        (
            NoticeType::Copyright,
            &row.windows.copyright_jp,
            "copyright_jp",
        ),
        (NoticeType::Portrait, &row.windows.portrait, "portrait"),
    ] {
        if let Some(w) = w {
            out.push(Venue {
                id: format!("{}:{}", row.id, suffix),
                name: row.name.clone(),
                kind,
                notice,
                country: window_country(w),
                method: window_method(w),
                jp_article22: w.jp_art22,
                note: w.notes.clone(),
                sources: row.sources.clone(),
            });
        }
    }
    out
}

fn hosting_venue(email: &str, name: &str) -> Venue {
    Venue {
        id: format!("rdap:{email}"),
        name: text3(name),
        kind: VenueKind::Hosting,
        notice: NoticeType::Copyright,
        country: None,
        method: Method::Email(email.to_string()),
        jp_article22: false,
        note: None,
        sources: vec!["rdap".into()],
    }
}

/// RDAP の組織名に行の `name.en` が含まれる行（CDN の判定。第7章 5 の2）。
pub(crate) fn cdn_rows<'a>(
    whois: &WhoisResult,
    platforms: &'a [PlatformRow],
) -> Vec<&'a PlatformRow> {
    let orgs: Vec<String> = whois
        .ip_rdap
        .iter()
        .flat_map(|r| [r.org.clone(), r.name.clone()])
        .flatten()
        .map(|s| s.to_ascii_lowercase())
        .collect();
    platforms
        .iter()
        .filter(|p| {
            let n = p.name.en.trim().to_ascii_lowercase();
            n.len() >= 3 && orgs.iter().any(|o| o.contains(&n))
        })
        .collect()
}

/// RDAP の不正利用の窓口（宛先と、示す名）。
fn rdap_contacts(w: &WhoisResult) -> Vec<(String, String)> {
    let mut contacts: Vec<(String, String)> = Vec::new();
    for r in &w.ip_rdap {
        for e in &r.abuse_email {
            contacts.push((
                e.clone(),
                r.org
                    .clone()
                    .or_else(|| r.name.clone())
                    .unwrap_or_else(|| r.ip.clone()),
            ));
        }
    }
    if let Some(d) = &w.domain_rdap {
        for e in &d.abuse_email {
            contacts.push((
                e.clone(),
                d.registrar
                    .clone()
                    .unwrap_or_else(|| "registrar".to_string()),
            ));
        }
    }
    contacts
}

pub struct Venues;

impl Venues {
    /// B-200。事件の投稿先の窓口、CDN の窓口、RDAP の不正利用の窓口を、立場の窓口の種類で絞って返す
    /// （被写体は肖像、ほかは著作権。第7章 3.4）。第22条の窓口を先に並べる（第10章 G-17）。事件が無ければ空。
    pub fn options(
        case: Option<&CaseView>,
        platforms: &[PlatformRow],
        whois: Option<&WhoisResult>,
        standing: Standing,
    ) -> Vec<Venue> {
        let Some(c) = case else {
            return Vec::new();
        };
        let mut out: Vec<Venue> = Vec::new();
        let whois = whois.or(c.case.whois.as_ref());
        let case_platform = c.case.platform.as_deref();
        if let Some(pid) = case_platform {
            if let Some(row) = platforms.iter().find(|p| p.id == pid) {
                out.extend(venues_of_row(row, VenueKind::Platform));
            }
        }
        if let Some(w) = whois {
            for row in cdn_rows(w, platforms) {
                if case_platform == Some(row.id.as_str()) {
                    continue;
                }
                out.extend(venues_of_row(row, VenueKind::Cdn));
            }
            for (email, name) in rdap_contacts(w) {
                let v = hosting_venue(&email, &name);
                if !out.iter().any(|x| x.id == v.id) {
                    out.push(v);
                }
            }
        }
        let notice = if standing == Standing::Subject {
            NoticeType::Portrait
        } else {
            NoticeType::Copyright
        };
        out.retain(|v| v.notice == notice);
        // 窓口の重複（同じ URL・宛先）を除く
        let mut seen: Vec<Method> = Vec::new();
        out.retain(|v| {
            if matches!(v.method, Method::None | Method::App) || !seen.contains(&v.method) {
                seen.push(v.method.clone());
                true
            } else {
                false
            }
        });
        out.sort_by_key(|v| !v.jp_article22);
        out
    }

    /// 窓口の番号から窓口を引く（写しの無い古い申立ての行のため。段1設計 決め16）。行が事件の投稿先なら
    /// Platform、ほかの行は Cdn（番号の形が同じため）。`rdap:<宛先>` は Hosting。
    pub fn resolve(
        id: &str,
        platforms: &[PlatformRow],
        case_platform: Option<&str>,
    ) -> Option<Venue> {
        if let Some(email) = id.strip_prefix("rdap:") {
            return Some(hosting_venue(email, email));
        }
        let (row_id, _) = id.split_once(':')?;
        let row = platforms.iter().find(|p| p.id == row_id)?;
        let kind = if case_platform == Some(row_id) {
            VenueKind::Platform
        } else {
            VenueKind::Cdn
        };
        venues_of_row(row, kind).into_iter().find(|v| v.id == id)
    }

    /// 窓口 × 立場 → ひな形の種類（第7章 3.1・3.4。段1設計 決め20・30）。肖像の窓口は `portrait`、CDN と
    /// ホスティングは `hosting`、投稿先は窓口の国で決める（JP は第22条の印によらず様式Ａ）。代理を任された者は
    /// 様式Ａと中国の通知の代理の形。
    pub fn template_kind(venue: &Venue, standing: Standing) -> &'static str {
        if venue.notice == NoticeType::Portrait {
            return "portrait";
        }
        match venue.kind {
            VenueKind::Cdn | VenueKind::Hosting => "hosting",
            VenueKind::Platform => match (venue.country.as_deref(), standing) {
                (Some("JP"), Standing::Agent) => "jp_form_a_agent",
                (Some("JP"), _) => "jp_form_a",
                (Some("US"), _) => "dmca",
                (Some("CN"), Standing::Agent) => "cn_notice_agent",
                (Some("CN"), _) => "cn_notice",
                _ => "hosting",
            },
        }
    }
}
