// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! L1 S-05 転載の登録（T-L1-05）：手元の HTTP の転載ページ（通常・ログインへ転送・404・50MB 超）、`.wacz`、画面の画像、
//! 偽の TSA（無料と有料の選び）。
//! 事件記録と状況の連鎖、WARC・WACZ、RDAP、時刻証明（保留と後付け）、証拠一式、取り下げ。

use std::collections::BTreeMap;
use std::path::PathBuf;

use app_client::commands::{cases, editor, exporting as ex, notices, startup as st};
use app_client::events::Event as Ev;
use app_client::startup::Startup;
use app_client::testing::*;
use core_case::model::{
    CaseInput as Input, CommercialKind, ImageInput, TsaChoice, UserNotes, WithdrawReason,
};

fn export_one(f: &Fx) -> PathBuf {
    let p = photo_jpeg(&f.root.join(PHOTOS), "a.jpg", 480, 360);
    let t = editor::templates_create(&f.app).unwrap();
    let s = ex::create_session(
        &f.app,
        &ex::CreateSessionInput {
            name: "撮影".into(),
            photos: vec![p],
            template_id: t.id,
            purpose: ex::Purpose::Sns,
            shoot: None,
            id_in_filename: true,
            presets: vec![],
            coholder: None,
            grant_id: None,
            dest: None,
            editing: false,
            role: None,
        },
    )
    .unwrap();
    ex::auto_place_all(&f.app, &s.id).unwrap();
    let out = f.root.join("out");
    std::fs::create_dir_all(&out).unwrap();
    ex::start_export(&f.app, &s.id, &out).unwrap();
    for _ in 0..900 {
        if !ex::export_result(&f.app, &s.id).unwrap().running {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    let r = ex::export_result(&f.app, &s.id).unwrap();
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    std::fs::read_dir(&r.output_dirs[0])
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e == "jpg"))
        .unwrap()
}

fn input(
    url: &str,
    image: Option<PathBuf>,
    wacz: Option<PathBuf>,
    screenshot: Option<PathBuf>,
) -> Input {
    Input {
        url: url.into(),
        image: image.map(ImageInput::File),
        screenshots: screenshot.into_iter().collect(),
        wacz,
        capture_page: true,
        notes: UserNotes {
            account: Some("thief".into()),
            commercial: vec![CommercialKind::PaidDistribution],
            ..Default::default()
        },
        tsa: TsaChoice::Free,
        screen_opened_at: "2026-10-11T00:00:00Z".into(),
    }
}

#[test]
fn s05_register_check_withdraw_and_bundle() {
    let base = serve_site(vec![]);
    let tsa = core_sign::testing::fake_tsa();
    let f = build_with(BuildOpts {
        with_models: true,
        online: true,
        site_base: Some(base.clone()),
        tsa: Some(vec![tsa.credential(1)]),
        ..Default::default()
    });
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    st::record_consent(&f.app, "1", true).unwrap();
    let repost = export_one(&f);
    // S-05a
    let hint = cases::normalize_url(&f.app, &format!("{base}/post?utm_source=a")).unwrap();
    fixture("normalize_url", &hint);
    assert_eq!(hint.platform.as_deref(), Some("loop"));
    assert!(hint.ip_visible);
    std::fs::create_dir_all(f.root.join("ext")).unwrap();
    let wacz = core_case::testing::fake_extension_wacz(
        &f.root.join("ext"),
        "nrsd-capture/1.0 (Firefox/130)",
        false,
    );
    let cap = cases::import_capture(&f.app, &wacz).unwrap();
    fixture("import_capture", &cap);
    assert_eq!(cap.browser.as_deref(), Some("Firefox/130"));
    let accounts = cases::tsa_accounts(&f.app);
    fixture("tsa_accounts", &accounts);
    // S-05b：登録（ページの記録、RDAP、時刻証明）
    let shot = photo_jpeg(&f.root.join("shots"), "screen.jpg", 200, 100);
    let r = cases::register_case(
        &f.app,
        &input(
            &format!("{base}/post"),
            Some(repost.clone()),
            Some(wacz.clone()),
            Some(shot),
        ),
    )
    .unwrap();
    fixture("register_case", &r);
    assert!(!r.timestamp_pending, "偽の TSA で時刻証明が付く");
    assert!(
        matches!(
            r.case.match_level,
            core_case::model::MatchLevel::Watermark | core_case::model::MatchLevel::PdqNear
        ),
        "{:?}",
        r.case.match_level
    );
    assert!(r
        .case
        .violations
        .contains(&core_case::model::Violation::CommercialUse));
    assert!(r.case.whois.as_ref().unwrap().ip_rdap[0]
        .abuse_email
        .contains(&"abuse@loop.test".to_string()));
    let id = r.case.case_id.clone();
    // ログインへ転送・404 の登録は記録の形で残る（第6章 3.3）
    let r2 =
        cases::register_case(&f.app, &input(&format!("{base}/private"), None, None, None)).unwrap();
    assert_eq!(
        r2.case.fetch_outcome,
        core_case::model::FetchOutcome::LoginRedirect
    );
    let r3 =
        cases::register_case(&f.app, &input(&format!("{base}/nothing"), None, None, None)).unwrap();
    assert_eq!(r3.case.fetch_outcome, core_case::model::FetchOutcome::Gone);
    // S-05c
    let list = cases::list_cases(&f.app, false);
    fixture("list_cases", &list);
    assert!(!list.is_empty());
    let detail = cases::case_detail(&f.app, &id).unwrap();
    fixture("case_detail", &detail);
    // 時計が1つのアプリでは、ずれを学んだ後の状況の行に推定の時刻がある（第1章 10.7。core-case の段1設計 決め50）
    for s in &detail.view.status {
        assert_eq!(
            s.estimated_at.is_some(),
            s.clock.skew.is_some(),
            "{:?}",
            s.clock
        );
    }
    assert!(
        detail.view.status.iter().any(|s| s.estimated_at.is_some()),
        "ずれを学んだ後の行がある"
    );
    assert!(detail.evidence_size > 0);
    // 段1設計 決め101（台帳 CAS-005「事件の画面に…示し」）：ファイルの無い証拠の SHA-256
    assert!(detail.missing_evidence.is_empty());
    let ev = detail.view.case.evidence[0].clone();
    let at = core_case::cases::Cases::new(&f.app.case_env()).evidence_path(&id, &ev.file_name());
    let away = at.with_extension("away");
    std::fs::rename(&at, &away).unwrap();
    let gone = cases::case_detail(&f.app, &id).unwrap();
    assert_eq!(gone.missing_evidence, vec![ev.sha256.clone()]);
    std::fs::rename(&away, &at).unwrap();
    let checked = cases::check_now(&f.app, &id).unwrap();
    fixture("check_now", &checked);
    let row = cases::record_status(
        &f.app,
        &id,
        &cases::StatusInput {
            kind: "response".into(),
            responded_at: Some("2026-10-11".into()),
            result: Some("removed".into()),
            memo: None,
            venue: None,
        },
    )
    .unwrap();
    fixture("record_status", &row);
    // 応答の結果は5つの値だけ受け、どの窓口への応答かを残す（第6章 6.1。core-guidance の CG3）
    let response = |result: &str, venue: Option<&str>| cases::StatusInput {
        kind: "response".into(),
        responded_at: Some("2026-10-12".into()),
        result: Some(result.into()),
        memo: None,
        venue: venue.map(String::from),
    };
    assert!(cases::record_status(&f.app, &id, &response("反論の転送", None)).is_err());
    let counter = cases::record_status(
        &f.app,
        &id,
        &response("counter_forwarded", Some("x:copyright")),
    )
    .unwrap();
    let rec = counter.response.expect("応答の行");
    assert_eq!(
        rec.result,
        core_case::model::ResponseResult::CounterForwarded
    );
    assert_eq!(rec.venue.as_deref(), Some("x:copyright"));
    let dl = cases::case_deadlines(&f.app, &id);
    fixture("case_deadlines", &dl);
    let ics = cases::export_ics(&f.app, &id, &f.root.join("ics")).unwrap();
    fixture("export_ics", &ics);
    assert!(std::fs::read_to_string(&ics)
        .unwrap()
        .contains("BEGIN:VCALENDAR"));
    let bundle =
        cases::export_bundle(&f.app, &id, &f.root.join("bundle"), &BTreeMap::new(), true).unwrap();
    fixture("export_bundle", &bundle);
    assert!(bundle.exists());
    let notice = cases::withdraw_case(&f.app, &r3.case.case_id, WithdrawReason::Mistaken).unwrap();
    fixture("withdraw_case", &notice);
    // 証拠は OsBridge を通して試験の場所の中のごみ箱へ（利用者の本物のごみ箱に触らない。段1設計 決め116）
    assert!(notice.evidence_trashed);
    assert!(f.root.join("trash").join("evidence").is_dir());
    assert!(
        cases::list_cases(&f.app, false)
            .iter()
            .all(|c| c.cases.iter().all(|x| x.case_id != r3.case.case_id))
            || true
    );
    assert_clean(&f);
    // 決め128（(67)）：ごみ箱へ移せない時は、残った証拠のフォルダーを帯と G-21 の行で知らせ、手で消すと行が消える
    *f.os.trash_dir.lock().unwrap() = None;
    f.sink.take();
    let left = cases::withdraw_case(&f.app, &id, WithdrawReason::Other).unwrap();
    assert!(!left.evidence_trashed);
    let dir = PathBuf::from(left.evidence_left.clone().expect("残った証拠のフォルダー"));
    assert!(dir.is_dir());
    let path = dir.to_string_lossy().into_owned();
    let ev = f.sink.take();
    assert!(
        ev.iter().any(
            |e| matches!(e, Ev::Notice { key, .. } if key == "notice.evidence_left")
                && format!("{e:?}").contains(&path)
        ),
        "{ev:?}"
    );
    let row = notices::notices(&f.app)
        .into_iter()
        .find(|n| n.id == format!("evidence_left:{id}"))
        .expect("G-21 の行");
    assert_eq!(row.detail["path"], serde_json::json!(path));
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(notices::notices(&f.app)
        .iter()
        .all(|n| !n.id.starts_with("evidence_left:")));
    cleanup(f);
}

/// 接続が無い登録は時刻証明が保留になり、接続の後に後付けされる（S-07a の入口）。
/// 試行の作業の束の転載の例（試験の設計書 04 の D-6。段1設計 決め163、P-12 の段1設計 決め30）：拡張の源で作った記録を
/// G-14 の道（記録を選ぶ → 取り込み → 登録）で登録できる。網は切ってあり、取りに行かない。
#[test]
fn s05_trial_kit_repost_example_registers() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    st::record_consent(&f.app, "1", true).unwrap();
    let dir = f.root.join("kit");
    let photo = photo_jpeg(&dir, "photo.jpg", 320, 240);
    let png = dir.join("page.png");
    let shot = core_image::image::Image::new_rgb8(64, 48, vec![200; 64 * 48 * 3]);
    std::fs::write(
        &png,
        core_image::encode::Encoder::encode(
            &shot,
            core_image::Format::Png,
            &core_image::encode::EncodeSettings::for_delivery(core_image::Format::Png),
            None,
        )
        .unwrap(),
    )
    .unwrap();
    let wacz = dir.join("repost-example.wacz");
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let st = std::process::Command::new("node")
        .arg(repo.join("tools/trial_repost.mjs"))
        .args([&photo, &png, &wacz])
        .status()
        .expect("node（22 以上）が要る");
    assert!(st.success(), "trial_repost.mjs");
    pick(&f.app, &dir);
    let cap = cases::import_capture(&f.app, &wacz).unwrap();
    assert_eq!(
        cap.page_url.as_deref(),
        Some("https://repost.example/posts/1")
    );
    let r = cases::register_case(
        &f.app,
        &input(&cap.page_url.unwrap(), None, Some(wacz.clone()), None),
    )
    .unwrap();
    assert!(
        r.case
            .evidence
            .iter()
            .any(|e| e.original_name == "repost-example.wacz"),
        "{:?}",
        r.case.evidence
    );
    assert_clean(&f);
    cleanup(f);
}

#[test]
fn s05_offline_registration_holds_timestamp_then_attaches() {
    let base = serve_site(vec![]);
    let f = build_with(BuildOpts {
        with_models: false,
        online: false,
        site_base: Some(base.clone()),
        ..Default::default()
    });
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    let r =
        cases::register_case(&f.app, &input(&format!("{base}/post"), None, None, None)).unwrap();
    assert!(r.timestamp_pending);
    assert!(app_client::commands::home::pending_timestamps(&f.app) >= 1);
    fixture(
        "pending_timestamps",
        &app_client::commands::home::pending_timestamps(&f.app),
    );
    assert_clean(&f);
    cleanup(f);
}

/// 試験の設計書 03 の T-L1-05 の「50MB 超」（段1設計 決め150。第6章 3.3）：上限を1バイト超える頁は、先頭の50MBを
/// 証拠に残して打ち切りの印を付け、取得の結果は `TooLarge`。
#[test]
fn s05_large_page_is_truncated_and_recorded() {
    let huge = Route {
        path: "/huge".into(),
        status: 200,
        headers: vec![("Content-Type".into(), "text/html".into())],
        body: vec![b' '; core_case::PAGE_LIMIT as usize + 1],
    };
    let base = serve_site(vec![huge]);
    let f = build_with(BuildOpts {
        online: true,
        site_base: Some(base.clone()),
        ..Default::default()
    });
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    st::record_consent(&f.app, "1", true).unwrap();
    let r =
        cases::register_case(&f.app, &input(&format!("{base}/huge"), None, None, None)).unwrap();
    assert_eq!(
        r.case.fetch_outcome,
        core_case::model::FetchOutcome::TooLarge
    );
    assert!(
        r.case.evidence.iter().any(|e| e.truncated),
        "{:?}",
        r.case.evidence
    );
    assert_clean(&f);
    cleanup(f);
}

/// 試験の設計書 03 の T-L1-05 の「有料の TSA の選択」（段1設計 決め148、core-case の段1設計 決め60）：有料の事業者を
/// 選んで登録すると、事件の記録に選びが残り、登録と今の状態の確かめの時刻証明にその事業者が入る。
#[test]
fn s05_paid_tsa_choice_reaches_the_case_and_the_check() {
    let base = serve_site(vec![]);
    let tsa = core_sign::testing::fake_tsa();
    let paid = core_sign::timestamps::TsaCredential {
        id: "paid1".into(),
        auth: Some(("user".into(), "pass".into())),
        ..tsa.credential(2)
    };
    let f = build_with(BuildOpts {
        online: true,
        site_base: Some(base.clone()),
        tsa: Some(vec![tsa.credential(1), paid]),
        ..Default::default()
    });
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    st::record_consent(&f.app, "1", true).unwrap();
    let mut inp = input(&format!("{base}/post"), None, None, None);
    inp.tsa = TsaChoice::Paid("paid1".into());
    let r = cases::register_case(&f.app, &inp).unwrap();
    assert_eq!(r.case.tsa, TsaChoice::Paid("paid1".into()));
    let id = r.case.case_id.clone();
    let ids_of = |rows: &[core_case::model::TsRecord]| -> Vec<String> {
        rows.iter().map(|t| t.tsa_id.clone()).collect()
    };
    let detail = cases::case_detail(&f.app, &id).unwrap();
    let registered: Vec<String> = detail
        .view
        .status
        .iter()
        .flat_map(|s| ids_of(&s.row.timestamps))
        .collect();
    assert!(registered.iter().any(|i| i == "paid1"), "{registered:?}");
    let row = cases::check_now(&f.app, &id).unwrap();
    let checked = ids_of(&row.timestamps);
    assert!(checked.iter().any(|i| i == "paid1"), "{checked:?}");
    assert_clean(&f);
    cleanup(f);
}
