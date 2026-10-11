// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 申立ての下書き（第7章 3。B-201）。ひな形は参照情報、欄は `{field}`、利用者の欄は保存しない。

use std::collections::BTreeMap;

use core_case::cases::CaseView;
use core_case::model::{MatchLevel, Standing};
use core_common::error::Event;
use core_common::text::{fill, Lang};
use core_ref::bundle::{Document, RefBundle};
use core_sign::model::WorkView;
use serde::{Deserialize, Serialize};

use crate::venues::{Venue, VenueKind, Venues};
use crate::{lang_code, lang_of_country};

/// ひな形の出どころ（参照情報。試験では手元の表）。
pub trait TemplateSource {
    fn template(&self, kind: &str, lang: &str) -> Option<Document>;
}

impl TemplateSource for RefBundle {
    fn template(&self, kind: &str, lang: &str) -> Option<Document> {
        RefBundle::template(self, kind, lang)
    }
}

impl TemplateSource for BTreeMap<(String, String), String> {
    fn template(&self, kind: &str, lang: &str) -> Option<Document> {
        self.get(&(kind.to_string(), lang.to_string()))
            .map(|t| core_ref::bundle::parse_front_matter(t))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Template {
    pub kind: String,
    pub lang: String,
    pub standing: Vec<Standing>,
    pub venue_kinds: Vec<String>,
    pub version: String,
    pub reviewed_by: Option<String>,
    pub reviewed_at: Option<String>,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    Text,
    Choice(Vec<String>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Field {
    pub name: String,
    pub kind: FieldKind,
    pub required: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Warning {
    /// 第6章 4.1 の弱い3つの結果（第7章 3.2.1）。
    WeakMatch(MatchLevel),
    /// 被写体に著作権の窓口、またはその逆。
    StandingMismatch,
    /// ひな形がその立場を許さない（前書きの `standing`）。
    StandingNotAllowed,
    /// 代理を任されたことを示す資料（第7章 3.4）。
    AgentMaterials,
    /// 専門家の確認前（前書きの `reviewed_at` が空）。
    TemplateUnreviewed,
    /// 元の投稿の URL が作品データに無い（利用者が入れる）。
    OriginalPostMissing,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Draft {
    /// 窓口の国の言語の本文。利用者の欄は `{欄}` のまま。
    pub text: String,
    /// 画面の言語の参考の訳（同じ種類のひな形。無ければ空）。
    pub translation: String,
    pub warnings: Vec<Warning>,
    /// 文言の鍵（第7章 3.2・3.2.1）。
    pub consent_texts: Vec<String>,
    pub user_fields: Vec<Field>,
    /// 添える物の鍵（第7章 3.3.1〜3.3.3）。
    pub attachments: Vec<String>,
    /// 利用者の欄を `[REDACTED]` にした写し（core-case の `filings/`）。
    pub redacted_copy: String,
    pub template_kind: String,
    pub template_version: String,
    pub lang: String,
}

pub struct DraftInput<'a> {
    pub case: Option<&'a CaseView>,
    /// 照合した作品（`work_refs` の先頭。呼ぶ側が渡す）。
    pub work: Option<&'a WorkView>,
    pub venue: &'a Venue,
    pub standing: Standing,
    /// 利用者が入れた欄（保存しない）。
    pub user_fields: &'a BTreeMap<String, String>,
    pub lang: Lang,
    /// `{date}` に入れる今日（`YYYY-MM-DD`）。
    pub today: String,
}

/// 様式Ａの「侵害されたとする権利」の選択肢（第7章 3.3.3 の 6）。
pub const RIGHT_CHOICES: [&str; 2] = [
    "公衆送信権（送信可能化権を含む。著作権法第23条）",
    "複製権（著作権法第21条）",
];

/// アプリが埋める欄の名前の別名（3言語）。
const ALIASES: &[(&str, &[&str])] = &[
    (
        "id",
        &["id", "識別番号", "识别编号", "identification number"],
    ),
    (
        "repost_url",
        &["repost URL", "転載の URL", "转载 URL", "転載 URL"],
    ),
    ("image_urls", &["image URLs", "画像の URL", "图片 URL"]),
    (
        "original_url",
        &["original URL", "元の投稿の URL", "原帖 URL"],
    ),
    (
        "work_description",
        &["work description", "作品の説明", "作品说明"],
    ),
    ("shoot_date", &["shoot date", "撮影の日", "拍摄日"]),
    ("date", &["date", "日付", "日期"]),
    ("platform", &["platform", "事業者名", "平台"]),
    ("match", &["match", "照合の結果", "比对结果"]),
    ("posted_at", &["posted at", "投稿の日時", "发布时间"]),
    ("image_size", &["image size", "画像の大きさ", "图片尺寸"]),
    ("right", &["right", "侵害されたとする権利", "被侵害的权利"]),
];

/// 欄の名前（3言語の別名）をアプリが埋める欄の正式の名前に。利用者の欄なら None。
pub fn canonical(name: &str) -> Option<&'static str> {
    let n = name.trim();
    ALIASES
        .iter()
        .find(|(_, al)| al.iter().any(|a| a.eq_ignore_ascii_case(n) || *a == n))
        .map(|(c, _)| *c)
}

/// `{欄}` の名前を出てきた順に（`{{` は除く）。
pub fn placeholders(body: &str) -> Vec<String> {
    let re = regex::Regex::new(r"\{([^{}\n]+)\}").unwrap();
    let mut out: Vec<String> = Vec::new();
    let cleaned = body.replace("{{", "\u{0}").replace("}}", "\u{1}");
    for c in re.captures_iter(&cleaned) {
        let n = c[1].trim().to_string();
        if !out.contains(&n) {
            out.push(n);
        }
    }
    out
}

fn parse_standing(s: &str) -> Vec<Standing> {
    s.split(',')
        .filter_map(|p| match p.trim().to_ascii_lowercase().as_str() {
            "copyright_holder" | "author" | "copyright" => Some(Standing::CopyrightHolder),
            "subject" | "portrait" => Some(Standing::Subject),
            "agent" | "authorized" => Some(Standing::Agent),
            _ => None,
        })
        .collect()
}

pub struct Drafter;

impl Drafter {
    /// ひな形（前書きつき）。無ければ None。
    pub fn templates(src: &dyn TemplateSource, kind: &str, lang: &str) -> Option<Template> {
        let d = src.template(kind, lang)?;
        let f = |k: &str| {
            d.front
                .get(k)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        };
        Some(Template {
            kind: f("kind").unwrap_or_else(|| kind.to_string()),
            lang: lang.to_string(),
            standing: f("standing")
                .map(|s| parse_standing(&s))
                .unwrap_or_default(),
            venue_kinds: f("venue_kinds")
                .map(|s| s.split(',').map(|x| x.trim().to_string()).collect())
                .unwrap_or_default(),
            version: f("version").unwrap_or_else(|| "0".into()),
            reviewed_by: f("reviewed_by"),
            reviewed_at: f("reviewed_at"),
            body: d.body,
        })
    }

    /// アプリが埋める値（事件記録と作品データから。第7章 3.1・3.3）。
    pub fn app_values(
        case: Option<&CaseView>,
        work: Option<&WorkView>,
        venue: &Venue,
        lang: Lang,
        today: &str,
    ) -> BTreeMap<&'static str, String> {
        let mut v: BTreeMap<&'static str, String> = BTreeMap::new();
        v.insert("date", today.to_string());
        v.insert(
            "platform",
            match lang {
                Lang::Ja => venue.name.ja.clone(),
                Lang::ZhHans => venue.name.zh.clone(),
                Lang::En => venue.name.en.clone(),
            },
        );
        if let Some(c) = case {
            let url = c
                .case
                .final_url
                .clone()
                .unwrap_or_else(|| c.case.url_normalized.clone());
            v.insert("repost_url", url);
            let imgs: Vec<String> = c
                .case
                .collection
                .fetched_images
                .iter()
                .map(|i| i.url.clone())
                .collect();
            if !imgs.is_empty() {
                v.insert("image_urls", imgs.join(", "));
            }
            if let Some(p) = &c.case.user_notes.posted_at_shown {
                v.insert("posted_at", p.clone());
            }
            if let Some(i) = c.case.collection.fetched_images.first() {
                if let (Some(w), Some(h)) = (i.width, i.height) {
                    v.insert(
                        "image_size",
                        format!("{w}x{h} {}", i.mime.clone().unwrap_or_default()),
                    );
                }
            }
            v.insert(
                "match",
                match c.case.match_level {
                    MatchLevel::Watermark => format!(
                        "watermark id {}",
                        c.case
                            .work_refs
                            .first()
                            .map(|w| w.work_id.clone())
                            .unwrap_or_default()
                    ),
                    MatchLevel::PdqNear | MatchLevel::PdqSimilar => format!(
                        "PDQ distance {}",
                        c.case
                            .work_refs
                            .first()
                            .and_then(|w| w.pdq_distance)
                            .unwrap_or(0)
                    ),
                    MatchLevel::Iscc => "ISCC content code".into(),
                    MatchLevel::OtherOwner => "other owner's watermark".into(),
                    MatchLevel::Unconfirmed => "unconfirmed".into(),
                },
            );
        }
        if let Some(w) = work {
            v.insert("id", w.data.id.display.clone());
            v.insert(
                "work_description",
                format!(
                    "{}{} {}x{}",
                    w.data
                        .shoot
                        .as_deref()
                        .map(|s| format!("{s} / "))
                        .unwrap_or_default(),
                    w.data.output.original_name,
                    w.data.original.width,
                    w.data.original.height
                ),
            );
            if let Some(d) = &w.data.original.date_time_original {
                v.insert("shoot_date", d.clone());
            }
            if let Some(p) = w.published.first() {
                v.insert("original_url", p.url.clone());
            }
        }
        v
    }

    /// 添える物の鍵（第7章 3.3.1〜3.3.3 の表）。
    pub fn attachments(kind: &str, standing: Standing) -> Vec<String> {
        let mut a = vec!["evidence_bundle".to_string(), "work_record".to_string()];
        match kind {
            "jp_form_a" => {
                a.extend(
                    [
                        "original_post",
                        "published_name",
                        "sales_page",
                        "registration_proof",
                        "identity_document",
                    ]
                    .map(String::from),
                );
            }
            "dmca" | "hosting" => a.push("original_post".into()),
            "cn_notice" => a.extend(["original_post", "registration_proof"].map(String::from)),
            _ => {}
        }
        if standing == Standing::Agent {
            a.push("agent_authorization".into());
        }
        a
    }

    /// 第7章 3.2・3.2.1 の文（鍵）。
    pub fn consent_texts(venue: &Venue, standing: Standing) -> Vec<String> {
        let c = venue
            .country
            .as_deref()
            .map(|c| c.to_ascii_lowercase())
            .unwrap_or_else(|| "generic".into());
        let mut out = vec![format!("guidance.consent.privacy.{c}")];
        if venue.country.is_some() {
            out.push(format!("guidance.consent.liability.{c}"));
        }
        out.push(format!(
            "guidance.consent.standing.{}",
            match standing {
                Standing::CopyrightHolder => "copyright_holder",
                Standing::Subject => "subject",
                Standing::Agent => "agent",
            }
        ));
        out.push("guidance.consent.agent_hint".into());
        out
    }

    /// ひな形の `{欄}` ごとに値を当てる。戻りは（本文の値、写しの値、利用者の欄、元の投稿の URL が無い）。
    #[allow(clippy::type_complexity)]
    fn values_for(
        body: &str,
        app: &BTreeMap<&'static str, String>,
        user: &BTreeMap<String, String>,
    ) -> (
        BTreeMap<String, Option<String>>,
        BTreeMap<String, Option<String>>,
        Vec<Field>,
        bool,
    ) {
        let mut values: BTreeMap<String, Option<String>> = BTreeMap::new();
        let mut redacted: BTreeMap<String, Option<String>> = BTreeMap::new();
        let mut user_fields = Vec::new();
        let mut missing_original = false;
        for name in placeholders(body) {
            let canon = canonical(&name);
            if canon == Some("original_url") && !app.contains_key("original_url") {
                missing_original = true;
            }
            if let Some(v) = canon.and_then(|c| app.get(c)) {
                values.insert(name.clone(), Some(v.clone()));
                redacted.insert(name.clone(), Some(v.clone()));
                continue;
            }
            let field_kind = if canon == Some("right") {
                FieldKind::Choice(RIGHT_CHOICES.iter().map(|s| s.to_string()).collect())
            } else {
                FieldKind::Text
            };
            let user_val = user
                .get(&name)
                .cloned()
                .or_else(|| (canon == Some("right")).then(|| RIGHT_CHOICES[0].to_string()));
            if let Some(v) = user_val {
                values.insert(name.clone(), Some(v));
            }
            redacted.insert(name.clone(), Some("[REDACTED]".into()));
            user_fields.push(Field {
                name,
                kind: field_kind,
                required: true,
            });
        }
        (values, redacted, user_fields, missing_original)
    }

    /// B-201。
    pub fn draft(src: &dyn TemplateSource, input: &DraftInput<'_>) -> Result<Draft, Event> {
        let kind = Venues::template_kind(input.venue, input.standing);
        let send_lang = lang_of_country(input.venue.country.as_deref());
        // ひな形が無い：REF-012（参照情報に要るファイルが無い。REF-004 は版の比較の番号で誤り。2026-10-11）
        let t = Self::templates(src, kind, send_lang).ok_or_else(|| crate::r#ref(12))?;
        let app = Self::app_values(
            input.case,
            input.work,
            input.venue,
            input.lang,
            &input.today,
        );
        let mut warnings = Vec::new();
        if !t.standing.is_empty() && !t.standing.contains(&input.standing) {
            warnings.push(Warning::StandingNotAllowed);
        }
        if !t.venue_kinds.is_empty() {
            let vk = match input.venue.kind {
                VenueKind::Platform => "platform",
                VenueKind::Cdn => "cdn",
                VenueKind::Hosting => "hosting",
                VenueKind::Generic => "generic",
            };
            if !t.venue_kinds.iter().any(|k| k == vk || k == "*") {
                warnings.push(Warning::StandingMismatch);
            }
        }
        if (input.standing == Standing::Subject)
            != (input.venue.notice == crate::venues::NoticeType::Portrait)
        {
            warnings.push(Warning::StandingMismatch);
        }
        if input.standing == Standing::Agent {
            warnings.push(Warning::AgentMaterials);
        }
        if t.reviewed_at.is_none() {
            warnings.push(Warning::TemplateUnreviewed);
        }
        if let Some(c) = input.case {
            if matches!(
                c.case.match_level,
                MatchLevel::Unconfirmed | MatchLevel::PdqSimilar | MatchLevel::OtherOwner
            ) {
                warnings.push(Warning::WeakMatch(c.case.match_level));
            }
        }
        // 値を当てる（アプリの値 → 利用者の値 → 空ける）
        let (values, redacted, user_fields, missing_original) =
            Self::values_for(&t.body, &app, input.user_fields);
        if missing_original {
            warnings.push(Warning::OriginalPostMissing);
        }
        warnings.dedup();
        let text = fill(&t.body, &values).text;
        let redacted_copy = fill(&t.body, &redacted).text;
        let screen = lang_code(input.lang);
        let translation = if screen != send_lang {
            Self::templates(src, kind, screen)
                .map(|tt| {
                    let (v, _, _, _) = Self::values_for(&tt.body, &app, input.user_fields);
                    fill(&tt.body, &v).text
                })
                .unwrap_or_default()
        } else {
            String::new()
        };
        Ok(Draft {
            text,
            translation,
            warnings,
            consent_texts: Self::consent_texts(input.venue, input.standing),
            user_fields,
            attachments: Self::attachments(kind, input.standing),
            redacted_copy,
            template_kind: kind.to_string(),
            template_version: t.version,
            lang: send_lang.to_string(),
        })
    }
}
