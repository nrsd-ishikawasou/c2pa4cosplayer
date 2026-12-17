// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! L1 S-09 端末と相手（T-L1-09）：同じ工程の2つの `App`（記憶の名簿）。端末のリンクで鍵が渡り、相手の追加で安全番号が一致し、
//! 書類とテンプレートが届いて取り込まれ、揃えで行が届く。

use std::sync::Arc;

use app_client::commands::{editor, exporting as ex, grants, home, settings, startup as st, works};
use app_client::events::{Event as Ev, PeerEventKind};
use app_client::jobs::BackgroundJobs;
use app_client::startup::Startup;
use app_client::testing::*;
use core_sync::codephrase::MemoryDirectory;
use core_sync::lookup::MemoryLookup;

fn pair() -> (Fx, Fx) {
    let lookup = Arc::new(MemoryLookup::new());
    let directory = Arc::new(MemoryDirectory::new());
    let a = build_with(BuildOpts {
        lookup: Some(lookup.clone()),
        directory: Some(directory.clone()),
        device_name: Some("A".into()),
        ..Default::default()
    });
    let b = build_with(BuildOpts {
        lookup: Some(lookup),
        directory: Some(directory),
        device_name: Some("B".into()),
        ..Default::default()
    });
    (a, b)
}

fn drain_until(f: &Fx, kind: PeerEventKind) -> bool {
    for _ in 0..100 {
        grants::drain_inbound(&f.app);
        if f.sink
            .take()
            .iter()
            .any(|e| matches!(e, Ev::PeerEvent { peer, .. } if *peer == kind))
        {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    false
}

/// S-09a・d：新しい端末 B のリンクの合い言葉を既存の端末 A が読み、鍵が渡り、揃えで行が届く。
#[test]
fn s09ad_link_device_and_sync() {
    let (a, b) = pair();
    Startup::run(&a.app).unwrap();
    create_identity(&a);
    st::record_consent(&a.app, "1", true).unwrap();
    Startup::run(&b.app).unwrap();
    b.app.arc().start_sync();
    let (qr, phrase) = settings::device_link_qr(&b.app).unwrap();
    fixture("device_link_qr", &(qr.clone(), "x-x-x".to_string()));
    assert!(qr.url.starts_with("c2pa4cosplayer://link?"));
    let dev = settings::link_device(&a.app, &phrase).unwrap();
    fixture("link_device", &dev);
    let devs = settings::devices(&a.app);
    fixture("devices", &devs);
    assert_eq!(devs.len(), 1);
    // B は鍵を受け取り、揃えで身元の行が届く
    assert!(drain_until(&b, PeerEventKind::Linked), "B にリンクの知らせ");
    // 身元を受けた新しい端末は、同意していなければ初回の前のまま G-02「同意」へ進み、同意の記録で通常へ
    // （core-sync の段1設計 決め25、(49)）
    assert_eq!(b.app.state(), app_client::AppState::BeforeFirstRun);
    assert!(b.app.identity.current().is_some());
    assert_eq!(
        st::record_consent(&b.app, "1", true).unwrap(),
        app_client::AppState::Normal
    );
    // 揃えの前に A でテンプレートを作り、端末に依らない設定と端末ごとの設定を変える（段1設計 決め156。T-L1-09・12）
    let t = editor::templates_create(&a.app).unwrap();
    settings::set_setting(
        &a.app,
        "rights.countries",
        settings::JsonValue(serde_json::json!(["JP", "US"])),
    )
    .unwrap();
    settings::set_setting(
        &a.app,
        "device.display.theme",
        settings::JsonValue(serde_json::json!("dark")),
    )
    .unwrap();
    BackgroundJobs::device_sync(&a.app.arc());
    BackgroundJobs::device_sync(&b.app.arc());
    assert!(b.app.identity.current().is_some(), "鍵と身元が渡る");
    // 揃えでファイル（テンプレート）と端末に依らない設定が届き、端末ごとの設定は B のまま（第8章 5.4、第10章 10）
    assert!(
        editor::templates_list(&b.app).iter().any(|x| x.id == t.id),
        "A のテンプレートが届く"
    );
    let value = |f: &Fx, key: &str| {
        settings::get_settings(&f.app)
            .into_iter()
            .find(|s| s.key == key)
            .map(|s| s.value)
    };
    assert_eq!(value(&b, "rights.countries"), value(&a, "rights.countries"));
    assert_ne!(
        value(&b, "device.display.theme"),
        value(&a, "device.display.theme"),
        "端末ごとの項目は揃えない"
    );
    let removed = settings::remove_device(&a.app, &devs[0].id.display()).unwrap();
    fixture("remove_device", &removed);
    assert_clean(&a);
    cleanup(a);
    cleanup(b);
}

/// S-09b・c：相手の追加（安全番号の一致）、承認書の送付と受信、テンプレートの送付と取り込み。
#[test]
fn s09bc_contacts_documents_and_templates() {
    let (a, b) = pair();
    for f in [&a, &b] {
        Startup::run(&f.app).unwrap();
        create_identity(f);
        st::record_consent(&f.app, "1", true).unwrap();
    }
    let qr = grants::contact_qr(&a.app).unwrap();
    fixture("contact_qr", &qr);
    let phrase = grants::contact_passphrase(&a.app).unwrap();
    fixture("contact_passphrase", &phrase);
    let (peer_on_b, sn_b) = grants::add_contact(&b.app, &qr.url).unwrap();
    fixture("add_contact", &(peer_on_b.clone(), sn_b.clone()));
    assert!(
        drain_until(&a, PeerEventKind::ContactPending),
        "A に保留の相手"
    );
    let peers_a = grants::peers(&a.app);
    fixture("peers", &peers_a);
    let peer_on_a = peers_a
        .iter()
        .find(|p| {
            p.notice_code.display() == app_client::commands::identity::notice_code(&b.app).unwrap()
        })
        .expect("B が相手として載る");
    let sn_a = grants::safety_number(&a.app, &peer_on_a.id).unwrap();
    fixture("safety_number", &sn_a);
    assert_eq!(sn_a, sn_b, "安全番号は両側で同じ");
    grants::confirm_contact(&a.app, &peer_on_a.id).unwrap();
    fixture("confirm_contact", &());
    grants::confirm_contact(&b.app, &peer_on_b.id).unwrap();
    // 承認書を A から B へ
    let doc = grants::create_grant(
        &a.app,
        &grants::GrantInput {
            to: core_identity::grants::Counterparty {
                handle: "B".into(),
                notice_code: app_client::commands::identity::notice_code(&b.app).unwrap(),
            },
            scope: core_identity::grants::Scope {
                all: true,
                shoots: vec![],
                period: None,
            },
            term: None,
            text: "使ってよい".into(),
            renews: None,
        },
        None,
    )
    .unwrap();
    fixture("create_grant", &doc);
    let q = grants::send_document(&a.app, &peer_on_a.id, &doc).unwrap();
    fixture("send_document", &q);
    assert!(drain_until(&b, PeerEventKind::InboundDocument), "B に書類");
    assert!(
        grants::list_grants(&b.app).iter().any(|d| d.id == doc.id),
        "確認済みの相手の書類は自動で取り込む"
    );
    // 共同の権利の書面：A が B を相手に下書きし、B が副署する
    {
        use base64::Engine as _;
        let bid = b.app.identity.current().unwrap();
        let other = core_identity::grants::GrantParty {
            handle: bid.handle.clone(),
            signing_cert: base64::engine::general_purpose::STANDARD.encode(&bid.signing_cert),
            root_cert: base64::engine::general_purpose::STANDARD.encode(&bid.root_cert),
            notice_code: bid.notice_code.display(),
            role: None,
        };
        let draft = grants::co_rights_draft(
            &a.app,
            &other,
            core_identity::grants::Scope {
                all: true,
                shoots: vec![],
                period: None,
            },
            None,
            "共同",
            None,
        )
        .unwrap();
        fixture("co_rights_draft", &draft);
        let signed = grants::co_rights_countersign(&b.app, &draft, None).unwrap();
        fixture("co_rights_countersign", &signed);
        assert!(signed.co_party.is_some());
    }
    // テンプレートを B から A へ
    let t = editor::templates_create(&b.app).unwrap();
    let q2 = grants::send_template(&b.app, &peer_on_b.id, &t.id, false).unwrap();
    fixture("send_template", &q2);
    assert!(
        drain_until(&a, PeerEventKind::InboundTemplate),
        "A にテンプレート"
    );
    let r = grants::remove_contact(&b.app, &peer_on_b.id);
    fixture("remove_contact", &());
    r.unwrap();
    assert_clean(&a);
    assert_clean(&b);
    cleanup(a);
    cleanup(b);
}

/// SNS 用に1枚書き出す（seq_07 の `export_sns` と同じ形）。
fn export_one_sns(f: &Fx) {
    let p = photo_jpeg(&f.root.join(PHOTOS), "p0.jpg", 320, 240);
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
    assert!(ex::export_result(&f.app, &s.id)
        .unwrap()
        .failures
        .is_empty());
}

/// 原本の確かめは、今の場所を自分の端末が記録した原本だけ（段1設計 決め82、core-sign の決め50 (b)）：A が書き出した作品を
/// 揃えで受けた B の裏の原本の確かめは、A の原本（場所は A の物）を「無い」と知らせない。A の確かめも問題なし。
#[test]
fn s09f_originals_of_another_device_are_not_checked() {
    let lookup = Arc::new(MemoryLookup::new());
    let directory = Arc::new(MemoryDirectory::new());
    let a = build_with(BuildOpts {
        lookup: Some(lookup.clone()),
        directory: Some(directory.clone()),
        device_name: Some("A".into()),
        with_models: true,
        ..Default::default()
    });
    let b = build_with(BuildOpts {
        lookup: Some(lookup),
        directory: Some(directory),
        device_name: Some("B".into()),
        ..Default::default()
    });
    Startup::run(&a.app).unwrap();
    create_identity(&a);
    st::record_consent(&a.app, "1", true).unwrap();
    Startup::run(&b.app).unwrap();
    b.app.arc().start_sync();
    let (_, phrase) = settings::device_link_qr(&b.app).unwrap();
    settings::link_device(&a.app, &phrase).unwrap();
    assert!(drain_until(&b, PeerEventKind::Linked), "B にリンクの知らせ");
    st::record_consent(&b.app, "1", true).unwrap();
    export_one_sns(&a);
    BackgroundJobs::device_sync(&a.app.arc());
    BackgroundJobs::device_sync(&b.app.arc());
    let q = core_sign::works::Query::default();
    assert_eq!(
        works::list_works(&b.app, &q).len(),
        1,
        "揃えで A の作品が届く"
    );
    let originals_notice = |f: &Fx| {
        f.sink.take();
        BackgroundJobs::verify_originals(&f.app.arc()).unwrap();
        f.sink
            .take()
            .iter()
            .any(|e| matches!(e, Ev::Notice { key, .. } if key == "notice.originals"))
    };
    assert!(!originals_notice(&a), "A の原本は A にある");
    // 2つの App は同じ機械のファイルを見るので、別の機械と同じく B から A の原本が見えない形にする
    std::fs::remove_dir_all(a.root.join(PHOTOS)).unwrap();
    assert!(!originals_notice(&b), "A の原本の場所は B では確かめない");
    cleanup(a);
    cleanup(b);
}

/// 別の端末の作品に足す行（段1設計 決め81、core-sign の決め49、core-store の決め61）：TSA を持たない A が書き出した作品
/// （時刻証明は保留）を揃えで受けた B は、撮影の名前の表示の訂正と保留の時刻証明を足せる（書く端末の追記の流れに入る。
/// 1本の流れは1つの端末だけが書く：台帳 STO-012）。揃えを戻した A も同じ見え方になる。
#[test]
fn s09e_rows_for_works_of_another_device() {
    let lookup = Arc::new(MemoryLookup::new());
    let directory = Arc::new(MemoryDirectory::new());
    let tsa = core_sign::testing::fake_tsa();
    let a = build_with(BuildOpts {
        lookup: Some(lookup.clone()),
        directory: Some(directory.clone()),
        device_name: Some("A".into()),
        with_models: true,
        ..Default::default()
    });
    let b = build_with(BuildOpts {
        lookup: Some(lookup),
        directory: Some(directory),
        device_name: Some("B".into()),
        tsa: Some(vec![tsa.credential(1)]),
        ..Default::default()
    });
    Startup::run(&a.app).unwrap();
    create_identity(&a);
    st::record_consent(&a.app, "1", true).unwrap();
    Startup::run(&b.app).unwrap();
    b.app.arc().start_sync();
    let (_, phrase) = settings::device_link_qr(&b.app).unwrap();
    settings::link_device(&a.app, &phrase).unwrap();
    assert!(drain_until(&b, PeerEventKind::Linked), "B にリンクの知らせ");
    st::record_consent(&b.app, "1", true).unwrap();
    // A：TSA を持たないので時刻証明は保留
    export_one_sns(&a);
    let q = core_sign::works::Query::default();
    let id = works::list_works(&a.app, &q)[0].id.clone();
    assert_eq!(home::pending_timestamps(&a.app), 1);
    BackgroundJobs::device_sync(&a.app.arc());
    BackgroundJobs::device_sync(&b.app.arc());
    // B：A の作品が届き、表示の訂正と保留の時刻証明を足せる
    assert!(
        works::work_detail(&b.app, &id).is_some(),
        "揃えで A の作品が届く"
    );
    works::correct_work(
        &b.app,
        &id,
        vec![core_sign::model::Changed {
            field: "shoot".into(),
            before: serde_json::json!(null),
            after: serde_json::json!("B で直した"),
        }],
    )
    .unwrap();
    assert_eq!(
        works::work_detail(&b.app, &id)
            .unwrap()
            .shoot_now
            .as_deref(),
        Some("B で直した")
    );
    BackgroundJobs::pending_timestamps(&b.app.arc()).unwrap();
    assert_eq!(
        home::pending_timestamps(&b.app),
        0,
        "B が A の作品の時刻証明を付けた"
    );
    // 揃えを戻した A も同じ見え方
    BackgroundJobs::device_sync(&b.app.arc());
    BackgroundJobs::device_sync(&a.app.arc());
    let d = works::work_detail(&a.app, &id).unwrap();
    assert_eq!(d.shoot_now.as_deref(), Some("B で直した"));
    assert_eq!(home::pending_timestamps(&a.app), 0);
    assert_clean(&a);
    assert_clean(&b);
    cleanup(a);
    cleanup(b);
}

/// T-L1-12 の消去の順の最初の段（段1設計 決め157。第9章 2.3 の4）：リンクした端末で「この端末の記録を消す」を流すと、
/// 先に相手へ「この端末を外した」を送り（答えの `announced_to`）、相手の端末の一覧から消える。
#[test]
fn s09g_wiped_device_tells_the_linked_device() {
    let (a, b) = pair();
    Startup::run(&a.app).unwrap();
    create_identity(&a);
    st::record_consent(&a.app, "1", true).unwrap();
    Startup::run(&b.app).unwrap();
    b.app.arc().start_sync();
    let (_, phrase) = settings::device_link_qr(&b.app).unwrap();
    settings::link_device(&a.app, &phrase).unwrap();
    assert!(drain_until(&b, PeerEventKind::Linked), "B にリンクの知らせ");
    st::record_consent(&b.app, "1", true).unwrap();
    assert_eq!(settings::devices(&a.app).len(), 1);
    b.app
        .settings
        .set("device.identity.os_auth", serde_json::json!(false))
        .unwrap();
    let r = settings::wipe_device(&b.app, "消す").unwrap();
    assert_eq!(r.announced_to.len(), 1, "{r:?}");
    assert!(r.keys_wiped && r.failed.is_empty(), "{r:?}");
    assert!(!b.app.paths.data_dir().exists());
    assert!(
        drain_until(&a, PeerEventKind::Removed),
        "A に「外した」の知らせ"
    );
    assert!(
        settings::devices(&a.app).is_empty(),
        "A の一覧から B が消える"
    );
    assert_clean(&a);
    cleanup(a);
    let _ = std::fs::remove_dir_all(&b.root);
}
