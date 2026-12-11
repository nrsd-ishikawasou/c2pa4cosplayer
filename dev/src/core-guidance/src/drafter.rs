// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 申立ての下書き（第7章 3。B-201）。ひな形は参照情報、欄は `{field}`、利用者の欄は保存しない。送る文は窓口の国の
//! 言語で埋め、参考の訳は画面の言語で埋める（段1設計 決め21）。確認の文・警告・添える物は文言の鍵で返す（決め23・24）。

use std::collections::BTreeMap;

use core_case::cases::CaseView;
use core_case::model::{FetchOutcome, MatchLevel, Standing};
use core_common::error::Event;
use core_common::text::{fill, text, Lang};
use core_ref::bundle::{Document, RefBundle};
use core_sign::model::WorkView;
use serde::{Deserialize, Serialize};

use crate::venues::{NoticeType, Venue, Venues};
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
    /// 選択肢は文言の鍵（画面は鍵の文を描き、選んだ鍵を利用者の値として返す）。
    Choice(Vec<String>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Field {
    /// ひな形の欄の名（利用者の値の鍵）。
    pub name: String,
    /// 見出しの文言の鍵（`core.guidance.field.<正式の名前>`。知らない欄は無い）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_key: Option<String>,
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
    /// ひな形の前書きの `venue_kinds` がこの窓口の種類を含まない。
    VenueKindNotAllowed,
    /// ひな形がその立場を許さない（前書きの `standing`）。
    StandingNotAllowed,
    /// 代理を任されたことを示す資料（第7章 3.4）。
    AgentMaterials,
    /// 専門家の確認前（前書きの `reviewed_at` が空）。
    TemplateUnreviewed,
    /// 元の投稿の URL が作品データに無い（利用者が入れる）。
    OriginalPostMissing,
}

impl Warning {
    /// 画面の文言の鍵（`core.guidance.warning.<名前>`）。
    pub fn key(&self) -> String {
        let name = match self {
            Warning::WeakMatch(level) => {
                return format!("core.guidance.warning.weak_match.{}", level_key(*level))
            }
            Warning::StandingMismatch => "standing_mismatch",
            Warning::VenueKindNotAllowed => "venue_kind_not_allowed",
            Warning::StandingNotAllowed => "standing_not_allowed",
            Warning::AgentMaterials => "agent_materials",
            Warning::TemplateUnreviewed => "template_unreviewed",
            Warning::OriginalPostMissing => "original_post_missing",
        };
        format!("core.guidance.warning.{name}")
    }
}

/// 文面の前に示す確認の文（第7章 3.2・3.2.1・3.2.2。DD-7-6）。どれも文言の鍵。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Consent {
    /// 個人情報が相手に渡ることの案内（窓口の国。国が無ければ3か国）と、代理人の案内。
    pub privacy: Vec<String>,
    /// 誤った・偽った申立ての責任（窓口の国。国が無ければ3か国）。
    pub liability: Vec<String>,
    /// 相手の反論の手続（窓口の国。国が無ければ3か国）と、反論の後の手段。
    pub counter: Vec<String>,
    /// 立場ごとの確認の文（チェックの文）。
    pub confirm: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Draft {
    /// 窓口の国の言語の本文。利用者の欄は `{欄}` のまま。
    pub text: String,
    /// 画面の言語の参考の訳（同じ種類のひな形。無ければ空）。
    pub translation: String,
    pub warnings: Vec<Warning>,
    pub consent: Consent,
    pub user_fields: Vec<Field>,
    /// 添える物の文言の鍵（第7章 3.3.1〜3.3.3）。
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
    /// 画面の言語（参考の訳の言語）。
    pub lang: Lang,
    /// `{date}` に入れる今日（`YYYY-MM-DD`）。
    pub today: String,
}

/// 様式Ａの「侵害されたとする権利」の選択肢（第7章 3.3.3 の6）。文言の鍵で、既定は先頭。
pub const RIGHT_CHOICES: [&str; 2] = [
    "core.guidance.right.public_transmission",
    "core.guidance.right.reproduction",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Owner {
    /// アプリが事件記録と作品データから埋める。
    App,
    /// 利用者が入れる（保存しない）。
    User,
}

/// 欄の正式の名前、別名（3言語）、埋める者（第7章 3.3.1〜3.3.4 の表の「埋める者」）。
const FIELDS: &[(&str, &[&str], Owner)] = &[
    (
        "id",
        &["id", "識別番号", "识别编号", "identification number"],
        Owner::App,
    ),
    (
        "repost_url",
        &["repost URL", "転載の URL", "转载 URL", "転載 URL"],
        Owner::App,
    ),
    (
        "image_urls",
        &["image URLs", "画像の URL", "图片 URL"],
        Owner::App,
    ),
    (
        "original_url",
        &["original URL", "元の投稿の URL", "原帖 URL"],
        Owner::App,
    ),
    (
        "work_description",
        &["work description", "作品の説明", "作品说明"],
        Owner::App,
    ),
    (
        "shoot_date",
        &["shoot date", "撮影の日", "拍摄日"],
        Owner::App,
    ),
    ("date", &["date", "日付", "日期"], Owner::App),
    ("platform", &["platform", "事業者名", "平台"], Owner::App),
    ("match", &["match", "照合の結果", "比对结果"], Owner::App),
    (
        "verification",
        &["verification", "確認の方法", "核实方法"],
        Owner::App,
    ),
    (
        "posted_at",
        &["posted at", "投稿の日時", "发布时间"],
        Owner::App,
    ),
    (
        "image_size",
        &["image size", "画像の大きさ", "图片尺寸"],
        Owner::App,
    ),
    (
        "right",
        &["right", "侵害されたとする権利", "被侵害的权利"],
        Owner::User,
    ),
    ("name", &["name", "氏名", "姓名"], Owner::User),
    ("address", &["address", "住所", "地址"], Owner::User),
    ("phone", &["phone", "電話", "电话"], Owner::User),
    ("email", &["email", "電子メール", "邮箱"], Owner::User),
    (
        "holder",
        &["holder", "権利者の氏名", "权利人姓名"],
        Owner::User,
    ),
];

/// 欄の名前（正式の名前か3言語の別名）を正式の名前に。知らない欄なら None。
pub fn canonical(name: &str) -> Option<&'static str> {
    let n = name.trim();
    FIELDS
        .iter()
        .find(|(c, al, _)| *c == n || al.iter().any(|a| a.eq_ignore_ascii_case(n) || *a == n))
        .map(|(c, _, _)| *c)
}

fn owner(canon: &str) -> Owner {
    FIELDS
        .iter()
        .find(|(c, _, _)| *c == canon)
        .map(|(_, _, o)| *o)
        .unwrap_or(Owner::User)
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

fn standing_key(s: Standing) -> &'static str {
    match s {
        Standing::CopyrightHolder => "copyright_holder",
        Standing::Subject => "subject",
        Standing::Agent => "agent",
    }
}

/// 照合の段の文言の名（`MatchLevel` の snake_case）。
fn level_key(level: MatchLevel) -> &'static str {
    match level {
        MatchLevel::Watermark => "watermark",
        MatchLevel::PdqNear => "pdq_near",
        MatchLevel::PdqSimilar => "pdq_similar",
        MatchLevel::Iscc => "iscc",
        MatchLevel::OtherOwner => "other_owner",
        MatchLevel::Unconfirmed => "unconfirmed",
    }
}

/// 照合の結果が弱い（第6章 4.1 の3つ。第7章 3.2.1 の上端の注意）。
pub fn weak_match(level: MatchLevel) -> bool {
    matches!(
        level,
        MatchLevel::Unconfirmed | MatchLevel::PdqSimilar | MatchLevel::OtherOwner
    )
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

    /// アプリが埋める値（事件記録と作品データから。第7章 3.1・3.3）。事業者の名と照合の文は `lang` で。
    pub(crate) fn app_values(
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
            // 取得がログインの頁へ回された等の時、最後の URL は転載の頁でない（段1設計 決め26）
            let url = match (c.case.fetch_outcome, &c.case.final_url) {
                (FetchOutcome::Ok, Some(u)) => u.clone(),
                _ => c.case.url_normalized.clone(),
            };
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
            let level = c.case.match_level;
            let first = c.case.work_refs.first();
            let mut args = BTreeMap::new();
            args.insert(
                "id".to_string(),
                first.map(|w| w.work_id.clone()).unwrap_or_default(),
            );
            args.insert(
                "distance".to_string(),
                first
                    .and_then(|w| w.pdq_distance)
                    .map(|d| d.to_string())
                    .unwrap_or_default(),
            );
            v.insert(
                "match",
                text(
                    &format!("core.guidance.match.{}", level_key(level)),
                    &args,
                    lang,
                ),
            );
            v.insert(
                "verification",
                text(
                    &format!("core.guidance.verify.{}", level_key(level)),
                    &BTreeMap::new(),
                    lang,
                ),
            );
        }
        if let Some(w) = work {
            v.insert("id", w.data.id.display.clone());
            v.insert(
                "work_description",
                // 撮影の名前は表示の訂正の後（第3章 7.2 の correction。段1設計 決め31）
                format!(
                    "{}{} {}x{}",
                    w.shoot_now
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

    /// 添える物の文言の鍵（第7章 3.3.1〜3.3.3 の表）。代理の形は元の種類の物に代理の資料を足す。
    pub fn attachments(kind: &str, standing: Standing) -> Vec<String> {
        let mut a = vec!["evidence_bundle", "work_record"];
        match kind.trim_end_matches("_agent") {
            "jp_form_a" => a.extend([
                "original_post",
                "published_name",
                "sales_page",
                "registration_proof",
                "identity_document",
            ]),
            "dmca" | "hosting" => a.push("original_post"),
            "cn_notice" => a.extend(["original_post", "registration_proof"]),
            _ => {}
        }
        if standing == Standing::Agent {
            a.push("agent_authorization");
        }
        a.into_iter()
            .map(|n| format!("core.guidance.attachment.{n}"))
            .collect()
    }

    /// 文面の前に示す確認の文の鍵（第7章 3.2・3.2.1・3.2.2。段1設計 決め23）。
    pub fn consent(venue: &Venue, standing: Standing) -> Consent {
        let countries: &[&str] = match venue.country.as_deref() {
            Some("US") => &["us"],
            Some("CN") => &["cn"],
            Some("JP") => &["jp"],
            _ => &["us", "cn", "jp"],
        };
        let keys = |group: &str| -> Vec<String> {
            countries
                .iter()
                .map(|c| format!("core.guidance.{group}.{c}"))
                .collect()
        };
        let mut privacy = keys("privacy");
        privacy.push("core.guidance.privacy.agent".into());
        let liability = keys("liability");
        let mut counter = keys("counter");
        counter.push("core.guidance.counter.after".into());
        Consent {
            privacy,
            liability,
            counter,
            confirm: format!("core.guidance.confirm.{}", standing_key(standing)),
        }
    }

    /// ひな形の `{欄}` ごとに値を当てる。戻りは（本文の値、写しの値、利用者の欄、元の投稿の URL が無い）。
    #[allow(clippy::type_complexity)]
    fn values_for(
        body: &str,
        app: &BTreeMap<&'static str, String>,
        user: &BTreeMap<String, String>,
        lang: Lang,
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
            if let Some(v) = canon
                .filter(|c| owner(c) == Owner::App)
                .and_then(|c| app.get(c))
            {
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
                let v = if RIGHT_CHOICES.contains(&v.as_str()) {
                    text(&v, &BTreeMap::new(), lang)
                } else {
                    v
                };
                values.insert(name.clone(), Some(v));
            }
            redacted.insert(name.clone(), Some("[REDACTED]".into()));
            user_fields.push(Field {
                label_key: canon.map(|c| format!("core.guidance.field.{c}")),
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
        let send = lang_of_country(input.venue.country.as_deref());
        // ひな形が無い：REF-012（参照情報に要るファイルが無い。台帳）。無いファイルの道（言語は送る文の言語）を引数に
        // （台帳「無いファイルの名前と言語を示し」。段1設計 決め32。道の形は第7章のひな形の置き場）
        let t = Self::templates(src, kind, lang_code(send)).ok_or_else(|| {
            let mut e = crate::r#ref(12);
            e.args.push(core_common::error::Arg::Text(format!(
                "templates/{kind}.{}.md",
                lang_code(send)
            )));
            e
        })?;
        let app = Self::app_values(input.case, input.work, input.venue, send, &input.today);
        let mut warnings = Vec::new();
        if !t.standing.is_empty() && !t.standing.contains(&input.standing) {
            warnings.push(Warning::StandingNotAllowed);
        }
        if !t.venue_kinds.is_empty()
            && !t
                .venue_kinds
                .iter()
                .any(|k| k == input.venue.kind.key() || k == "*")
        {
            warnings.push(Warning::VenueKindNotAllowed);
        }
        if (input.standing == Standing::Subject) != (input.venue.notice == NoticeType::Portrait) {
            warnings.push(Warning::StandingMismatch);
        }
        if input.standing == Standing::Agent {
            warnings.push(Warning::AgentMaterials);
        }
        if t.reviewed_at.is_none() {
            warnings.push(Warning::TemplateUnreviewed);
        }
        if let Some(c) = input.case {
            if weak_match(c.case.match_level) {
                warnings.push(Warning::WeakMatch(c.case.match_level));
            }
        }
        // 値を当てる（アプリの値 → 利用者の値 → 空ける）
        let (values, redacted, user_fields, missing_original) =
            Self::values_for(&t.body, &app, input.user_fields, send);
        if missing_original {
            warnings.push(Warning::OriginalPostMissing);
        }
        let text = fill(&t.body, &values).text;
        let redacted_copy = fill(&t.body, &redacted).text;
        let translation = if input.lang != send {
            Self::templates(src, kind, lang_code(input.lang))
                .map(|tt| {
                    let app_screen = Self::app_values(
                        input.case,
                        input.work,
                        input.venue,
                        input.lang,
                        &input.today,
                    );
                    let (v, _, _, _) =
                        Self::values_for(&tt.body, &app_screen, input.user_fields, input.lang);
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
            consent: Self::consent(input.venue, input.standing),
            user_fields,
            attachments: Self::attachments(kind, input.standing),
            redacted_copy,
            template_kind: kind.to_string(),
            template_version: t.version,
            lang: lang_code(send).to_string(),
        })
    }
}
