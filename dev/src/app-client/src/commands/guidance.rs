// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-287：G-17（第7章）。

use std::collections::BTreeMap;

use core_case::cases::Cases;
use core_case::model::{Filing, FilingMethod, Standing, StatusKind, StatusRow};
use core_case::status::Status;
use core_common::error::Event;
use core_guidance::deadlines::DeadlineDue;
use core_guidance::drafter::{Draft, DraftInput, Drafter};
use core_guidance::laws::{LawRefs, Registration};
use core_guidance::operator::{OperatorStep as Step, OperatorSteps};
use core_guidance::venues::{Venue, Venues};
use core_ref::bundle::Law;
use core_sign::works::Query;
use serde::{Deserialize, Serialize};

use crate::{inp, App};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct GuidanceOptions {
    pub venues: Vec<Venue>,
    pub operator_steps: Vec<Step>,
    pub standing_choices: Vec<Standing>,
}

/// 1〜2：立場と窓口（CDN・ホスティングは whois から）。`case` が無ければ G-24 からの一般の案内。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn guidance_options(app: &App, case_id: Option<&str>) -> Result<GuidanceOptions, Event> {
    let bundle = app.bundle()?;
    let platforms = bundle.platforms();
    let env = app.case_env();
    let view = match case_id {
        Some(id) => Some(Cases::new(&env).case(id)?),
        None => None,
    };
    let whois = view.as_ref().and_then(|v| v.case.whois.as_ref());
    Ok(GuidanceOptions {
        venues: Venues::options(view.as_ref(), &platforms, whois),
        operator_steps: OperatorSteps::operator_steps(whois, &platforms),
        standing_choices: vec![
            Standing::CopyrightHolder,
            Standing::Subject,
            Standing::Agent,
        ],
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
    pub consent_texts: Vec<String>,
    pub attachments: Vec<String>,
}

/// 4〜6：ひな形（原文と訳、警告、空けた欄）。チェックが無ければ確認の文言だけ返す。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn guidance_draft(app: &App, req: &DraftRequest) -> Result<DraftView, Event> {
    let bundle = app.bundle()?;
    let env = app.case_env();
    let view = match &req.case_id {
        Some(id) => Some(Cases::new(&env).case(id)?),
        None => None,
    };
    let whois = view.as_ref().and_then(|v| v.case.whois.as_ref());
    let venues = Venues::options(view.as_ref(), &bundle.platforms(), whois);
    let venue = venues
        .into_iter()
        .find(|v| v.id == req.venue_id)
        .ok_or_else(|| inp(1))?;
    let consent_texts = Drafter::consent_texts(&venue, req.standing);
    let kind = Venues::template_kind(&venue, req.standing);
    let attachments = Drafter::attachments(kind, req.standing);
    if !req.consented {
        return Ok(DraftView {
            draft: None,
            consent_texts,
            attachments,
        });
    }
    let works = app.works.works(&Query::default());
    let work = view.as_ref().and_then(|v| {
        v.case
            .work_refs
            .first()
            .and_then(|r| works.iter().find(|w| w.data.id.display == r.work_id))
    });
    let d = crate::today();
    let draft = Drafter::draft(
        &bundle,
        &DraftInput {
            case: view.as_ref(),
            work,
            venue: &venue,
            standing: req.standing,
            user_fields: &req.user_fields,
            lang: app.lang(),
            today: format!("{:04}-{:02}-{:02}", d.year(), u8::from(d.month()), d.day()),
        },
    )?;
    Ok(DraftView {
        draft: Some(draft),
        consent_texts,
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

/// 「申立て済み」の記録（第6章 6.1）と期限。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn record_filing(app: &App, input: &FilingInput) -> Result<Vec<DeadlineDue>, Event> {
    let row = StatusRow {
        schema: "nrsd.status/1".into(),
        kind: StatusKind::Filed,
        at: crate::rfc3339(crate::now()),
        filing: Some(Filing {
            venue: input.venue.clone(),
            method: input.method,
            sent_at: input
                .sent_at
                .clone()
                .unwrap_or_else(|| crate::rfc3339(crate::now())),
            receipt_no: input.receipt_no.clone(),
            standing: input.standing,
            copy_sha256: None,
        }),
        response: None,
        check: None,
        timestamps: vec![],
        reason: None,
        evidence_hashes_sha256: None,
        memo: None,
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
    pub further_steps: Vec<Registration>,
}

/// 「さらに備えるには」（第12章 3.2 の表）と法令の参照。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn references(app: &App, country: Option<&str>) -> Result<References, Event> {
    let bundle = app.bundle()?;
    Ok(References {
        laws: LawRefs::references(country, &bundle.laws()),
        further_steps: LawRefs::further_steps(country),
    })
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn operator_steps(app: &App, case_id: &str) -> Result<Vec<Step>, Event> {
    Ok(guidance_options(app, Some(case_id))?.operator_steps)
}
