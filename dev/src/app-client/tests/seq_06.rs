// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! L1 S-06 対処の案内（T-L1-06）：事件から窓口と立場、確認なしでは文面を返さない、文面と訳、申立ての記録と期限、`.ics`、参照先。

use std::collections::BTreeMap;

use app_client::commands::{cases, guidance, startup as st};
use app_client::startup::Startup;
use app_client::testing::*;
use core_case::model::{CaseInput as Input, CommercialKind, Standing, TsaChoice, UserNotes};

#[test]
fn s06_guidance_from_case_to_filing_and_deadlines() {
    let base = serve_site(vec![]);
    let f = build_with(BuildOpts {
        online: true,
        site_base: Some(base.clone()),
        ..Default::default()
    });
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    st::record_consent(&f.app, "1", true).unwrap();
    let r = cases::register_case(
        &f.app,
        &Input {
            url: format!("{base}/post"),
            image: None,
            screenshots: vec![],
            wacz: None,
            capture_page: true,
            notes: UserNotes {
                account: Some("thief".into()),
                commercial: vec![CommercialKind::PaidDistribution],
                ..Default::default()
            },
            tsa: TsaChoice::Free,
            screen_opened_at: "2026-10-11T00:00:00Z".into(),
        },
    )
    .unwrap();
    let id = r.case.case_id.clone();
    // 1〜2 窓口と立場
    let o = guidance::guidance_options(&f.app, Some(&id), Some(Standing::CopyrightHolder)).unwrap();
    fixture("guidance_options", &o);
    assert_eq!(o.standing_choices.len(), 3);
    assert!(!o.venues.is_empty(), "手元の投稿先の窓口");
    // ICP の照会と書き出しは窓口でない（core-guidance の決め22）
    assert!(o.venues.iter().all(|v| v.id != "icp" && v.id != "export"));
    assert!(o
        .venues
        .iter()
        .all(|v| v.notice == core_guidance::venues::NoticeType::Copyright));
    let steps = guidance::operator_steps(&f.app, &id).unwrap();
    fixture("operator_steps", &steps);
    // 4〜6 文面（確認なしでは返さない）
    let venue = o.venues[0].id.clone();
    let no = guidance::guidance_draft(
        &f.app,
        &guidance::DraftRequest {
            case_id: Some(id.clone()),
            venue_id: venue.clone(),
            standing: Standing::CopyrightHolder,
            user_fields: BTreeMap::new(),
            consented: false,
        },
    )
    .unwrap();
    assert!(
        no.draft.is_none(),
        "個人情報の案内に確認が無ければ文面を返さない"
    );
    // 確認の文はチェックの前に返る（第7章 3.2・3.2.1・3.2.2）
    assert!(!no.consent.privacy.is_empty() && !no.consent.liability.is_empty());
    assert_eq!(no.consent.confirm, "core.guidance.confirm.copyright_holder");
    let yes = guidance::guidance_draft(
        &f.app,
        &guidance::DraftRequest {
            case_id: Some(id.clone()),
            venue_id: venue.clone(),
            standing: Standing::CopyrightHolder,
            user_fields: BTreeMap::new(),
            consented: true,
        },
    )
    .unwrap();
    fixture("guidance_draft", &yes);
    let draft = yes.draft.expect("文面");
    assert!(!draft.text.is_empty());
    // 7 申立ての記録と期限
    let due = guidance::record_filing(
        &f.app,
        &guidance::FilingInput {
            case_id: id.clone(),
            venue: venue.clone(),
            method: core_case::model::FilingMethod::Form,
            sent_at: Some("2026-10-11T00:00:00Z".into()),
            receipt_no: Some("R-1".into()),
            standing: Standing::CopyrightHolder,
            filing_copy: Some(draft.text.clone()),
        },
    )
    .unwrap();
    fixture("record_filing", &due);
    let d = cases::case_detail(&f.app, &id).unwrap();
    // 申し出た時の窓口を写して持つ（core-case の決め38）
    let filing = d
        .view
        .status
        .iter()
        .find_map(|s| s.row.filing.as_ref())
        .expect("申立て済みの行");
    let info = filing.venue_info.as_ref().expect("窓口の写し");
    assert_eq!(info.notice, "copyright");
    assert_eq!(info.kind, o.venues[0].kind.key());
    // 立場の候補に無い窓口は記録しない
    assert!(guidance::record_filing(
        &f.app,
        &guidance::FilingInput {
            case_id: id.clone(),
            venue: "no-such:copyright".into(),
            method: core_case::model::FilingMethod::Form,
            sent_at: None,
            receipt_no: None,
            standing: Standing::CopyrightHolder,
            filing_copy: None,
        },
    )
    .is_err());
    let refs = guidance::references(&f.app, Some("JP")).unwrap();
    fixture("references", &refs);
    assert!(!refs.laws.is_empty());
    assert_clean(&f);
    cleanup(f);
}
