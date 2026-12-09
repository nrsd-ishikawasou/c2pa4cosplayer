// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 手順9・10：第7章 2・3・5・6.3、第12章 3.2 の確かめ。参照情報は手元の行で作る。

use std::collections::BTreeMap;

use core_case::cases::CaseView;
use core_case::model::*;
use core_common::clock::ClockStamp;
use core_common::text::Lang;
use core_ref::bundle::{Deadline as Rule, Law, PathEntry, PlatformRow, Text3, Window, Windows};
use core_sign::model::*;
use time::macros::date;

use crate::deadlines::{AlarmKind, DeadlineEvent, Deadlines, StandardCalendar, Trigger};
use crate::drafter::{placeholders, DraftInput, Drafter, FieldKind, Warning};
use crate::laws::LawRefs;
use crate::operator::{OperatorStep, OperatorSteps};
use crate::venues::{Method, NoticeType, VenueKind, Venues};
use crate::{lang_code, lang_of_country, Standing};

fn t3(ja: &str, zh: &str, en: &str) -> Text3 {
    Text3 {
        ja: ja.into(),
        zh: zh.into(),
        en: en.into(),
    }
}

fn row(id: &str, en: &str, copyright: Option<Window>, portrait: Option<Window>) -> PlatformRow {
    PlatformRow {
        id: id.into(),
        name: t3(en, en, en),
        hosts: vec![format!("{id}.test")],
        paths: vec![PathEntry {
            kind: "post".into(),
            glob: "/*".into(),
        }],
        profile_limit: None,
        c2pa_survives: Some(false),
        windows: Windows {
            copyright,
            copyright_jp: None,
            portrait,
        },
        sources: vec!["https://src.test".into()],
        checked_at: "2026-10-01".into(),
        tests: vec![],
    }
}

fn win(url: &str, method: &str, jp22: bool, country: Option<&str>) -> Window {
    Window {
        url: Some(url.into()),
        method: method.into(),
        jp_art22: jp22,
        notes: None,
        country: country.map(String::from),
    }
}

fn platforms() -> Vec<PlatformRow> {
    vec![
        row(
            "x",
            "X",
            Some(win(
                "https://help.x.com/en/forms",
                "form",
                false,
                Some("US"),
            )),
            Some(win("https://help.x.com/privacy", "form", false, Some("US"))),
        ),
        row(
            "x_jp",
            "X (Japan)",
            Some(win(
                "https://help.x.com/ja/forms/japan-report",
                "form",
                true,
                None,
            )),
            None,
        ),
        row(
            "weibo",
            "Weibo",
            Some(win("https://kefu.weibo.com", "app", false, Some("CN"))),
            None,
        ),
        row(
            "cloudflare",
            "Cloudflare",
            Some(win(
                "https://abuse.cloudflare.com",
                "form",
                false,
                Some("US"),
            )),
            None,
        ),
    ]
}

fn whois(org: &str, abuse: &str, icp: Option<&str>) -> WhoisResult {
    WhoisResult {
        host: "site.test".into(),
        dns: DnsRecord {
            a: vec!["203.0.113.5".into()],
            ..Default::default()
        },
        ip_rdap: vec![IpRdap {
            ip: "203.0.113.5".into(),
            org: Some(org.into()),
            country: Some("US".into()),
            abuse_email: vec![abuse.into()],
            ..Default::default()
        }],
        domain_rdap: Some(DomainRdap {
            registrar: Some("Reg Inc".into()),
            abuse_email: vec!["abuse@reg.test".into()],
            ..Default::default()
        }),
        icp: icp.map(String::from),
        failures: vec![],
    }
}

fn case_view(platform: Option<&str>, level: MatchLevel, whois: Option<WhoisResult>) -> CaseView {
    CaseView {
        case: Case {
            schema: "nrsd.case/1".into(),
            case_id: "C0192f3a0-0000-7000-8000-000000000001".into(),
            source: Source::Manual,
            url: "https://site.test/p/1?utm=x".into(),
            url_normalized: "https://site.test/p/1".into(),
            host: "site.test".into(),
            final_url: Some("https://site.test/p/1".into()),
            platform: platform.map(String::from),
            fetch_outcome: FetchOutcome::Ok,
            page_capture_declined: false,
            match_level: level,
            work_refs: vec![WorkRef {
                work_id: "P0KT0-G82CJ-B2M".into(),
                original_sha256: "0".repeat(64),
                level,
                pdq_distance: Some(3),
                created_at: "2026-10-01T00:00:00Z".into(),
            }],
            evidence: vec![],
            whois,
            user_notes: UserNotes {
                posted_at_shown: Some("2026-09-30 12:00".into()),
                ..Default::default()
            },
            rights_ref: None,
            violations: vec![],
            signer: SignerRef {
                cert_serial: "01".into(),
                notice_code: "NRSD-00000000000000000000".into(),
            },
            collection: Collection {
                fetched_images: vec![FetchedImage {
                    url: "https://site.test/big.jpg".into(),
                    sha256: "1".repeat(64),
                    size: 10,
                    mime: Some("image/jpeg".into()),
                    width: Some(1280),
                    height: Some(960),
                    pdq: None,
                }],
                ..Default::default()
            },
            icp: None,
        },
        seq: 1,
        device: "DEVICE01".into(),
        clock: ClockStamp {
            wall: time::OffsetDateTime::UNIX_EPOCH,
            skew: None,
            mono: 1,
            estimated: false,
            jumped: false,
        },
        status: vec![],
        withdrawn: false,
        timestamp_pending: false,
        last_checked: None,
        latest_kind: StatusKind::Registered,
        chain_broken: false,
    }
}

fn work(published: Option<&str>) -> WorkView {
    WorkView {
        data: WorkData {
            schema: "nrsd.work/1".into(),
            id: WorkIdRecord {
                display: "P0KT0-G82CJ-B2M".into(),
                hex: "1604f408204c92c5".into(),
            },
            stream: Stream::Sns,
            original: Original {
                sha256: "0".repeat(64),
                format: "jpg".into(),
                width: 4000,
                height: 3000,
                pdq: None,
                pdq_quality: None,
                path: "/photos/IMG_0001.jpg".into(),
                versions: vec![],
                date_time_original: Some("2026:09:20 10:00:00".into()),
            },
            output: Output {
                sha256: "1".repeat(64),
                format: "jpg".into(),
                width: 1080,
                height: 810,
                pdq: "0".repeat(64),
                pdq_quality: Some(100),
                iscc: Some("ISCC:X".into()),
                iscc_content: Some("ISCC:X".into()),
                file_name: "IMG_0001_P0KT0-G82CJ-B2M.jpg".into(),
                original_name: "IMG_0001.jpg".into(),
                name_fix: None,
                locations: vec![],
            },
            manifest: String::new(),
            rights: Rights {
                scope_id: "P2+A1".into(),
                scope_version: 1,
                enclosure_hashes: None,
                ref_version: 1,
                text_file_hashes: vec![],
            },
            co_rights: None,
            grantor: None,
            signer: SignerRecord {
                cert_serial: "01".into(),
                root_sha256: "2".repeat(64),
            },
            tsa: TsaRecord {
                state: TsaState::Pending,
                responses: vec![],
            },
            app: AppInfo {
                app_version: "0.1.0".into(),
                c2pa_version: "x".into(),
                watermark_variant: "Q".into(),
                watermark_model_version: "x".into(),
                color_engine: "moxcms".into(),
                pdq_threshold: 31,
            },
            created_at: "2026-10-01T00:00:00Z".into(),
            duplicate_of: None,
            ingredients: vec![],
            shoot: Some("秋".into()),
            batch_id: "b".into(),
        },
        corrections: vec![],
        published: published
            .map(|u| {
                vec![Published {
                    url: u.into(),
                    platform: None,
                    posted_on: None,
                }]
            })
            .unwrap_or_default(),
        stream: "works/2026/b".into(),
        seq: 1,
    }
}

fn templates() -> BTreeMap<(String, String), String> {
    let mut m = BTreeMap::new();
    m.insert(("dmca".to_string(), "en".to_string()), "---\nkind: dmca\nstanding: copyright_holder, agent\nvenue_kinds: platform, cdn, hosting\nversion: 3\nreviewed_by: counsel\nreviewed_at: 2026-09-01\n---\nOriginal work: {work description}. Identification number: {id}. Originally published at: {original URL}.\nInfringing material: {repost URL}, image(s): {image URLs}.\nContact: {name}, {address}, {phone}, {email}.\nSignature: {name}  Date: {date}\n".into());
    m.insert(("dmca".to_string(), "ja".to_string()), "---\nkind: dmca\nversion: 3\n---\n元の作品：{作品の説明}。識別番号：{識別番号}。元の投稿：{元の投稿の URL}。\n侵害物：{転載の URL}、画像：{画像の URL}。\n連絡先：{name}、{address}、{phone}、{email}。\n署名：{name}　日付：{日付}\n".into());
    m.insert(("jp_form_a".to_string(), "ja".to_string()), "---\nkind: jp_form_a\nstanding: copyright_holder\nversion: 1\n---\n私は、貴社が管理する URL：{転載の URL} に掲載されている情報の流通は、私が有する{侵害されたとする権利}を侵害しています。\n5 著作物等の説明：{作品の説明}（識別番号 {識別番号}、撮影日 {撮影の日}）\n申出者の氏名：{氏名}\n".into());
    m.insert(("portrait".to_string(), "en".to_string()), "---\nkind: portrait\nstanding: subject\nversion: 1\n---\nURL: {repost URL}. I am the person depicted. Contact: {email}.\n".into());
    m.insert(
        ("hosting".to_string(), "en".to_string()),
        "---\nkind: hosting\nversion: 1\n---\nAbuse report for {repost URL}. Contact: {email}.\n"
            .into(),
    );
    m
}

#[test]
fn venues_platform_cdn_hosting_icp_and_export() {
    let p = platforms();
    let w = whois(
        "Cloudflare, Inc.",
        "abuse@cf.test",
        Some("沪ICP备12345678号"),
    );
    let cv = case_view(Some("x"), MatchLevel::Watermark, Some(w));
    let v = Venues::options(Some(&cv), &p, None);
    let ids: Vec<&str> = v.iter().map(|x| x.id.as_str()).collect();
    assert_eq!(
        ids,
        vec![
            "x:copyright",
            "x:portrait",
            "cloudflare:copyright",
            "rdap:abuse@cf.test",
            "rdap:abuse@reg.test",
            "icp",
            "export"
        ]
    );
    assert_eq!(v[0].kind, VenueKind::Platform);
    assert_eq!(v[0].country.as_deref(), Some("US"));
    assert_eq!(v[1].notice, NoticeType::Portrait);
    assert_eq!(v[2].kind, VenueKind::Cdn);
    assert_eq!(v[3].kind, VenueKind::Hosting);
    assert_eq!(v[3].method, Method::Email("abuse@cf.test".into()));
    assert_eq!(v[3].name.en, "Cloudflare, Inc.");
    assert_eq!(v[4].name.en, "Reg Inc");
    assert_eq!(v[5].note.as_deref(), Some("沪ICP备12345678号"));
    assert_eq!(v[6].method, Method::None);
    // 事件なし（G-24）
    let none = Venues::options(None, &p, None);
    assert_eq!(none.len(), 1);
    assert_eq!(none[0].id, "export");
    // 第22条の窓口は国なしでも JP
    let cv2 = case_view(Some("x_jp"), MatchLevel::Watermark, None);
    let v2 = Venues::options(Some(&cv2), &p, None);
    assert_eq!(v2[0].country.as_deref(), Some("JP"));
    assert!(v2[0].jp_article22);
    let cv3 = case_view(Some("weibo"), MatchLevel::Watermark, None);
    let v3 = Venues::options(Some(&cv3), &p, None);
    assert_eq!(v3[0].method, Method::App);
}

/// 第22条の方法による窓口（第7章 2.1 の `copyright_jp`）は、本国の法の窓口とは別の候補になる。
#[test]
fn copyright_jp_window_becomes_a_second_copyright_venue() {
    let mut r = row(
        "x2",
        "X2",
        Some(win("https://x2.test/dmca", "form", false, Some("US"))),
        None,
    );
    r.windows.copyright_jp = Some(win("https://x2.test/jp", "form", true, Some("JP")));
    let v = Venues::options(
        Some(&case_view(Some("x2"), MatchLevel::Watermark, None)),
        std::slice::from_ref(&r),
        None,
    );
    assert_eq!(v[0].id, "x2:copyright");
    assert_eq!(v[0].country.as_deref(), Some("US"));
    assert_eq!(v[1].id, "x2:copyright_jp");
    assert_eq!(v[1].notice, NoticeType::Copyright);
    assert_eq!(v[1].country.as_deref(), Some("JP"));
    assert!(v[1].jp_article22);
}

#[test]
fn template_kind_by_standing_and_country() {
    let p = platforms();
    let us = &Venues::options(
        Some(&case_view(Some("x"), MatchLevel::Watermark, None)),
        &p,
        None,
    )[0];
    let jp = &Venues::options(
        Some(&case_view(Some("x_jp"), MatchLevel::Watermark, None)),
        &p,
        None,
    )[0];
    let cn = &Venues::options(
        Some(&case_view(Some("weibo"), MatchLevel::Watermark, None)),
        &p,
        None,
    )[0];
    assert_eq!(Venues::template_kind(us, Standing::CopyrightHolder), "dmca");
    assert_eq!(Venues::template_kind(us, Standing::Agent), "dmca");
    assert_eq!(Venues::template_kind(us, Standing::Subject), "portrait");
    assert_eq!(
        Venues::template_kind(jp, Standing::CopyrightHolder),
        "jp_form_a"
    );
    assert_eq!(
        Venues::template_kind(cn, Standing::CopyrightHolder),
        "cn_notice"
    );
    let w = whois("Cloudflare, Inc.", "abuse@cf.test", None);
    let cv = case_view(Some("x"), MatchLevel::Watermark, Some(w));
    let v = Venues::options(Some(&cv), &p, None);
    let cdn = v.iter().find(|x| x.kind == VenueKind::Cdn).unwrap();
    let host = v.iter().find(|x| x.kind == VenueKind::Hosting).unwrap();
    assert_eq!(
        Venues::template_kind(cdn, Standing::CopyrightHolder),
        "hosting"
    );
    assert_eq!(
        Venues::template_kind(host, Standing::CopyrightHolder),
        "hosting"
    );
    assert_eq!(lang_of_country(Some("JP")), "ja");
    assert_eq!(lang_of_country(Some("CN")), "zh");
    assert_eq!(lang_of_country(None), "en");
    assert_eq!(lang_code(Lang::ZhHans), "zh");
}

#[test]
fn draft_fills_app_fields_leaves_user_fields_and_redacts() {
    let p = platforms();
    let cv = case_view(Some("x"), MatchLevel::Watermark, None);
    let venue = Venues::options(Some(&cv), &p, None).remove(0);
    let w = work(Some("https://x.com/aya/status/1"));
    let src = templates();
    let mut uf = BTreeMap::new();
    uf.insert("name".to_string(), "Aya".to_string());
    let d = Drafter::draft(
        &src,
        &DraftInput {
            case: Some(&cv),
            work: Some(&w),
            venue: &venue,
            standing: Standing::CopyrightHolder,
            user_fields: &uf,
            lang: Lang::Ja,
            today: "2026-10-03".into(),
        },
    )
    .unwrap();
    assert_eq!(d.template_kind, "dmca");
    assert_eq!(d.lang, "en");
    assert!(
        d.text.contains("Identification number: P0KT0-G82CJ-B2M."),
        "{}",
        d.text
    );
    assert!(d
        .text
        .contains("Originally published at: https://x.com/aya/status/1."));
    assert!(d.text.contains(
        "Infringing material: https://site.test/p/1, image(s): https://site.test/big.jpg."
    ));
    assert!(d
        .text
        .contains("Original work: 秋 / IMG_0001.jpg 4000x3000."));
    assert!(d
        .text
        .contains("Contact: Aya, {address}, {phone}, {email}."));
    assert!(d.text.contains("Signature: Aya  Date: 2026-10-03"));
    let names: Vec<&str> = d.user_fields.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, vec!["name", "address", "phone", "email"]);
    assert!(d
        .user_fields
        .iter()
        .all(|f| f.required && f.kind == FieldKind::Text));
    assert!(d
        .redacted_copy
        .contains("Contact: [REDACTED], [REDACTED], [REDACTED], [REDACTED]."));
    assert!(d
        .redacted_copy
        .contains("Identification number: P0KT0-G82CJ-B2M."));
    assert!(!d.redacted_copy.contains("Aya"));
    assert!(
        d.translation.contains("識別番号：P0KT0-G82CJ-B2M。"),
        "{}",
        d.translation
    );
    assert!(d.translation.contains("署名：Aya　日付：2026-10-03"));
    assert_eq!(d.template_version, "3");
    assert!(d.warnings.is_empty(), "{:?}", d.warnings);
    assert_eq!(
        d.consent_texts,
        vec![
            "guidance.consent.privacy.us",
            "guidance.consent.liability.us",
            "guidance.consent.standing.copyright_holder",
            "guidance.consent.agent_hint"
        ]
    );
    assert_eq!(
        d.attachments,
        vec!["evidence_bundle", "work_record", "original_post"]
    );
    assert_eq!(placeholders("a {x} b {{y}} {x} {z}"), vec!["x", "z"]);
}

#[test]
fn draft_form_a_choice_warnings_and_missing_template() {
    let p = platforms();
    let src = templates();
    let cv = case_view(Some("x_jp"), MatchLevel::PdqSimilar, None);
    let venue = Venues::options(Some(&cv), &p, None).remove(0);
    let w = work(None);
    let d = Drafter::draft(
        &src,
        &DraftInput {
            case: Some(&cv),
            work: Some(&w),
            venue: &venue,
            standing: Standing::Agent,
            user_fields: &BTreeMap::new(),
            lang: Lang::Ja,
            today: "2026-10-03".into(),
        },
    )
    .unwrap();
    assert_eq!(d.template_kind, "jp_form_a");
    assert!(
        d.text
            .contains("私が有する公衆送信権（送信可能化権を含む。著作権法第23条）を侵害"),
        "{}",
        d.text
    );
    assert!(d
        .text
        .contains("（識別番号 P0KT0-G82CJ-B2M、撮影日 2026:09:20 10:00:00）"));
    assert!(d.text.contains("申出者の氏名：{氏名}"));
    let right = d
        .user_fields
        .iter()
        .find(|f| f.name == "侵害されたとする権利")
        .unwrap();
    assert!(matches!(&right.kind, FieldKind::Choice(c) if c.len() == 2));
    assert!(d.translation.is_empty());
    assert!(d.warnings.contains(&Warning::StandingNotAllowed));
    assert!(d.warnings.contains(&Warning::AgentMaterials));
    assert!(d.warnings.contains(&Warning::TemplateUnreviewed));
    assert!(d
        .warnings
        .contains(&Warning::WeakMatch(MatchLevel::PdqSimilar)));
    assert!(!d.warnings.contains(&Warning::OriginalPostMissing));
    assert!(d.attachments.contains(&"agent_authorization".to_string()));
    assert!(d.attachments.contains(&"identity_document".to_string()));
    // 被写体に著作権の窓口 → 不一致（ひな形は portrait）
    let cv2 = case_view(Some("x"), MatchLevel::Watermark, None);
    let v2 = Venues::options(Some(&cv2), &p, None);
    let d2 = Drafter::draft(
        &src,
        &DraftInput {
            case: Some(&cv2),
            work: None,
            venue: &v2[0],
            standing: Standing::Subject,
            user_fields: &BTreeMap::new(),
            lang: Lang::En,
            today: "2026-10-03".into(),
        },
    )
    .unwrap();
    assert_eq!(d2.template_kind, "portrait");
    assert!(d2.warnings.contains(&Warning::StandingMismatch));
    // ひな形が無い → REF-012
    let e = Drafter::draft(
        &src,
        &DraftInput {
            case: Some(&case_view(Some("weibo"), MatchLevel::Watermark, None)),
            work: None,
            venue: &Venues::options(
                Some(&case_view(Some("weibo"), MatchLevel::Watermark, None)),
                &p,
                None,
            )[0],
            standing: Standing::CopyrightHolder,
            user_fields: &BTreeMap::new(),
            lang: Lang::Ja,
            today: "2026-10-03".into(),
        },
    )
    .unwrap_err();
    assert_eq!(e.number_text(), "REF-012");
}

fn rules() -> Vec<Rule> {
    let r = |id: &str, country: &str, trigger: &str, days: u32, unit: &str| Rule {
        id: id.into(),
        country: country.into(),
        venue_kind: "*".into(),
        trigger: trigger.into(),
        days,
        unit: unit.into(),
        basis: format!("basis-{id}"),
        text: t3(
            &format!("{id} ja"),
            &format!("{id} zh"),
            &format!("{id} en"),
        ),
    };
    vec![
        r("jp_7d", "JP", "filed", 7, "calendar"),
        r("us_10bd", "US", "counter_notice", 10, "business"),
        r("us_14bd", "US", "counter_notice", 14, "business"),
        r("cn_15d", "CN", "counter_notice", 15, "calendar"),
    ]
}

#[test]
fn deadlines_calendar_and_business_days_with_holidays() {
    let mut holidays = BTreeMap::new();
    // 2026-10-12（月）を米国の祝日に
    holidays.insert("US".to_string(), vec!["2026-10-12".to_string()]);
    let events = vec![
        DeadlineEvent {
            trigger: Trigger::Filed,
            at: date!(2026 - 10 - 01),
            country: "JP".into(),
            venue_kind: "platform".into(),
        },
        DeadlineEvent {
            trigger: Trigger::CounterNotice,
            at: date!(2026 - 10 - 02), // 金曜
            country: "US".into(),
            venue_kind: "platform".into(),
        },
    ];
    let d = Deadlines::deadlines(&events, &rules(), &holidays, &StandardCalendar);
    assert_eq!(d.len(), 3);
    assert_eq!(d[0].id, "jp_7d");
    assert_eq!(d[0].due, date!(2026 - 10 - 08));
    // 10営業日：10/5(月)〜10/9(金)=5、10/12(月)は祝日、10/13〜10/16=4、10/19=10
    assert_eq!(d[1].id, "us_10bd");
    assert_eq!(d[1].due, date!(2026 - 10 - 19));
    assert_eq!(d[2].id, "us_14bd");
    assert_eq!(d[2].due, date!(2026 - 10 - 23));
    assert_eq!(d[1].overdue_advice_key, "guidance.deadline.overdue.us_10bd");
    let alarms = Deadlines::alarms_due(date!(2026 - 10 - 05), &d);
    assert_eq!(alarms.len(), 1);
    assert_eq!(alarms[0].1, AlarmKind::ThreeDaysBefore);
    assert_eq!(alarms[0].0.id, "jp_7d");
    let alarms = Deadlines::alarms_due(date!(2026 - 10 - 19), &d);
    assert_eq!(alarms[0].1, AlarmKind::Today);
    assert_eq!(Deadlines::days_left(date!(2026 - 10 - 05), d[0].due), 3);
    assert_eq!(Deadlines::days_left(date!(2026 - 10 - 10), d[0].due), -2);
}

#[test]
fn ics_has_vtodo_valarms_prodid_and_folds_lines() {
    let events = vec![DeadlineEvent {
        trigger: Trigger::Filed,
        at: date!(2026 - 10 - 01),
        country: "JP".into(),
        venue_kind: "platform".into(),
    }];
    let mut rules = rules();
    rules[0].text.ja = "情報流通プラットフォーム対処法 第25条の7日以内の通知、".repeat(4);
    let d = Deadlines::deadlines(&events, &rules, &BTreeMap::new(), &StandardCalendar);
    let ics = Deadlines::ics(
        "C0192f3a0-0000-7000-8000-000000000001",
        &d,
        Lang::Ja,
        "0.1.0",
        time::OffsetDateTime::UNIX_EPOCH,
    );
    let s = String::from_utf8(ics).unwrap();
    assert!(s.starts_with(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//NRSD//c2pa4cosplayer 0.1.0//JA\r\n"
    ));
    assert!(s.contains(
        "BEGIN:VTODO\r\nUID:C0192f3a0-0000-7000-8000-000000000001-jp_7d@c2pa4cosplayer.nrsd.jp\r\n"
    ));
    assert!(s.contains("DUE;VALUE=DATE:20261008\r\n"));
    assert!(s.contains("TRIGGER;RELATED=END:-P3D\r\n"));
    assert!(s.contains("TRIGGER;RELATED=END:PT0S\r\n"));
    assert_eq!(s.matches("BEGIN:VALARM").count(), 2);
    assert!(s.ends_with("END:VCALENDAR\r\n"));
    for line in s.split("\r\n") {
        assert!(line.len() <= 75, "{line}");
    }
    assert!(s.contains("\r\n "), "folded");
    assert!(s.contains("DESCRIPTION:basis-jp_7d"));
}

#[test]
fn laws_references_and_further_steps() {
    let law = |country: &str, area: &str, official: bool| Law {
        country: country.into(),
        area: area.into(),
        l: "L-7".into(),
        summary: t3("a", "b", "c"),
        note: None,
        url: "https://law.test".into(),
        official,
        checked_at: "2026-10-01".into(),
    };
    let laws = vec![
        law("US", "dmca", false),
        law("JP", "takedown", true),
        law("JP", "disclosure", false),
    ];
    let r = LawRefs::references(Some("jp"), &laws);
    assert_eq!(r.len(), 2);
    assert!(r[0].official);
    assert_eq!(LawRefs::references(None, &laws).len(), 3);
    let f = LawRefs::further_steps(Some("JP"));
    assert_eq!(
        f.iter().map(|r| r.id).collect::<Vec<_>>(),
        vec!["jp_first_publication", "jp_real_name"]
    );
    assert_eq!(LawRefs::further_steps(None).len(), 4);
    assert_eq!(LawRefs::further_steps(Some("US"))[0].basis, "legal-3");
}

#[test]
fn operator_steps_follow_chapter7_table() {
    let p = platforms();
    let w = whois("Cloudflare, Inc.", "abuse@cf.test", Some("京ICP备1号"));
    let steps = OperatorSteps::operator_steps(Some(&w), &p);
    assert_eq!(steps.len(), 3);
    assert!(
        matches!(&steps[0], OperatorStep::ShowWhois(s) if s.abuse_contacts.len() == 2 && s.registrar.as_deref() == Some("Reg Inc"))
    );
    assert!(
        matches!(&steps[1], OperatorStep::Cdn { venues } if venues.len() == 1 && venues[0].id == "cloudflare:copyright")
    );
    assert!(matches!(&steps[2], OperatorStep::Icp { number } if number == "京ICP备1号"));
    let empty = WhoisResult::default();
    assert_eq!(
        OperatorSteps::operator_steps(Some(&empty), &p),
        vec![OperatorStep::GiveUp]
    );
    assert_eq!(
        OperatorSteps::operator_steps(None, &p),
        vec![OperatorStep::GiveUp]
    );
}
