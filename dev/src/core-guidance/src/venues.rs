// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 窓口の候補（第7章 2・5。B-200）。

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
    Generic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum NoticeType {
    Copyright,
    Portrait,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Method {
    WebForm(String),
    Email(String),
    /// 事業者のアプリの中の通報（微博等）。
    App,
    /// 窓口なし（書き出しを示すだけ）。
    None,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Venue {
    /// `<platform>:<copyright|portrait>`、`rdap:<宛先>`、`icp`、`export`。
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

/// 工業和信息化部の備案管理システム（第6章 5、第7章 5）。
pub const ICP_LOOKUP_URL: &str = "https://beian.miit.gov.cn/";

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

/// RDAP の組織名に行の `name.en` が含まれる行（CDN の判定。第7章 5 の2）。
pub fn cdn_rows<'a>(whois: &WhoisResult, platforms: &'a [PlatformRow]) -> Vec<&'a PlatformRow> {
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

pub struct Venues;

impl Venues {
    /// B-200。事件が無ければ一般の手段だけ。
    pub fn options(
        case: Option<&CaseView>,
        platforms: &[PlatformRow],
        whois: Option<&WhoisResult>,
    ) -> Vec<Venue> {
        let mut out: Vec<Venue> = Vec::new();
        let whois = whois.or_else(|| case.and_then(|c| c.case.whois.as_ref()));
        if let Some(c) = case {
            if let Some(pid) = &c.case.platform {
                if let Some(row) = platforms.iter().find(|p| p.id == *pid) {
                    out.extend(venues_of_row(row, VenueKind::Platform));
                }
            }
        }
        if let Some(w) = whois {
            for row in cdn_rows(w, platforms) {
                if case.and_then(|c| c.case.platform.as_deref()) == Some(row.id.as_str()) {
                    continue;
                }
                out.extend(venues_of_row(row, VenueKind::Cdn));
            }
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
            for (email, name) in contacts {
                let id = format!("rdap:{email}");
                if out.iter().any(|v| v.id == id) {
                    continue;
                }
                out.push(Venue {
                    id,
                    name: text3(&name),
                    kind: VenueKind::Hosting,
                    notice: NoticeType::Copyright,
                    country: None,
                    method: Method::Email(email),
                    jp_article22: false,
                    note: None,
                    sources: vec!["rdap".into()],
                });
            }
            if let Some(icp) = &w.icp {
                out.push(Venue {
                    id: "icp".into(),
                    name: Text3 {
                        ja: "ICP 備案の照会".into(),
                        zh: "ICP备案查询".into(),
                        en: "ICP filing lookup".into(),
                    },
                    kind: VenueKind::Generic,
                    notice: NoticeType::Copyright,
                    country: Some("CN".into()),
                    method: Method::WebForm(ICP_LOOKUP_URL.into()),
                    jp_article22: false,
                    note: Some(icp.clone()),
                    sources: vec![],
                });
            }
        }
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
        out.push(Venue {
            id: "export".into(),
            name: Text3 {
                ja: "専門家への相談の準備（証拠一式の書き出し）".into(),
                zh: "咨询专家的准备（导出证据包）".into(),
                en: "Preparing to consult an expert (export the evidence package)".into(),
            },
            kind: VenueKind::Generic,
            notice: NoticeType::Copyright,
            country: None,
            method: Method::None,
            jp_article22: false,
            note: None,
            sources: vec![],
        });
        out
    }

    /// 立場 × 窓口 → ひな形の種類（第7章 3.1・3.4）。
    pub fn template_kind(venue: &Venue, standing: Standing) -> &'static str {
        if standing == Standing::Subject || venue.notice == NoticeType::Portrait {
            return "portrait";
        }
        match venue.kind {
            VenueKind::Cdn | VenueKind::Hosting | VenueKind::Generic => "hosting",
            VenueKind::Platform => match venue.country.as_deref() {
                Some("JP") if venue.jp_article22 => "jp_form_a",
                Some("JP") => "hosting",
                Some("US") => "dmca",
                Some("CN") => "cn_notice",
                _ => "hosting",
            },
        }
    }
}
