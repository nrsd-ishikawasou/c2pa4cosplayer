// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-287：G-17（第7章）。

use std::collections::BTreeMap;

use core_case::cases::{CaseView, Cases};
use core_case::model::{
    Filing, FilingMethod, MatchLevel, Standing, StatusKind, StatusRow, VenueInfo,
};
use core_case::status::Status;
use core_common::error::Event;
use core_guidance::deadlines::DeadlineDue;
use core_guidance::drafter::{weak_match, Consent, Draft, DraftInput, Drafter};
use core_guidance::laws::LawRefs;
use core_guidance::operator::{OperatorStep as Step, OperatorSteps};
use core_guidance::venues::{Venue, Venues};
use core_ref::bundle::Law;
use serde::{Deserialize, Serialize};

use crate::{inp, App};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct GuidanceOptions {
    /// 立場で絞った申立ての窓口（立場が無い時は空。第7章 3.4、core-guidance の段1設計 決め22）。
    pub venues: Vec<Venue>,
    pub operator_steps: Vec<Step>,
    pub standing_choices: Vec<Standing>,
    /// 照合の結果が弱い時の段（第7章 3.2.1 の上端の注意）。
    pub weak_match: Option<MatchLevel>,
    /// 委任 `reference` の期限から30日を過ぎた（G-17 の上端に示す。第8章 3.4 の表の5。core-ref の決め17。段1設計 決め40）。
    pub reference_overdue: bool,
    /// 参照情報を網で最後に確かめた日時（上端の文の `{date}`。RFC 3339、まだなら「—」。段1設計 決め105 (c)）。
    #[serde(default)]
    pub reference_last_check: String,
}

fn case_view(app: &App, case_id: Option<&str>) -> Result<Option<CaseView>, Event> {
    let env = app.case_env();
    match case_id {
        Some(id) => Ok(Some(Cases::new(&env).case(id)?)),
        None => Ok(None),
    }
}

/// 1〜3：立場と窓口（CDN・ホスティングは whois から）。`case` が無ければ G-24 からの一般の案内（窓口なし）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn guidance_options(
    app: &App,
    case_id: Option<&str>,
    standing: Option<Standing>,
) -> Result<GuidanceOptions, Event> {
    let bundle = app.bundle()?;
    let platforms = bundle.platforms();
    let view = case_view(app, case_id)?;
    let whois = view.as_ref().and_then(|v| v.case.whois.as_ref());
    Ok(GuidanceOptions {
        venues: standing
            .map(|s| Venues::options(view.as_ref(), &platforms, whois, s))
            .unwrap_or_default(),
        operator_steps: OperatorSteps::operator_steps(whois, &platforms),
        standing_choices: vec![
            Standing::CopyrightHolder,
            Standing::Subject,
            Standing::Agent,
        ],
        weak_match: view
            .as_ref()
            .map(|v| v.case.match_level)
            .filter(|l| weak_match(*l)),
        reference_overdue: app.ref_store.reference_overdue(),
        reference_last_check: crate::notices::last_ref_check(app),
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct DraftRequest {
    pub case_id: Option<String>,
    pub venue_id: String,
    pub standing: Standing,
    #[serde(default)]
    pub user_fields: BTreeMap<String, String>,
    /// 3.2 の案内と立場ごとの確認にチェックした（無ければ文面を返さない）。
    #[serde(default)]
    pub consented: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct DraftView {
    pub draft: Option<Draft>,
    /// 文面の前に示す確認の文（第7章 3.2・3.2.1・3.2.2。DD-7-6）。
    pub consent: Consent,
    pub attachments: Vec<String>,
}

/// 立場で絞った候補から窓口を探す（候補に無い窓口は断る）。
fn find_venue(
    app: &App,
    view: Option<&CaseView>,
    venue_id: &str,
    standing: Standing,
) -> Result<Venue, Event> {
    let bundle = app.bundle()?;
    let whois = view.and_then(|v| v.case.whois.as_ref());
    Venues::options(view, &bundle.platforms(), whois, standing)
        .into_iter()
        .find(|v| v.id == venue_id)
        .ok_or_else(|| inp(24))
}

/// 4〜6：確認の文を先に返し、チェックの後にひな形（原文と訳、警告、空けた欄）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn guidance_draft(app: &App, req: &DraftRequest) -> Result<DraftView, Event> {
    let bundle = app.bundle()?;
    let view = case_view(app, req.case_id.as_deref())?;
    let venue = find_venue(app, view.as_ref(), &req.venue_id, req.standing)?;
    let consent = Drafter::consent(&venue, req.standing);
    let kind = Venues::template_kind(&venue, req.standing);
    let attachments = Drafter::attachments(kind, req.standing);
    if !req.consented {
        return Ok(DraftView {
            draft: None,
            consent,
            attachments,
        });
    }
    // 事件の作品は索引で流れを引いて1つだけ読む（全部の作品を読まない。段1設計 決め78 (b)）
    let work = view
        .as_ref()
        .and_then(|v| v.case.work_refs.first())
        .and_then(|r| app.works.work(&r.work_id));
    let d = core_common::clock::local_today();
    let draft = Drafter::draft(
        &bundle,
        &DraftInput {
            case: view.as_ref(),
            work: work.as_ref(),
            venue: &venue,
            standing: req.standing,
            user_fields: &req.user_fields,
            lang: app.lang(),
            today: format!("{:04}-{:02}-{:02}", d.year(), u8::from(d.month()), d.day()),
        },
    )?;
    Ok(DraftView {
        draft: Some(draft),
        consent,
        attachments,
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct FilingInput {
    pub case_id: String,
    pub venue: String,
    pub method: FilingMethod,
    pub sent_at: Option<String>,
    pub receipt_no: Option<String>,
    pub standing: Standing,
    /// `[REDACTED]` 済みの写し（`Draft::redacted_copy`）。
    pub filing_copy: Option<String>,
}

/// 「申立て済み」の記録（第6章 6.1）と期限。窓口は立場の候補から探し、申し出た時の窓口を写して持つ
/// （core-guidance の段1設計 決め16、core-case の決め38）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn record_filing(app: &App, input: &FilingInput) -> Result<Vec<DeadlineDue>, Event> {
    let view = case_view(app, Some(&input.case_id))?;
    let venue = find_venue(app, view.as_ref(), &input.venue, input.standing)?;
    let row = StatusRow {
        filing: Some(Filing {
            venue: venue.id.clone(),
            method: input.method,
            sent_at: input
                .sent_at
                .clone()
                .unwrap_or_else(|| crate::rfc3339(crate::now())),
            receipt_no: input.receipt_no.clone(),
            standing: input.standing,
            copy_sha256: None,
            venue_info: Some(VenueInfo {
                kind: venue.kind.key().to_string(),
                notice: venue.notice.key().to_string(),
                country: venue.country.clone(),
                jp_article22: venue.jp_article22,
            }),
        }),
        ..StatusRow::new(StatusKind::Filed, crate::rfc3339(crate::now()))
    };
    Status::new(&app.case_env()).append_status(
        &input.case_id,
        row,
        input.filing_copy.as_deref(),
    )?;
    Ok(super::cases::case_deadlines(app, &input.case_id))
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct References {
    pub laws: Vec<Law>,
    /// 「さらに備えるには」（第12章 3.2）：`laws.json` の登録の行。
    pub further_steps: Vec<Law>,
}

/// 「さらに備えるには」（第12章 3.2）と法令の参照。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn references(app: &App, country: Option<&str>) -> Result<References, Event> {
    let bundle = app.bundle()?;
    let laws = bundle.laws();
    Ok(References {
        laws: LawRefs::references(country, &laws),
        further_steps: LawRefs::further_steps(country, &laws),
    })
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn operator_steps(app: &App, case_id: &str) -> Result<Vec<Step>, Event> {
    Ok(guidance_options(app, Some(case_id), None)?.operator_steps)
}
