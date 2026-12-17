// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! L1 S-06 対処の案内（T-L1-06）：事件から窓口と立場（3種）、確認なしでは文面を返さない、文面と訳、申立ての記録と期限、
//! `.ics`、参照先。

use std::collections::BTreeMap;

use app_client::commands::{cases, guidance, startup as st};
use app_client::startup::Startup;
use app_client::testing::*;
use core_case::model::{CaseInput as Input, CommercialKind, Standing, TsaChoice, UserNotes};
use core_guidance::drafter::Warning;
use core_guidance::venues::NoticeType;

/// 手元の転載ページの事件を1つ登録した組み立てと事件の番号。
fn setup() -> (Fx, String) {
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
    (f, id)
}

fn draft(
    f: &Fx,
    id: &str,
    venue: &str,
    standing: Standing,
    consented: bool,
) -> guidance::DraftView {
    guidance::guidance_draft(
        &f.app,
        &guidance::DraftRequest {
            case_id: Some(id.to_string()),
            venue_id: venue.to_string(),
            standing,
            user_fields: BTreeMap::new(),
            consented,
        },
    )
    .unwrap()
}

#[test]
fn s06_guidance_from_case_to_filing_and_deadlines() {
    let (f, id) = setup();
    // 1〜2 窓口と立場
    let o = guidance::guidance_options(&f.app, Some(&id), Some(Standing::CopyrightHolder)).unwrap();
    fixture("guidance_options", &o);
    assert_eq!(o.standing_choices.len(), 3);
    assert!(!o.venues.is_empty(), "手元の投稿先の窓口");
    // ICP の照会と書き出しは窓口でない（core-guidance の決め22）
    assert!(o.venues.iter().all(|v| v.id != "icp" && v.id != "export"));
    assert!(o.venues.iter().all(|v| v.notice == NoticeType::Copyright));
    // 第22条の方法による窓口を先に並べる（第7章 3.1。国は印から JP。段1設計 決め151）
    let jp = &o.venues[0];
    assert_eq!(jp.id, "loop:copyright_jp", "{:?}", o.venues);
    assert!(jp.jp_article22);
    assert_eq!(jp.country.as_deref(), Some("JP"));
    let steps = guidance::operator_steps(&f.app, &id).unwrap();
    fixture("operator_steps", &steps);
    // 4〜6 文面（確認なしでは返さない）
    let venue = jp.id.clone();
    let no = draft(&f, &id, &venue, Standing::CopyrightHolder, false);
    assert!(
        no.draft.is_none(),
        "個人情報の案内に確認が無ければ文面を返さない"
    );
    // 確認の文はチェックの前に返る（第7章 3.2・3.2.1・3.2.2）
    assert!(!no.consent.privacy.is_empty() && !no.consent.liability.is_empty());
    assert_eq!(no.consent.confirm, "core.guidance.confirm.copyright_holder");
    let yes = draft(&f, &id, &venue, Standing::CopyrightHolder, true);
    let draft = yes.draft.expect("文面");
    assert!(!draft.text.is_empty());
    // 日本の窓口は様式Ａの日本語（第7章 3.4）
    assert_eq!(draft.template_kind, "jp_form_a");
    assert_eq!(draft.lang, "ja");
    // 7 申立ての記録と期限（第7章 6.3：第22条の窓口から申し出た日から7日）
    let sent_at = "2026-10-11T00:00:00Z";
    let due = guidance::record_filing(
        &f.app,
        &guidance::FilingInput {
            case_id: id.clone(),
            venue: venue.clone(),
            method: core_case::model::FilingMethod::Form,
            sent_at: Some(sent_at.into()),
            receipt_no: Some("R-1".into()),
            standing: Standing::CopyrightHolder,
            filing_copy: Some(draft.text.clone()),
        },
    )
    .unwrap();
    fixture("record_filing", &due);
    // 期限の日は送った日時の地方時の暦の日から数える（第1章 10.7）
    let sent = time::OffsetDateTime::parse(sent_at, &time::format_description::well_known::Rfc3339)
        .unwrap();
    let want = core_common::clock::local_date(sent) + time::Duration::days(7);
    let d7 = due
        .iter()
        .find(|d| d.id == "jp7")
        .unwrap_or_else(|| panic!("第22条の7日の期限が無い：{due:?}"));
    assert_eq!(d7.due, want);
    // `.ics`：期限の日の終日の予定、3日前の知らせ、事件と期限の番号の UID（第7章 6.3）。75オクテットを超える行は
    // 折り返される（RFC 5545 3.1）ので、CRLF と続く空白1つを除いて開いてから見る
    let ics = std::fs::read_to_string(cases::export_ics(&f.app, &id, &f.root.join("ics")).unwrap())
        .unwrap()
        .replace("\r\n ", "")
        .replace("\r\n\t", "");
    let ymd = format!(
        "{:04}{:02}{:02}",
        want.year(),
        u8::from(want.month()),
        want.day()
    );
    assert!(ics.contains("BEGIN:VEVENT"), "{ics}");
    assert!(ics.contains(&format!("DTSTART;VALUE=DATE:{ymd}")), "{ics}");
    assert!(ics.contains("BEGIN:VALARM"), "{ics}");
    assert!(
        ics.contains(&format!("UID:{id}-{}@c2pa4cosplayer.nrsd.jp", d7.key)),
        "{ics}"
    );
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
    assert!(info.jp_article22);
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

/// T-L1-06 の立場3種と参考の訳（段1設計 決め151。第7章 3.1・3.2・3.4）。
#[test]
fn s06_standings_and_translation() {
    let (f, id) = setup();
    // 国の無い窓口は英語の文面で、画面の言語（日本語）の参考の訳を並べる。画面の試験の文面の fixture はこれ（訳の
    // ある形。G-17 の試験が原文と訳を並べるのを見る。fixture は1つの試験だけが書く）
    let ev = draft(&f, &id, "loop:copyright", Standing::CopyrightHolder, true);
    fixture("guidance_draft", &ev);
    let en = ev.draft.expect("文面");
    assert_eq!(en.lang, "en");
    assert!(!en.text.is_empty() && !en.translation.is_empty());
    assert_ne!(en.text, en.translation);
    // 被写体：候補は肖像の窓口だけ
    let o = guidance::guidance_options(&f.app, Some(&id), Some(Standing::Subject)).unwrap();
    assert!(
        !o.venues.is_empty() && o.venues.iter().all(|v| v.notice == NoticeType::Portrait),
        "{:?}",
        o.venues
    );
    assert!(o.venues.iter().any(|v| v.id == "loop:portrait"));
    let s = draft(&f, &id, "loop:portrait", Standing::Subject, true);
    assert_eq!(s.consent.confirm, "core.guidance.confirm.subject");
    let sd = s.draft.expect("文面");
    assert_eq!(sd.template_kind, "portrait");
    assert!(!sd.warnings.contains(&Warning::StandingMismatch));
    // 被写体の候補に著作権の窓口は無い（断る）
    assert!(guidance::guidance_draft(
        &f.app,
        &guidance::DraftRequest {
            case_id: Some(id.clone()),
            venue_id: "loop:copyright_jp".into(),
            standing: Standing::Subject,
            user_fields: BTreeMap::new(),
            consented: true,
        },
    )
    .is_err());
    // 代理：第22条の窓口で様式Ａの代理の形、委任の書類を添える
    let a = draft(&f, &id, "loop:copyright_jp", Standing::Agent, true);
    assert_eq!(a.consent.confirm, "core.guidance.confirm.agent");
    assert!(a
        .attachments
        .iter()
        .any(|k| k == "core.guidance.attachment.agent_authorization"));
    let ad = a.draft.expect("文面");
    assert_eq!(ad.template_kind, "jp_form_a_agent");
    assert!(ad.warnings.contains(&Warning::AgentMaterials));
    assert_clean(&f);
    cleanup(f);
}
