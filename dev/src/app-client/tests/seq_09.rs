// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! L1 S-09 端末と相手（T-L1-09）：同じ工程の2つの `App`（記憶の名簿）。端末のリンクで鍵が渡り、相手の追加で安全番号が一致し、
//! 書類とテンプレートが届いて取り込まれ、揃えで行が届く。

use std::sync::Arc;

use app_client::commands::{editor, grants, settings, startup as st};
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
    BackgroundJobs::device_sync(&a.app.arc());
    BackgroundJobs::device_sync(&b.app.arc());
    assert!(b.app.identity.current().is_some(), "鍵と身元が渡る");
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
    let q2 = grants::send_template(&b.app, &peer_on_b.id, &t.id).unwrap();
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
