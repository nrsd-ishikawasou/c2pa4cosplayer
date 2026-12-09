// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! L1 S-07 裏の処理（T-L1-07）：時刻証明の後付け（偽の TSA）、束ねた時刻証明と ERS、参照情報の取得（手元の TUF の置き場）と更新の案内、
//! 原本の確かめ・掃除・空き、期限の知らせ。時を進めて24時間の判定を見る。

use app_client::commands::{editor, exporting as ex, home, notices, startup as st, works};
use app_client::events::Event as Ev;
use app_client::jobs::BackgroundJobs;
use app_client::startup::Startup;
use app_client::testing::*;

fn export_sns(f: &Fx, n: usize) {
    let dir = f.root.join("photos");
    let photos: Vec<_> = (0..n)
        .map(|i| photo_jpeg(&dir, &format!("p{i}.jpg"), 320, 240))
        .collect();
    let t = editor::templates_create(&f.app).unwrap();
    let s = ex::create_session(
        &f.app,
        &ex::CreateSessionInput {
            name: "撮影".into(),
            photos,
            template_id: t.id,
            purpose: ex::Purpose::Sns,
            shoot: None,
            id_in_filename: true,
            presets: vec![],
            coholder: None,
            grant_id: None,
            dest: None,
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

/// S-07a・b：オフラインで書き出した作品の時刻証明を接続の後に後付けし、先端の束ねた時刻証明と ERS を作る。
#[test]
fn s07ab_pending_timestamps_attach_and_chain_head_ers() {
    let tsa = core_sign::testing::fake_tsa();
    let f = build_with(BuildOpts {
        with_models: true,
        online: false,
        tsa: Some(vec![tsa.credential(1)]),
        ..Default::default()
    });
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    export_sns(&f, 2);
    assert_eq!(home::pending_timestamps(&f.app), 2);
    // 接続：offline の App でも偽の TSA は手元なので、後付けは http を通る（online の印に依らない）
    f.sink.take();
    BackgroundJobs::pending_timestamps(&f.app.arc()).unwrap();
    let evs = f.sink.take();
    let _ = std::fs::remove_file(f.app.paths.state_dir().join("last-verify.json"));
    let rep =
        core_store::startup::verify_all_on_startup(&f.app.paths, &f.app.chain, &f.app.work_index)
            .unwrap();
    let states: Vec<(String, String)> =
        works::list_works(&f.app, &core_sign::works::Query::default())
            .iter()
            .map(|w| {
                (
                    w.id.display.clone(),
                    format!("{:?}/{}", w.tsa.state, w.tsa.responses.len()),
                )
            })
            .collect();
    assert_eq!(
        home::pending_timestamps(&f.app),
        0,
        "後付けで保留が消える {evs:?} states={states:?} chains q={:?} b={:?} h={:?}",
        rep.chains.quarantined,
        rep.chains.broken,
        rep.chains.head_mismatch
    );
    let all = works::list_works(&f.app, &core_sign::works::Query::default());
    assert!(all
        .iter()
        .all(|w| w.tsa.state == core_sign::model::TsaState::Attached));
    assert!(
        all.iter()
            .all(|w| w.tsa.responses.iter().all(|r| r.root_sha256.is_some())),
        "根の SHA-256 が残る（第3章 4）"
    );
    // 束ねた時刻証明と ERS
    BackgroundJobs::chain_head_timestamp(&f.app.arc()).unwrap();
    assert!(
        f.app.paths.state_dir().join("ers.json").exists(),
        "state/ers.json"
    );
    assert_clean(&f);
    cleanup(f);
}

/// S-07c：手元の TUF の置き場から新しい版を取り、訂正とお知らせが出る。更新の案内の確かめは版が同じなら無し。24時間以内は飛ばす。
#[test]
fn s07c_reference_refresh_from_local_tuf_and_update_check() {
    let key = core_ref::testing::gen_key();
    let dir = core_ref::testing::tempdir();
    let mut o = core_ref::testing::Opts::v(2);
    o.files = fixture_files();
    let repo = core_ref::testing::build_repo(&dir, &key, o);
    let base = core_ref::testing::serve(repo.dir.clone());
    let f = build_with(BuildOpts {
        online: true,
        sources: Some(vec![base]),
        trusted_root: Some(repo.root.clone()),
        ..Default::default()
    });
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    st::record_consent(&f.app, "1", true).unwrap();
    assert_eq!(f.app.ref_store.current_version(), 1, "同梱の包み");
    f.sink.take();
    BackgroundJobs::ref_and_update(&f.app.arc()).unwrap();
    assert_eq!(f.app.ref_store.current_version(), 2, "網から新しい版");
    let evs = f.sink.take();
    assert!(
        evs.iter()
            .any(|e| matches!(e, Ev::Notice { key, .. } if key == "notice.reference_updated")),
        "{evs:?}"
    );
    let ns = notices::notices(&f.app);
    fixture("notices", &ns);
    // 24時間以内はもう取らない（Sources の印）。時を進めると取りに行く（UpToDate）
    assert!(f
        .app
        .sources
        .checked_within(core_net::sources::CheckKind::Ref, time::Duration::hours(24)));
    core_common::clock::advance_for_test(time::Duration::hours(25));
    assert!(!f
        .app
        .sources
        .checked_within(core_net::sources::CheckKind::Ref, time::Duration::hours(24)));
    core_common::clock::advance_for_test(time::Duration::hours(-25));
    assert_clean(&f);
    cleanup(f);
}

/// S-07d・f：原本の確かめ（無い・違う）、掃除と空き、期限の知らせ。
#[test]
fn s07df_originals_retention_and_alarms() {
    let f = build("0.1.0", true);
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    export_sns(&f, 1);
    let w = &works::list_works(&f.app, &core_sign::works::Query::default())[0];
    // 原本を動かす → 確かめで「無い」
    let orig = std::path::PathBuf::from(&w.original.path);
    let moved = orig.with_file_name("moved.jpg");
    std::fs::rename(&orig, &moved).unwrap();
    f.sink.take();
    BackgroundJobs::verify_originals(&f.app.arc()).unwrap();
    assert!(
        f.sink
            .take()
            .iter()
            .any(|e| matches!(e, Ev::Notice { key, .. } if key.contains("original"))),
        "原本の知らせ"
    );
    works::link_original(&f.app, &w.id.display, &moved).unwrap();
    fixture("link_original", &());
    f.sink.take();
    BackgroundJobs::verify_originals(&f.app.arc()).unwrap();
    assert!(
        !f.sink
            .take()
            .iter()
            .any(|e| matches!(e, Ev::Notice { key, .. } if key.contains("original"))),
        "結び付けた後は知らせない"
    );
    BackgroundJobs::retention(&f.app.arc()).unwrap();
    BackgroundJobs::alarms(&f.app.arc());
    assert_clean(&f);
    cleanup(f);
}
