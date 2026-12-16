// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 手順9・10：第7章 2・3・5・6.3、第12章 3.2 の確かめ。参照情報は手元の行で作る。

use std::collections::BTreeMap;

use core_case::cases::{CaseView, StatusEntry};
use core_case::model::*;
use core_common::clock::ClockStamp;
use core_common::text::Lang;
use core_ref::bundle::{Deadline as Rule, Law, PathEntry, PlatformRow, Text3, Window, Windows};
use core_sign::model::*;
use time::macros::date;
use time::{Date, OffsetDateTime, UtcOffset};

use crate::deadlines::{AlarmKind, DeadlineEvent, Deadlines, StandardCalendar, Trigger};
use crate::drafter::{
    canonical, placeholders, weak_match, DraftInput, Drafter, FieldKind, Warning,
};
use crate::laws::LawRefs;
use crate::operator::{OperatorStep, OperatorSteps, ICP_LOOKUP_URL};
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
        row(
            "fanbox",
            "pixivFANBOX",
            Some(win("https://fanbox.test/report", "form", false, Some("JP"))),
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
            asn: vec![13335, 13335],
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

fn stamp() -> ClockStamp {
    ClockStamp {
        wall: OffsetDateTime::UNIX_EPOCH,
        skew: None,
        mono: 1,
        estimated: false,
        jumped: false,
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
                stream: None,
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
            tsa: Default::default(),
        },
        seq: 1,
        device: "DEVICE01".into(),
        clock: stamp(),
        status: vec![],
        withdrawn: false,
        timestamp_pending: false,
        last_checked: None,
        latest_kind: StatusKind::Registered,
        state_kind: StatusKind::Registered,
        chain_broken: false,
        groups: Vec::new(),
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
        shoot_now: Some("秋".into()),
        coholder_now: None,
        scope_unreadable: false,
        originals: Vec::new(),
        stream: "works/2026/b".into(),
        seq: 1,
        created_estimated: None,
        clock_jumped: false,
    }
}

fn templates() -> BTreeMap<(String, String), String> {
    let mut m = BTreeMap::new();
    m.insert(("dmca".to_string(), "en".to_string()), "---\nkind: dmca\nstanding: copyright_holder, agent\nvenue_kinds: platform, cdn, hosting\nversion: 3\nreviewed_by: counsel\nreviewed_at: 2026-09-01\n---\nOriginal work: {work description}. Identification number: {id}. Originally published at: {original URL}.\nInfringing material: {repost URL}, image(s): {image URLs}.\nContact: {name}, {address}, {phone}, {email}.\nSignature: {name}  Date: {date}\n".into());
    m.insert(("dmca".to_string(), "ja".to_string()), "---\nkind: dmca\nversion: 3\n---\n元の作品：{作品の説明}。識別番号：{識別番号}。元の投稿：{元の投稿の URL}。\n侵害物：{転載の URL}、画像：{画像の URL}。\n連絡先：{name}、{address}、{phone}、{email}。\n署名：{name}　日付：{日付}\n".into());
    m.insert(("jp_form_a".to_string(), "ja".to_string()), "---\nkind: jp_form_a\nstanding: copyright_holder\nversion: 1\n---\n私は、貴社が管理する URL：{転載の URL} に掲載されている情報の流通は、私が有する{侵害されたとする権利}を侵害しています。\n5 著作物等の説明：{作品の説明}（識別番号 {識別番号}、撮影日 {撮影の日}）\n8 態様：{match}\n9 方法：{verification}により確認できます。\n申出者の氏名：{氏名}\n".into());
    m.insert(("jp_form_a_agent".to_string(), "ja".to_string()), "---\nkind: jp_form_a_agent\nstanding: agent\nvenue_kinds: platform\nversion: 1\n---\n私は、{holder}の代理人として申し出ます。権利者が有する{right}を侵害しています。\n申出者（代理人）の氏名：{name}\n".into());
    m.insert(("portrait".to_string(), "en".to_string()), "---\nkind: portrait\nstanding: subject\nversion: 1\n---\nURL: {repost URL}. I am the person depicted. Contact: {email}.\n".into());
    m.insert(
        ("hosting".to_string(), "en".to_string()),
        "---\nkind: hosting\nversion: 1\n---\nAbuse report for {repost URL}. Contact: {email}.\n"
            .into(),
    );
    m
}

fn init_messages() {
    core_common::text::init(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../i18n"),
    );
}

#[test]
fn venues_platform_cdn_and_hosting_by_standing() {
    let p = platforms();
    let w = whois(
        "Cloudflare, Inc.",
        "abuse@cf.test",
        Some("沪ICP备12345678号"),
    );
    let cv = case_view(Some("x"), MatchLevel::Watermark, Some(w));
    let v = Venues::options(Some(&cv), &p, None, Standing::CopyrightHolder);
    let ids: Vec<&str> = v.iter().map(|x| x.id.as_str()).collect();
    // ICP の照会と書き出しは窓口でない（決め22。CG15）
    assert_eq!(
        ids,
        vec![
            "x:copyright",
            "cloudflare:copyright",
            "rdap:abuse@cf.test",
            "rdap:abuse@reg.test"
        ]
    );
    assert_eq!(v[0].kind, VenueKind::Platform);
    assert_eq!(v[0].country.as_deref(), Some("US"));
    assert_eq!(v[1].kind, VenueKind::Cdn);
    assert_eq!(v[2].kind, VenueKind::Hosting);
    assert_eq!(v[2].method, Method::Email("abuse@cf.test".into()));
    assert_eq!(v[2].name.en, "Cloudflare, Inc.");
    assert_eq!(v[3].name.en, "Reg Inc");
    // 被写体には肖像の窓口だけ（第7章 3.4）
    let s = Venues::options(Some(&cv), &p, None, Standing::Subject);
    assert_eq!(
        s.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(),
        vec!["x:portrait"]
    );
    assert_eq!(s[0].notice, NoticeType::Portrait);
    // 事件なし（G-24）は窓口なし
    assert!(Venues::options(None, &p, None, Standing::CopyrightHolder).is_empty());
    // 第22条の窓口は国なしでも JP
    let cv2 = case_view(Some("x_jp"), MatchLevel::Watermark, None);
    let v2 = Venues::options(Some(&cv2), &p, None, Standing::CopyrightHolder);
    assert_eq!(v2[0].country.as_deref(), Some("JP"));
    assert!(v2[0].jp_article22);
    let cv3 = case_view(Some("weibo"), MatchLevel::Watermark, None);
    let v3 = Venues::options(Some(&cv3), &p, None, Standing::CopyrightHolder);
    assert_eq!(v3[0].method, Method::App);
    // 番号から窓口を引く（写しの無い行。投稿先の行は Platform、ほかの行は Cdn）
    assert_eq!(
        Venues::resolve("x:copyright", &p, Some("x")).unwrap().kind,
        VenueKind::Platform
    );
    assert_eq!(
        Venues::resolve("cloudflare:copyright", &p, Some("x"))
            .unwrap()
            .kind,
        VenueKind::Cdn
    );
    assert_eq!(
        Venues::resolve("rdap:abuse@cf.test", &p, None)
            .unwrap()
            .kind,
        VenueKind::Hosting
    );
    assert!(Venues::resolve("gone:copyright", &p, None).is_none());
}

/// 第22条の方法による窓口（第7章 2.1 の `copyright_jp`）は、本国の法の窓口とは別の候補になり、先に並ぶ（第10章 G-17）。
#[test]
fn copyright_jp_window_becomes_a_second_copyright_venue_and_comes_first() {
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
        Standing::CopyrightHolder,
    );
    assert_eq!(v[0].id, "x2:copyright_jp");
    assert_eq!(v[0].notice, NoticeType::Copyright);
    assert_eq!(v[0].country.as_deref(), Some("JP"));
    assert!(v[0].jp_article22);
    assert_eq!(v[1].id, "x2:copyright");
    assert_eq!(v[1].country.as_deref(), Some("US"));
}

#[test]
fn template_kind_by_standing_and_country() {
    let p = platforms();
    let first = |pid: &str, s: Standing| {
        Venues::options(
            Some(&case_view(Some(pid), MatchLevel::Watermark, None)),
            &p,
            None,
            s,
        )
        .remove(0)
    };
    let us = first("x", Standing::CopyrightHolder);
    let us_portrait = first("x", Standing::Subject);
    let jp = first("x_jp", Standing::CopyrightHolder);
    let cn = first("weibo", Standing::CopyrightHolder);
    let fanbox = first("fanbox", Standing::CopyrightHolder);
    assert_eq!(
        Venues::template_kind(&us, Standing::CopyrightHolder),
        "dmca"
    );
    assert_eq!(Venues::template_kind(&us, Standing::Agent), "dmca");
    assert_eq!(
        Venues::template_kind(&us_portrait, Standing::Subject),
        "portrait"
    );
    assert_eq!(
        Venues::template_kind(&jp, Standing::CopyrightHolder),
        "jp_form_a"
    );
    // 決め30：代理の形
    assert_eq!(
        Venues::template_kind(&jp, Standing::Agent),
        "jp_form_a_agent"
    );
    assert_eq!(
        Venues::template_kind(&cn, Standing::CopyrightHolder),
        "cn_notice"
    );
    assert_eq!(
        Venues::template_kind(&cn, Standing::Agent),
        "cn_notice_agent"
    );
    // ★ CG6：国 JP で第22条でない窓口（pixivFANBOX 等）も様式Ａ（第7章 3.1。決め20）
    assert!(!fanbox.jp_article22);
    assert_eq!(
        Venues::template_kind(&fanbox, Standing::CopyrightHolder),
        "jp_form_a"
    );
    assert_eq!(
        Venues::template_kind(&fanbox, Standing::Agent),
        "jp_form_a_agent"
    );
    let w = whois("Cloudflare, Inc.", "abuse@cf.test", None);
    let cv = case_view(Some("x"), MatchLevel::Watermark, Some(w));
    let v = Venues::options(Some(&cv), &p, None, Standing::CopyrightHolder);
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
    assert_eq!(lang_code(lang_of_country(Some("JP"))), "ja");
    assert_eq!(lang_code(lang_of_country(Some("CN"))), "zh");
    assert_eq!(lang_code(lang_of_country(None)), "en");
    assert_eq!(lang_code(Lang::ZhHans), "zh");
}

/// 段1設計 決め31：作品の説明の撮影の名前は、表示の訂正の後の名前（第3章 7.2 の correction。core-sign の `shoot_now`）。
#[test]
fn draft_uses_corrected_shoot_name() {
    let p = platforms();
    let cv = case_view(Some("x"), MatchLevel::Watermark, None);
    let venue = Venues::options(Some(&cv), &p, None, Standing::CopyrightHolder).remove(0);
    let mut w = work(Some("https://x.com/aya/status/1"));
    w.shoot_now = Some("秋の撮影".into());
    let src = templates();
    let uf: BTreeMap<String, String> = BTreeMap::new();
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
    assert!(
        d.text
            .contains("Original work: 秋の撮影 / IMG_0001.jpg 4000x3000."),
        "{}",
        d.text
    );
}

#[test]
fn draft_fills_app_fields_leaves_user_fields_and_redacts() {
    let p = platforms();
    let cv = case_view(Some("x"), MatchLevel::Watermark, None);
    let venue = Venues::options(Some(&cv), &p, None, Standing::CopyrightHolder).remove(0);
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
    assert_eq!(
        d.user_fields[1].label_key.as_deref(),
        Some("core.guidance.field.address")
    );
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
        d.consent.privacy,
        vec!["core.guidance.privacy.us", "core.guidance.privacy.agent"]
    );
    assert_eq!(d.consent.liability, vec!["core.guidance.liability.us"]);
    assert_eq!(
        d.consent.counter,
        vec!["core.guidance.counter.us", "core.guidance.counter.after"]
    );
    assert_eq!(d.consent.confirm, "core.guidance.confirm.copyright_holder");
    assert_eq!(
        d.attachments,
        vec![
            "core.guidance.attachment.evidence_bundle",
            "core.guidance.attachment.work_record",
            "core.guidance.attachment.original_post"
        ]
    );
    assert_eq!(placeholders("a {x} b {{y}} {x} {z}"), vec!["x", "z"]);
}

#[test]
fn draft_form_a_choice_warnings_agent_form_and_missing_template() {
    init_messages();
    let p = platforms();
    let src = templates();
    let cv = case_view(Some("x_jp"), MatchLevel::PdqSimilar, None);
    let venue = Venues::options(Some(&cv), &p, None, Standing::CopyrightHolder).remove(0);
    let w = work(None);
    let d = Drafter::draft(
        &src,
        &DraftInput {
            case: Some(&cv),
            work: Some(&w),
            venue: &venue,
            standing: Standing::CopyrightHolder,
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
    // ★ CG7：照合の文と9の方法は送る言語で、透かしの一致を述べない（PDQ の似ている）
    assert!(d.text.contains("8 態様：見た目の指紋"), "{}", d.text);
    assert!(!d.text.contains("透かし"), "{}", d.text);
    let right = d
        .user_fields
        .iter()
        .find(|f| f.name == "侵害されたとする権利")
        .unwrap();
    assert!(
        matches!(&right.kind, FieldKind::Choice(c) if c.len() == 2 && c[0] == "core.guidance.right.public_transmission")
    );
    assert_eq!(
        right.label_key.as_deref(),
        Some("core.guidance.field.right")
    );
    assert!(d.translation.is_empty());
    assert!(!d.warnings.contains(&Warning::StandingNotAllowed));
    assert!(d.warnings.contains(&Warning::TemplateUnreviewed));
    assert!(d
        .warnings
        .contains(&Warning::WeakMatch(MatchLevel::PdqSimilar)));
    assert!(!d.warnings.contains(&Warning::OriginalPostMissing));
    assert!(d
        .attachments
        .contains(&"core.guidance.attachment.identity_document".to_string()));
    // 選んだ権利（複製権）は送る言語の文で入る
    let mut uf = BTreeMap::new();
    uf.insert(
        "侵害されたとする権利".to_string(),
        "core.guidance.right.reproduction".to_string(),
    );
    let d1 = Drafter::draft(
        &src,
        &DraftInput {
            case: Some(&cv),
            work: Some(&w),
            venue: &venue,
            standing: Standing::CopyrightHolder,
            user_fields: &uf,
            lang: Lang::En,
            today: "2026-10-03".into(),
        },
    )
    .unwrap();
    assert!(
        d1.text.contains("私が有する複製権（著作権法第21条）を侵害"),
        "{}",
        d1.text
    );
    // 決め30：代理を任された者は代理の形、権利者の氏名の欄、代理の資料
    let da = Drafter::draft(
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
    assert_eq!(da.template_kind, "jp_form_a_agent");
    assert!(da.warnings.contains(&Warning::AgentMaterials));
    assert!(!da.warnings.contains(&Warning::StandingNotAllowed));
    assert!(da.user_fields.iter().any(
        |f| f.name == "holder" && f.label_key.as_deref() == Some("core.guidance.field.holder")
    ));
    assert!(da
        .attachments
        .contains(&"core.guidance.attachment.agent_authorization".to_string()));
    assert!(da
        .attachments
        .contains(&"core.guidance.attachment.identity_document".to_string()));
    assert_eq!(da.consent.confirm, "core.guidance.confirm.agent");
    // 被写体に著作権の窓口（直に呼んだ時） → 不一致の警告
    let cv2 = case_view(Some("x"), MatchLevel::Watermark, None);
    let v2 = Venues::options(Some(&cv2), &p, None, Standing::CopyrightHolder);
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
    assert_eq!(d2.template_kind, "dmca");
    assert!(d2.warnings.contains(&Warning::StandingMismatch));
    assert!(d2.warnings.contains(&Warning::StandingNotAllowed));
    // ひな形が無い → REF-012
    let cv3 = case_view(Some("weibo"), MatchLevel::Watermark, None);
    let e = Drafter::draft(
        &src,
        &DraftInput {
            case: Some(&cv3),
            work: None,
            venue: &Venues::options(Some(&cv3), &p, None, Standing::CopyrightHolder)[0],
            standing: Standing::CopyrightHolder,
            user_fields: &BTreeMap::new(),
            lang: Lang::Ja,
            today: "2026-10-03".into(),
        },
    )
    .unwrap_err();
    assert_eq!(e.number_text(), "REF-012");
    // 段1設計 決め32：無いひな形の道（台帳 REF-012「無いファイルの名前と言語を示し」）
    assert!(
        matches!(e.args.first(), Some(core_common::error::Arg::Text(t)) if t.starts_with("templates/") && t.ends_with(".md")),
        "{:?}",
        e.args
    );
}

fn rules() -> Vec<Rule> {
    let r =
        |id: &str, country: &str, venue_kind: &str, trigger: &str, days: u32, unit: &str| Rule {
            id: id.into(),
            country: country.into(),
            venue_kind: venue_kind.into(),
            trigger: trigger.into(),
            days,
            unit: unit.into(),
            basis: format!("basis-{id}"),
            text: t3(
                &format!("{id} ja"),
                &format!("{id} zh"),
                &format!("{id} en"),
            ),
            jp_art22: false,
            notice: None,
        };
    let mut jp7 = r("jp_7d", "JP", "platform", "filed", 7, "calendar");
    jp7.jp_art22 = true;
    let mut us10 = r("us_10bd", "US", "*", "counter_notice", 10, "business");
    us10.notice = Some("copyright".into());
    let mut us14 = r("us_14bd", "US", "*", "counter_notice", 14, "business");
    us14.notice = Some("copyright".into());
    let mut cn15 = r("cn_15d", "CN", "platform", "counter_notice", 15, "calendar");
    cn15.notice = Some("copyright".into());
    vec![
        jp7,
        r("jp_inquiry_7d", "JP", "*", "response", 7, "calendar"),
        us10,
        us14,
        cn15,
    ]
}

fn ev(trigger: Trigger, at: Date, country: &str, jp_art22: bool) -> DeadlineEvent {
    DeadlineEvent {
        case_id: "C1".into(),
        device: "D1".into(),
        seq: 1,
        trigger,
        at,
        country: country.into(),
        venue_kind: "platform".into(),
        notice: NoticeType::Copyright,
        jp_art22,
    }
}

#[test]
fn deadlines_calendar_and_business_days_with_holidays() {
    let mut holidays = BTreeMap::new();
    // 2026-10-12（月）を米国の祝日に
    holidays.insert("US".to_string(), vec!["2026-10-12".to_string()]);
    let mut us = ev(Trigger::CounterNotice, date!(2026 - 10 - 02), "US", false); // 金曜
    us.seq = 2;
    let events = vec![ev(Trigger::Filed, date!(2026 - 10 - 01), "JP", true), us];
    let d = Deadlines::deadlines(&events, &rules(), &holidays, &StandardCalendar);
    assert_eq!(d.len(), 3);
    assert_eq!(d[0].id, "jp_7d");
    assert_eq!(d[0].key, "D1-1-jp_7d");
    assert_eq!(d[0].case_id, "C1");
    assert_eq!(d[0].due, date!(2026 - 10 - 08));
    // 10営業日：10/5(月)〜10/9(金)=5、10/12(月)は祝日、10/13〜10/16=4、10/19=10
    assert_eq!(d[1].id, "us_10bd");
    assert_eq!(d[1].due, date!(2026 - 10 - 19));
    assert_eq!(d[2].id, "us_14bd");
    assert_eq!(d[2].due, date!(2026 - 10 - 23));
    let a = Deadlines::alarms(date!(2026 - 10 - 05), &d);
    assert_eq!(a.len(), 1);
    assert_eq!(a[0].kind, AlarmKind::ThreeDaysBefore);
    assert_eq!(a[0].on, date!(2026 - 10 - 05));
    assert_eq!(a[0].deadline.id, "jp_7d");
    let a = Deadlines::alarms(date!(2026 - 10 - 19), &d);
    assert_eq!(a.len(), 1, "{a:?}");
    assert_eq!(a[0].kind, AlarmKind::Today);
    assert_eq!(a[0].deadline.id, "us_10bd");
    // us_14bd（10/23）の3日前の知らせは 10/20 から
    let a = Deadlines::alarms(date!(2026 - 10 - 20), &d);
    assert_eq!(a.len(), 1, "{a:?}");
    assert_eq!(a[0].kind, AlarmKind::ThreeDaysBefore);
    assert_eq!(a[0].deadline.id, "us_14bd");
}

/// ★ CG5・DG2：3日前の日に起動しなかった知らせも、期限の前なら残る。期限の日は当日の知らせだけ（第7章 6.3）。
#[test]
fn missed_three_day_alarm_stays_until_due_and_due_day_has_only_today() {
    let due = Deadlines::deadlines(
        &[ev(Trigger::Filed, date!(2026 - 10 - 05), "JP", true)],
        &rules(),
        &BTreeMap::new(),
        &StandardCalendar,
    );
    assert_eq!(due[0].due, date!(2026 - 10 - 12));
    let a = Deadlines::alarms(date!(2026 - 10 - 10), &due);
    assert_eq!(a.len(), 1, "{a:?}");
    assert_eq!(a[0].kind, AlarmKind::ThreeDaysBefore);
    assert_eq!(a[0].on, date!(2026 - 10 - 09));
    let a = Deadlines::alarms(date!(2026 - 10 - 12), &due);
    assert_eq!(a.len(), 1, "{a:?}");
    assert_eq!(a[0].kind, AlarmKind::Today);
    assert!(Deadlines::alarms(date!(2026 - 10 - 13), &due).is_empty());
    assert!(Deadlines::alarms(date!(2026 - 10 - 08), &due).is_empty());
}

/// 段1設計 決め34：Google・Outlook・Apple のカレンダーの取り込みは予定（VEVENT）だけなので、期限は期限の日の終日の
/// 予定にし、VALARM は予定ごとに1つ（Outlook の変換 MS-OXCICAL は 0 か 1）。
#[test]
fn ics_has_all_day_vevent_with_one_valarm() {
    let mut rules = rules();
    rules[0].text.ja = "情報流通プラットフォーム対処法 第25条の7日以内の通知、".repeat(4);
    let d = Deadlines::deadlines(
        &[ev(Trigger::Filed, date!(2026 - 10 - 01), "JP", true)],
        &rules,
        &BTreeMap::new(),
        &StandardCalendar,
    );
    let ics = Deadlines::ics(
        "C0192f3a0-0000-7000-8000-000000000001",
        &d,
        Lang::Ja,
        "0.1.0",
        OffsetDateTime::UNIX_EPOCH,
    );
    let s = String::from_utf8(ics).unwrap();
    assert!(s.starts_with(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//NRSD//c2pa4cosplayer 0.1.0//JA\r\n"
    ));
    assert!(s.contains(
        "BEGIN:VEVENT\r\nUID:C0192f3a0-0000-7000-8000-000000000001-D1-1-jp_7d@c2pa4cosplayer.nrsd.jp\r\n"
    ));
    assert!(s.contains("DTSTAMP:19700101T000000Z\r\n"));
    assert!(s.contains(
        "DTSTART;VALUE=DATE:20261008\r\nDTEND;VALUE=DATE:20261009\r\nTRANSP:TRANSPARENT\r\n"
    ));
    assert_eq!(s.matches("BEGIN:VALARM").count(), 1);
    assert!(s.contains("BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-P3D\r\n"));
    for gone in ["VTODO", "DUE;", "RELATED=END"] {
        assert!(!s.contains(gone), "{gone}");
    }
    assert!(s.contains("END:VEVENT\r\n"));
    assert!(s.ends_with("END:VCALENDAR\r\n"));
    for line in s.split("\r\n") {
        assert!(line.len() <= 75, "{line}");
    }
    assert!(s.contains("\r\n "), "folded");
    assert!(s.contains("DESCRIPTION:basis-jp_7d"));
    // 月末の期限の終わりは次の月の1日
    let d = Deadlines::deadlines(
        &[ev(Trigger::Filed, date!(2026 - 10 - 24), "JP", true)],
        &rules,
        &BTreeMap::new(),
        &StandardCalendar,
    );
    let s = String::from_utf8(Deadlines::ics(
        "C1",
        &d,
        Lang::Ja,
        "0.1.0",
        OffsetDateTime::UNIX_EPOCH,
    ))
    .unwrap();
    assert!(
        s.contains("DTSTART;VALUE=DATE:20261031\r\nDTEND;VALUE=DATE:20261101\r\n"),
        "{s}"
    );
}

/// ★ CG4：同じ規則に当たる2つの起点（同じ窓口への出し直し、2つの端末の行）の期限は別の番号で、UID も別。
#[test]
fn same_rule_from_two_filings_gives_distinct_keys_and_uids() {
    let a = ev(Trigger::Filed, date!(2026 - 10 - 01), "JP", true);
    let mut b = a.clone();
    b.device = "D2".into();
    let due = Deadlines::deadlines(&[a, b], &rules(), &BTreeMap::new(), &StandardCalendar);
    assert_eq!(due.len(), 2);
    assert_eq!(due[0].id, due[1].id);
    assert_ne!(due[0].key, due[1].key, "期限の番号が重なる");
    let s = String::from_utf8(Deadlines::ics(
        "C1",
        &due,
        Lang::En,
        "0.1.0",
        OffsetDateTime::UNIX_EPOCH,
    ))
    .unwrap();
    let uids: Vec<&str> = s.lines().filter(|l| l.starts_with("UID:")).collect();
    assert_eq!(uids.len(), 2);
    assert_ne!(uids[0], uids[1]);
}

fn filed(
    device: &str,
    seq: u64,
    venue: &str,
    info: Option<VenueInfo>,
    sent_at: &str,
) -> StatusEntry {
    let mut row = StatusRow::new(StatusKind::Filed, sent_at.into());
    row.filing = Some(Filing {
        venue: venue.into(),
        method: FilingMethod::Form,
        sent_at: sent_at.into(),
        receipt_no: None,
        standing: Standing::CopyrightHolder,
        copy_sha256: None,
        venue_info: info,
    });
    StatusEntry {
        row,
        device: device.into(),
        seq,
        clock: stamp(),
        estimated_at: None,
    }
}

fn responded(seq: u64, result: ResponseResult, venue: Option<&str>, at: &str) -> StatusEntry {
    let mut row = StatusRow::new(StatusKind::Response, at.into());
    row.response = Some(ResponseRec {
        responded_at: at.into(),
        result,
        memo: None,
        venue: venue.map(String::from),
    });
    StatusEntry {
        row,
        device: "D1".into(),
        seq,
        clock: stamp(),
        estimated_at: None,
    }
}

fn info(kind: &str, notice: &str, country: Option<&str>, art22: bool) -> Option<VenueInfo> {
    Some(VenueInfo {
        kind: kind.into(),
        notice: notice.into(),
        country: country.map(String::from),
        jp_article22: art22,
    })
}

fn due_for(view: &CaseView) -> Vec<String> {
    let utc = |t: OffsetDateTime| t.date();
    let e = Deadlines::events(view, &platforms(), &utc);
    Deadlines::deadlines(&e, &rules(), &BTreeMap::new(), &StandardCalendar)
        .into_iter()
        .map(|d| d.id)
        .collect()
}

/// ★ CG1・決め16・17：日本の7日は第22条の窓口から申し出た時だけ。米国の DMCA の窓口、国 JP で第22条でない窓口では出ない。
#[test]
fn japanese_7_days_only_for_article22_windows() {
    let t = "2026-10-01T03:00:00Z";
    let mut us = case_view(Some("x"), MatchLevel::Watermark, None);
    us.status = vec![filed(
        "D1",
        1,
        "x:copyright",
        info("platform", "copyright", Some("US"), false),
        t,
    )];
    assert!(due_for(&us).is_empty(), "{:?}", due_for(&us));
    let mut jp = case_view(Some("x_jp"), MatchLevel::Watermark, None);
    jp.status = vec![filed(
        "D1",
        1,
        "x_jp:copyright",
        info("platform", "copyright", Some("JP"), true),
        t,
    )];
    assert_eq!(due_for(&jp), vec!["jp_7d"]);
    let mut fanbox = case_view(Some("fanbox"), MatchLevel::Watermark, None);
    fanbox.status = vec![filed(
        "D1",
        1,
        "fanbox:copyright",
        info("platform", "copyright", Some("JP"), false),
        t,
    )];
    assert!(due_for(&fanbox).is_empty(), "{:?}", due_for(&fanbox));
    // 写しの無い古い行は今の参照情報で引く（x_jp は第22条の窓口）
    let mut old = case_view(Some("x_jp"), MatchLevel::Watermark, None);
    old.status = vec![filed("D1", 1, "x_jp:copyright", None, t)];
    assert_eq!(due_for(&old), vec!["jp_7d"]);
    // 取り下げた事件は期限なし
    jp.withdrawn = true;
    assert!(due_for(&jp).is_empty());
}

/// ★ CG3・DG2：反論の転送で米国の戻しの2日・中国の15日が出る。肖像の申出では米国の日は出ない。削除・拒否の応答で照会の日は出ない。
#[test]
fn counter_notice_and_response_triggers_follow_the_venue() {
    let t = "2026-10-01T03:00:00Z";
    let r = "2026-10-05T03:00:00Z";
    let mut us = case_view(Some("x"), MatchLevel::Watermark, None);
    us.status = vec![
        filed(
            "D1",
            1,
            "x:copyright",
            info("platform", "copyright", Some("US"), false),
            t,
        ),
        responded(2, ResponseResult::CounterForwarded, Some("x:copyright"), r),
    ];
    assert_eq!(due_for(&us), vec!["us_10bd", "us_14bd"]);
    let mut portrait = case_view(Some("x"), MatchLevel::Watermark, None);
    portrait.status = vec![
        filed(
            "D1",
            1,
            "x:portrait",
            info("platform", "portrait", Some("US"), false),
            t,
        ),
        responded(2, ResponseResult::CounterForwarded, Some("x:portrait"), r),
    ];
    assert!(due_for(&portrait).is_empty(), "{:?}", due_for(&portrait));
    let mut cn = case_view(Some("weibo"), MatchLevel::Watermark, None);
    cn.status = vec![
        filed(
            "D1",
            1,
            "weibo:copyright",
            info("platform", "copyright", Some("CN"), false),
            t,
        ),
        responded(2, ResponseResult::CounterForwarded, None, r),
    ];
    assert_eq!(due_for(&cn), vec!["cn_15d"]);
    let mut jp = case_view(Some("x_jp"), MatchLevel::Watermark, None);
    jp.status = vec![
        filed(
            "D1",
            1,
            "x_jp:copyright",
            info("platform", "copyright", Some("JP"), true),
            t,
        ),
        responded(2, ResponseResult::Removed, None, r),
        responded(3, ResponseResult::Rejected, None, r),
    ];
    assert_eq!(due_for(&jp), vec!["jp_7d"]);
    jp.status
        .push(responded(4, ResponseResult::Accepted, None, r));
    assert_eq!(due_for(&jp), vec!["jp_7d", "jp_inquiry_7d"]);
}

/// ★ CG3 (b)・DG1：応答はその窓口の申立てで国を決める。申立ての写しがあれば参照情報の印より写しが勝つ。
#[test]
fn response_uses_its_venue_and_the_filing_snapshot_wins() {
    let t = "2026-10-01T03:00:00Z";
    let r = "2026-10-05T03:00:00Z";
    let mut two = case_view(Some("x"), MatchLevel::Watermark, None);
    two.status = vec![
        filed(
            "D1",
            1,
            "x:copyright",
            info("platform", "copyright", Some("US"), false),
            t,
        ),
        filed(
            "D1",
            2,
            "x_jp:copyright",
            info("platform", "copyright", Some("JP"), true),
            t,
        ),
        responded(3, ResponseResult::CounterForwarded, Some("x:copyright"), r),
    ];
    // 最後の申立て（JP）ではなく、応答の窓口（US）の規則
    assert_eq!(due_for(&two), vec!["jp_7d", "us_10bd", "us_14bd"]);
    // 参照情報では第22条でない窓口でも、申し出た時の写しが第22条なら7日
    let mut snap = case_view(Some("fanbox"), MatchLevel::Watermark, None);
    snap.status = vec![filed(
        "D1",
        1,
        "fanbox:copyright",
        info("platform", "copyright", Some("JP"), true),
        t,
    )];
    assert_eq!(due_for(&snap), vec!["jp_7d"]);
}

/// 決め31：起点の日は渡された暦の日の関数で数える（app-client は端末の地方時）。
#[test]
fn event_day_follows_the_given_day_function() {
    let mut jp = case_view(Some("x_jp"), MatchLevel::Watermark, None);
    jp.status = vec![filed(
        "D1",
        1,
        "x_jp:copyright",
        info("platform", "copyright", Some("JP"), true),
        "2026-12-10T23:30:00Z",
    )];
    let tokyo = |t: OffsetDateTime| t.to_offset(UtcOffset::from_hms(9, 0, 0).unwrap()).date();
    let utc = |t: OffsetDateTime| t.date();
    let e = Deadlines::events(&jp, &platforms(), &tokyo);
    assert_eq!(e[0].at, date!(2026 - 12 - 11));
    assert_eq!(e[0].device, "D1");
    assert_eq!(
        Deadlines::events(&jp, &platforms(), &utc)[0].at,
        date!(2026 - 12 - 10)
    );
    // 利用者が日付だけで選んだ応答の日はその日のまま
    jp.status
        .push(responded(2, ResponseResult::Accepted, None, "2026-12-14"));
    let e = Deadlines::events(&jp, &platforms(), &tokyo);
    assert_eq!(e[1].at, date!(2026 - 12 - 14));
    assert_eq!(e[1].trigger, Trigger::Response);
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
        law("JP", "registration", true),
        law("US", "registration", true),
    ];
    let r = LawRefs::references(Some("jp"), &laws);
    assert_eq!(r.len(), 2);
    assert!(r[0].official);
    assert!(r.iter().all(|l| l.area != "registration"));
    assert_eq!(LawRefs::references(None, &laws).len(), 3);
    // 第12章 3.2：登録の行（決め25）
    let f = LawRefs::further_steps(Some("JP"), &laws);
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].area, "registration");
    assert_eq!(LawRefs::further_steps(None, &laws).len(), 2);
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
    // 決め33（(72)。第7章 5 の手順1：IP、ASN、国、組織、登録の情報、窓口）：ASN は字で、重ねない
    let OperatorStep::ShowWhois(s) = &steps[0] else {
        panic!("手順1");
    };
    assert_eq!(s.asns, vec!["AS13335".to_string()]);
    assert_eq!(s.ips, vec!["203.0.113.5".to_string()]);
    assert_eq!(s.orgs, vec!["Cloudflare, Inc.".to_string()]);
    assert!(
        matches!(&steps[1], OperatorStep::Cdn { venues } if venues.len() == 1 && venues[0].id == "cloudflare:copyright")
    );
    assert!(
        matches!(&steps[2], OperatorStep::Icp { number, url } if number == "京ICP备1号" && url == ICP_LOOKUP_URL)
    );
    let empty = WhoisResult::default();
    assert_eq!(
        OperatorSteps::operator_steps(Some(&empty), &p),
        vec![OperatorStep::GiveUp]
    );
}

/// ★ CG16・決め29：まだ調べていない事件は断念でない。AAAA だけの転載先も見つかった扱い（第7章 5）。
#[test]
fn no_whois_is_not_give_up_and_aaaa_counts() {
    assert!(OperatorSteps::operator_steps(None, &platforms()).is_empty());
    let mut w = whois("Host", "a@b.test", None);
    w.dns.a.clear();
    w.dns.aaaa = vec!["2001:db8::1".into()];
    w.ip_rdap.clear();
    w.domain_rdap = None;
    let s = OperatorSteps::operator_steps(Some(&w), &platforms());
    assert!(!s.contains(&OperatorStep::GiveUp), "{s:?}");
    assert!(
        matches!(s.first(), Some(OperatorStep::ShowWhois(_))),
        "{s:?}"
    );
}

/// ★ CG11・決め26：ログインの頁へ回された事件の転載の URL は登録の URL（3.3.1 の (iii)）。
#[test]
fn login_redirect_case_keeps_the_registered_url() {
    let mut cv = case_view(Some("x"), MatchLevel::Watermark, None);
    cv.case.fetch_outcome = FetchOutcome::LoginRedirect;
    cv.case.final_url = Some("https://site.test/login?next=%2Fp%2F1".into());
    let p = platforms();
    let venue = Venues::options(Some(&cv), &p, None, Standing::CopyrightHolder)
        .into_iter()
        .find(|v| v.id == "x:copyright")
        .unwrap();
    let w = work(None);
    let d = Drafter::draft(
        &templates(),
        &DraftInput {
            case: Some(&cv),
            work: Some(&w),
            venue: &venue,
            standing: Standing::CopyrightHolder,
            user_fields: &BTreeMap::new(),
            lang: Lang::En,
            today: "2026-10-01".into(),
        },
    )
    .unwrap();
    assert!(d.text.contains("https://site.test/p/1"), "{}", d.text);
    assert!(!d.text.contains("login"), "{}", d.text);
}

/// ★ CG8・決め23・24：確認の文・警告・添える物・欄の見出し・権利の選択肢・照合の文の鍵は文言3言語にある。
#[test]
fn guidance_keys_have_texts_in_three_languages() {
    init_messages();
    let p = platforms();
    let w = whois("Some Host", "abuse@host.test", None);
    let mut keys: Vec<String> = Vec::new();
    for pid in ["x", "x_jp", "weibo"] {
        let cv = case_view(Some(pid), MatchLevel::Watermark, Some(w.clone()));
        for s in [
            Standing::CopyrightHolder,
            Standing::Subject,
            Standing::Agent,
        ] {
            for venue in Venues::options(Some(&cv), &p, None, s) {
                let c = Drafter::consent(&venue, s);
                keys.extend(c.privacy);
                keys.extend(c.liability);
                keys.extend(c.counter);
                keys.push(c.confirm);
                for kind in [
                    "jp_form_a",
                    "jp_form_a_agent",
                    "dmca",
                    "cn_notice",
                    "hosting",
                    "portrait",
                ] {
                    keys.extend(Drafter::attachments(kind, s));
                }
            }
        }
    }
    for wn in [
        Warning::StandingMismatch,
        Warning::VenueKindNotAllowed,
        Warning::StandingNotAllowed,
        Warning::AgentMaterials,
        Warning::TemplateUnreviewed,
        Warning::OriginalPostMissing,
        Warning::WeakMatch(MatchLevel::Unconfirmed),
        Warning::WeakMatch(MatchLevel::PdqSimilar),
        Warning::WeakMatch(MatchLevel::OtherOwner),
    ] {
        keys.push(wn.key());
    }
    for f in [
        "id",
        "repost_url",
        "image_urls",
        "original_url",
        "work_description",
        "shoot_date",
        "date",
        "platform",
        "match",
        "verification",
        "posted_at",
        "image_size",
        "right",
        "name",
        "address",
        "phone",
        "email",
        "holder",
    ] {
        assert_eq!(canonical(f), Some(f));
        keys.push(format!("core.guidance.field.{f}"));
    }
    for level in [
        "watermark",
        "pdq_near",
        "pdq_similar",
        "iscc",
        "other_owner",
        "unconfirmed",
    ] {
        keys.push(format!("core.guidance.match.{level}"));
        keys.push(format!("core.guidance.verify.{level}"));
    }
    keys.extend(crate::drafter::RIGHT_CHOICES.iter().map(|s| s.to_string()));
    keys.sort();
    keys.dedup();
    for k in &keys {
        for lang in [Lang::Ja, Lang::En, Lang::ZhHans] {
            let t = core_common::text::text(k, &BTreeMap::new(), lang);
            assert_ne!(&t, k, "{lang:?}");
        }
    }
    // 国の無い窓口（ホスティング）は3か国の全部（決め23。CG8 (b)）
    let cv = case_view(Some("x"), MatchLevel::Watermark, Some(w));
    let host = Venues::options(Some(&cv), &p, None, Standing::CopyrightHolder)
        .into_iter()
        .find(|v| v.kind == VenueKind::Hosting)
        .unwrap();
    assert_eq!(
        Drafter::consent(&host, Standing::CopyrightHolder)
            .liability
            .len(),
        3
    );
    assert!(weak_match(MatchLevel::PdqSimilar) && !weak_match(MatchLevel::PdqNear));
}

/// ★ CG7・決め21：送る文の事業者の名と照合の文は窓口の国の言語。参考の訳は画面の言語。
#[test]
fn platform_name_and_match_are_written_in_the_language_sent() {
    init_messages();
    let mut p = platforms();
    let mut r = row(
        "xhs",
        "Xiaohongshu",
        Some(win("https://ipp.xhs.test", "form", false, Some("CN"))),
        None,
    );
    r.name = t3("小紅書", "小红书", "Xiaohongshu");
    p.push(r);
    let cv = case_view(Some("xhs"), MatchLevel::Watermark, None);
    let venue = Venues::options(Some(&cv), &p, None, Standing::CopyrightHolder)
        .into_iter()
        .find(|v| v.id == "xhs:copyright")
        .unwrap();
    let mut t = templates();
    t.insert(
        ("cn_notice".into(), "zh".into()),
        "---\nkind: cn_notice\nstanding: copyright_holder\nvenue_kinds: platform\nversion: 1\n---\n致：{platform}\n比对结果：{match}\n".into(),
    );
    t.insert(
        ("cn_notice".into(), "ja".into()),
        "---\nkind: cn_notice\nversion: 1\n---\n宛先：{platform}\n照合の結果：{match}\n".into(),
    );
    let w = work(None);
    let d = Drafter::draft(
        &t,
        &DraftInput {
            case: Some(&cv),
            work: Some(&w),
            venue: &venue,
            standing: Standing::CopyrightHolder,
            user_fields: &BTreeMap::new(),
            lang: Lang::Ja,
            today: "2026-10-01".into(),
        },
    )
    .unwrap();
    assert!(d.text.contains("致：小红书"), "{}", d.text);
    assert!(d.text.contains("P0KT0-G82CJ-B2M"), "{}", d.text);
    assert!(!d.text.contains("watermark id"), "{}", d.text);
    assert!(!d.text.contains("core.guidance."), "{}", d.text);
    assert!(d.translation.contains("宛先：小紅書"), "{}", d.translation);
}
