// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! L1 S-07 裏の処理（T-L1-07）：時刻証明の後付け（偽の TSA）、束ねた時刻証明と ERS、参照情報の取得（手元の TUF の置き場）と更新の案内、
//! 原本の確かめ・掃除・空き、期限の知らせ。時を進めて24時間の判定を見る。

use app_client::commands::{
    backup, cases, editor, exporting as ex, guidance, home, notices, startup as st, works,
};
use app_client::events::Event as Ev;
use app_client::jobs::BackgroundJobs;
use app_client::startup::Startup;
use app_client::testing::*;

fn export_sns(f: &Fx, n: usize) {
    let dir = f.root.join(PHOTOS);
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
    // 一覧は要約（app-client の決め76）。応答の数は詳細で見る
    let states: Vec<(String, String)> =
        works::list_works(&f.app, &core_sign::works::Query::default())
            .iter()
            .map(|s| {
                let n = works::work_detail(&f.app, &s.id)
                    .map(|d| d.data.tsa.responses.len())
                    .unwrap_or(0);
                (s.id.clone(), format!("{:?}/{n}", s.tsa_state))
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
        .all(|s| s.tsa_state == core_sign::model::TsaState::Attached));
    assert!(
        all.iter()
            .all(|s| works::work_detail(&f.app, &s.id).is_some_and(|d| d
                .data
                .tsa
                .responses
                .iter()
                .all(|r| r.root_sha256.is_some()))),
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
    // G-21 の一覧にも参照情報の更新の行が出る（第10章 3.7。段1設計 決め69）
    assert!(
        ns.iter()
            .any(|n| n.key == "notice.reference_updated" && n.id == "ref-updated:2"),
        "{ns:?}"
    );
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

/// S-07c・第8章 7「GitHub への依存」：最初の取得先（GitHub の公開ページ）が落ちていても、次の取得先（ミラー）から
/// 参照情報の新しい版を取り、落ちた取得先は後ろへ回る（T-L1-07、R-8-7-1。app-client の段1設計 決め169）。
#[test]
fn s07c_reference_from_the_second_source_when_the_first_is_down() {
    let key = core_ref::testing::gen_key();
    let dir = core_ref::testing::tempdir();
    let mut o = core_ref::testing::Opts::v(2);
    o.files = fixture_files();
    let repo = core_ref::testing::build_repo(&dir, &key, o);
    let mirror = core_ref::testing::serve(repo.dir.clone());
    let down = url::Url::parse("http://127.0.0.1:9/").unwrap();
    let f = build_with(BuildOpts {
        online: true,
        sources: Some(vec![down.clone(), mirror.clone()]),
        trusted_root: Some(repo.root.clone()),
        ..Default::default()
    });
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    st::record_consent(&f.app, "1", true).unwrap();
    assert_eq!(f.app.ref_store.current_version(), 1, "同梱の包み");
    BackgroundJobs::ref_and_update(&f.app.arc()).unwrap();
    assert_eq!(
        f.app.ref_store.current_version(),
        2,
        "最初の取得先が落ちていても次の取得先から新しい版"
    );
    let order = f.app.sources.ordered();
    assert_eq!(order[0].base, mirror, "落ちた取得先は後ろへ回る");
    let dead = order.iter().find(|s| s.base == down).unwrap();
    assert_eq!(dead.failures, 1);
    cleanup(f);
}

/// S-07d・f：原本の確かめ（無い・違う）、掃除と空き、期限の知らせ。
/// 段1設計 決め85：作品の縮小の画像は、訂正の後の出力の場所と、結び付け直した後の原本から探す（書き出しの時の場所に
/// 出力も原本も無い作品）。
#[test]
fn s07dg_thumbnail_follows_moved_output_and_original() {
    let f = build("0.1.0", true);
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    export_sns(&f, 1);
    let id = works::list_works(&f.app, &core_sign::works::Query::default())[0]
        .id
        .clone();
    let w = works::work_detail(&f.app, &id).unwrap();
    // 原本を結び付けずに動かし、出力のフォルダーを移して、移した先を訂正の行で足す（訂正版の口と同じ形）
    let orig = std::path::PathBuf::from(&w.data.original.path);
    let moved = orig.with_file_name("moved.jpg");
    std::fs::rename(&orig, &moved).unwrap();
    let out_dir = std::path::PathBuf::from(&w.data.output.locations[0]);
    let moved_out = f.root.join("moved_out");
    std::fs::rename(&out_dir, &moved_out).unwrap();
    f.app
        .works
        .correct(
            &id,
            vec![core_sign::model::Changed {
                field: core_sign::works::LOCATIONS_FIELD.into(),
                before: serde_json::json!(null),
                after: serde_json::json!([moved_out.to_string_lossy()]),
            }],
            "0.1.0",
        )
        .unwrap();
    assert!(
        works::work_thumbnail(&f.app, &id).is_some(),
        "訂正の後の出力の場所から"
    );
    // 出力を消し、原本を結び付け直す
    std::fs::remove_dir_all(&moved_out).unwrap();
    works::link_original(&f.app, &id, &moved).unwrap();
    assert!(
        works::work_thumbnail(&f.app, &id).is_some(),
        "結び付け直した原本から"
    );
    cleanup(f);
}

#[test]
fn s07df_originals_retention_and_alarms() {
    let f = build("0.1.0", true);
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    export_sns(&f, 1);
    let first = works::list_works(&f.app, &core_sign::works::Query::default())[0]
        .id
        .clone();
    let w = &works::work_detail(&f.app, &first).unwrap().data;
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
    // G-12 の印は端末の記録から（段1設計 決め82）：動かした原本の作品の行が1つ
    let checks = works::original_issues(&f.app);
    fixture("original_issues", &checks);
    assert_eq!(checks.issues.len(), 1, "{checks:?}");
    assert_eq!(checks.issues[0].work_id, w.id.display);
    // 動いていない時の取り消しは次の探しを止めない（探しは始めに新しい取り消しの印を置く。段1設計 決め83）
    works::cancel_find_originals(&f.app);
    fixture("cancel_find_originals", &());
    // 原本を探す（段1設計 決め83）：動かした先のフォルダーを選んで探すと結び付け直し、印が消える
    let found = works::find_originals(&f.app, moved.parent().unwrap()).unwrap();
    fixture("find_originals", &found);
    assert_eq!(found.linked, 1, "{found:?}");
    assert!(found.missing.is_empty());
    assert!(
        works::original_issues(&f.app).issues.is_empty(),
        "印が消える"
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

/// 段1設計 決め129（(69)。core-backup の決め27 の「呼ぶ側が知らせる」）：控えが変わった原本を入れなかった時は、原本の
/// 確かめを回して知らせと G-12 の印を出す（次の起動を待たない）。
#[test]
fn s07d_backup_skipping_a_changed_original_tells() {
    let f = build("0.1.0", true);
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    export_sns(&f, 1);
    let first = works::list_works(&f.app, &core_sign::works::Query::default())[0]
        .id
        .clone();
    let w = works::work_detail(&f.app, &first).unwrap().data;
    // 原本の中身を変える（大きさも変わる）
    let orig = std::path::PathBuf::from(&w.original.path);
    let mut bytes = std::fs::read(&orig).unwrap();
    bytes.extend_from_slice(b"edited after export");
    std::fs::write(&orig, bytes).unwrap();
    let dest = f.root.join("usb");
    std::fs::create_dir_all(&dest).unwrap();
    let added = backup::add_destination(
        &f.app,
        core_backup::destinations::DestKind::Removable {
            label: "USB".into(),
        },
        Some(&dest),
    )
    .unwrap();
    f.sink.take();
    let core_backup::writer::BackupOutcome::Written { file } = backup::create_backup(
        &f.app,
        &added.dest.id,
        Some("correct horse battery staple 2026"),
    )
    .unwrap() else {
        panic!("the first backup is written");
    };
    assert_eq!(file.originals_skipped, vec![w.id.display.clone()]);
    assert!(
        f.sink
            .take()
            .iter()
            .any(|e| matches!(e, Ev::Notice { key, .. } if key == "notice.originals")),
        "原本の知らせ"
    );
    let checks = works::original_issues(&f.app);
    assert_eq!(checks.issues.len(), 1, "{checks:?}");
    assert_eq!(checks.issues[0].work_id, w.id.display);
    cleanup(f);
}

/// T-L1-02 の「不同意では参照情報を取らず他は動く」（段1設計 決め159。第12章 4.3、台帳 REF-007）：新しい版の置き場を
/// 取得先にしても、同意を断った端末の裏の取得は参照情報を取らない。
#[test]
fn s07c_refused_consent_does_not_fetch_reference() {
    let key = core_ref::testing::gen_key();
    let mut o = core_ref::testing::Opts::v(2);
    o.files = fixture_files();
    let repo = core_ref::testing::build_repo(&core_ref::testing::tempdir(), &key, o);
    let base = core_ref::testing::serve(repo.dir.clone());
    let f = build_with(BuildOpts {
        online: true,
        sources: Some(vec![base]),
        trusted_root: Some(repo.root.clone()),
        ..Default::default()
    });
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    st::record_consent(&f.app, "1", false).unwrap();
    BackgroundJobs::ref_and_update(&f.app.arc()).unwrap();
    assert_eq!(f.app.ref_store.current_version(), 1, "同梱の包みのまま");
    assert_clean(&f);
    cleanup(f);
}

/// T-L1-07 の「偽・期限切れ」の参照情報（段1設計 決め152。第8章 3.4 の確かめの表、台帳 REF-005・REF-006・REF-009）：
/// 書き換えた包みは使わずに番号つきで知らせ、網からの TUF の timestamp の切れは取得の失敗として知らせず、委任
/// `reference` の期限を過ぎた包みは使い続けて G-21 に「参照情報が古い」を出す。
#[test]
fn s07c_forged_and_expired_references() {
    let key = core_ref::testing::gen_key();
    // 置き場を作って `tweak` で手を加え、それを取得先にした組み立てで裏の取得を1度流す。`sign_key` があれば置き場は
    // その鍵で署名し、信頼の起点は元の鍵の root のまま（偽の署名。試験の設計書 04 の D-9。段1設計 決め161）
    let run_signed = |o: core_ref::testing::Opts,
                      tweak: &dyn Fn(&std::path::Path),
                      sign_key: Option<&[u8]>|
     -> (Fx, Vec<Ev>) {
        let repo = core_ref::testing::build_repo(
            &core_ref::testing::tempdir(),
            sign_key.unwrap_or(&key),
            o,
        );
        tweak(&repo.dir);
        // 信頼の起点の root は鍵だけで決まる（core-ref の `tampered_metadata_is_rejected` と同じ作り方）
        let trust = match sign_key {
            Some(_) => {
                core_ref::testing::build_repo(
                    &core_ref::testing::tempdir(),
                    &key,
                    core_ref::testing::Opts::v(1),
                )
                .root
            }
            None => repo.root.clone(),
        };
        let base = core_ref::testing::serve(repo.dir.clone());
        let f = build_with(BuildOpts {
            online: true,
            sources: Some(vec![base]),
            trusted_root: Some(trust),
            ..Default::default()
        });
        Startup::run(&f.app).unwrap();
        create_identity(&f);
        st::record_consent(&f.app, "1", true).unwrap();
        f.sink.take();
        BackgroundJobs::ref_and_update(&f.app.arc()).unwrap();
        let evs = f.sink.take();
        (f, evs)
    };
    let run =
        |o: core_ref::testing::Opts, tweak: &dyn Fn(&std::path::Path)| run_signed(o, tweak, None);
    let rejected = |evs: &[Ev]| -> Vec<Option<String>> {
        evs.iter()
            .filter_map(|e| match e {
                Ev::Notice { key, number, .. } if key == "notice.reference_rejected" => {
                    Some(number.clone())
                }
                _ => None,
            })
            .collect()
    };
    let v2 = || {
        let mut o = core_ref::testing::Opts::v(2);
        o.files = fixture_files();
        o
    };
    // 偽：ファイルを書き換えた包みは全体を使わず、「参照情報を使わなかった」を番号つきで知らせる（REF-005）。手元と
    // SHA-256 が違うファイルだけを取得する（第8章 3.4）ので、同梱と中身の違うファイルを1つ置いてそれを書き換える
    let mut o = v2();
    for (name, bytes) in o.files.iter_mut() {
        if name == "notices.json" {
            bytes.push(b'\n');
        }
    }
    let (f, evs) = run(o, &|d| {
        let p = d.join("reference/2/notices.json.zst");
        let mut b = std::fs::read(&p).unwrap();
        b.push(0);
        std::fs::write(&p, b).unwrap();
    });
    assert_eq!(f.app.ref_store.current_version(), 1, "同梱の包みのまま");
    assert_eq!(rejected(&evs), vec![Some("REF-005".to_string())], "{evs:?}");
    assert_clean(&f);
    cleanup(f);
    // TUF の timestamp の切れ：取得の失敗として次の確かめで試し、利用者には知らせない（REF-009）
    let mut o = v2();
    o.timestamp_days = -1;
    let (f, evs) = run(o, &|_| {});
    assert_eq!(f.app.ref_store.current_version(), 1);
    assert!(rejected(&evs).is_empty(), "{evs:?}");
    assert_clean(&f);
    cleanup(f);
    // 委任 reference の期限の切れ：手元の最新として使い、G-21 に「参照情報が古い」を出す（REF-006）
    let mut o = v2();
    o.reference_days = -1;
    let (f, _) = run(o, &|_| {});
    assert_eq!(f.app.ref_store.current_version(), 2, "期限を過ぎても使う");
    let ns = notices::notices(&f.app);
    assert!(
        ns.iter()
            .any(|n| n.id == "ref-expired" && n.number.as_deref() == Some("REF-006")),
        "{ns:?}"
    );
    assert_clean(&f);
    cleanup(f);
    // 偽の署名：信頼の起点の root と違う鍵で署名した置き場は使わない（REF-003。段1設計 決め161）
    let other = core_ref::testing::gen_key();
    let (f, evs) = run_signed(v2(), &|_| {}, Some(&other));
    assert_eq!(f.app.ref_store.current_version(), 1, "同梱の包みのまま");
    assert_eq!(rejected(&evs), vec![Some("REF-003".to_string())], "{evs:?}");
    assert_clean(&f);
    cleanup(f);
}

/// S-07c の訂正（app-client の段1設計 決め51・(33)）：訂正の行の付いた版を取ると、誤りを含む版で書き出しその文言の
/// ファイルを使った作品だけが並び、訂正版は作品の出力の場所に作られ、作品データに記録されて並ばなくなる。
#[test]
fn s07c_corrections_list_affected_works_and_errata_records() {
    let key = core_ref::testing::gen_key();
    let dir = core_ref::testing::tempdir();
    // 版2：同封の共通の文言を直し、訂正の行（誤りを含む最初の版1・訂正した版2）を付ける
    let mut files = fixture_files();
    for (p, b) in files.iter_mut() {
        if p == "texts/common.ja.md" {
            b.extend_from_slice("\n訂正した文。\n".as_bytes());
        }
    }
    let mut o = core_ref::testing::Opts::v(2);
    o.files = files;
    o.corrections = vec![core_ref::Correction {
        file: "texts/common.ja.md".into(),
        since: 1,
        fixed: 2,
        reason: core_ref::Text3 {
            ja: "文言の訂正".into(),
            zh: "文言订正".into(),
            en: "Wording fix".into(),
        },
    }];
    let repo = core_ref::testing::build_repo(&dir, &key, o);
    let base = core_ref::testing::serve(repo.dir.clone());
    let f = build_with(BuildOpts {
        online: true,
        with_models: true,
        sources: Some(vec![base]),
        trusted_root: Some(repo.root.clone()),
        ..Default::default()
    });
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    st::record_consent(&f.app, "1", true).unwrap();
    // 同梱の版1で受け渡し用を1枚書き出す（同封の文言のファイルを使う）
    let p = photo_jpeg(&f.root.join(PHOTOS), "a.jpg", 480, 360);
    let t = editor::templates_create(&f.app).unwrap();
    let s = ex::create_session(
        &f.app,
        &ex::CreateSessionInput {
            name: "撮影".into(),
            photos: vec![p],
            template_id: t.id,
            purpose: ex::Purpose::Delivery,
            shoot: Some("夏".into()),
            id_in_filename: false,
            presets: vec![],
            coholder: None,
            grant_id: None,
            dest: None,
            editing: false,
            role: None,
        },
    )
    .unwrap();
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
    let first = works::list_works(&f.app, &Default::default())
        .into_iter()
        .next()
        .expect("作品")
        .id;
    let w = works::work_detail(&f.app, &first).unwrap().data;
    assert_eq!(w.rights.ref_version, 1);
    assert!(
        works::corrections_pending(&f.app).is_empty(),
        "訂正の無い版"
    );
    // 版2を取ると、版1で書き出しそのファイルを使った作品が並ぶ
    BackgroundJobs::ref_and_update(&f.app.arc()).unwrap();
    assert_eq!(f.app.ref_store.current_version(), 2);
    // 作業の同封文書の版は作った時に固定した版のまま（第5章 4「固定と再現」。G-10 が示す。段1設計 決め94）
    assert_eq!(
        ex::open_session(&f.app, &s.id).unwrap().reference_version,
        1
    );
    let pend = works::corrections_pending(&f.app);
    assert_eq!(pend.len(), 1, "{pend:?}");
    assert_eq!((pend[0].since, pend[0].fixed), (1, 2));
    // 訂正版の候補は作品の要約から（連鎖の行を読まない。段1設計 決め80、段2設計 項5 (b)）：流れのフォルダーを
    // 退けても同じ候補が並び、戻して続ける
    let works_dir = f.app.paths.data_dir().join("works");
    let moved = f.root.join("works_moved");
    std::fs::create_dir_all(&moved).unwrap();
    let years: Vec<_> = std::fs::read_dir(&works_dir)
        .unwrap()
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name())
        .collect();
    for y in &years {
        std::fs::rename(works_dir.join(y), moved.join(y)).unwrap();
    }
    assert_eq!(
        works::corrections_pending(&f.app),
        pend,
        "流れを退けても要約から"
    );
    for y in &years {
        std::fs::rename(moved.join(y), works_dir.join(y)).unwrap();
    }
    // 訂正版は作品の出力の場所に作られ、名は今の版。作った版が作品データに入り、並ばなくなる
    let made = works::errata(&f.app, &w.id.display, None).unwrap();
    assert!(!made.needs_dest);
    assert_eq!(made.name, "00_RIGHTS_ERRATA_2.txt");
    let loc = std::path::PathBuf::from(&w.output.locations[0]);
    assert!(loc.join(&made.name).exists() && loc.join(format!("{}.sig", made.name)).exists());
    assert!(
        works::corrections_pending(&f.app).is_empty(),
        "作った後は並ばない"
    );
    cleanup(f);
}

/// T-L1-07 の「期限の知らせ」（段1設計 決め153。第7章 6.3、第10章 3.7「手続の期限」）：期限の3日前の窓と当日に、
/// 知らせの事件・OS の通知・G-21 の行が出る。同じ知らせは2度通知しない。
#[test]
fn s07f_deadline_alarms_three_days_before_and_on_the_day() {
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
        &core_case::model::CaseInput {
            url: format!("{base}/post"),
            image: None,
            screenshots: vec![],
            wacz: None,
            capture_page: true,
            notes: core_case::model::UserNotes::default(),
            tsa: core_case::model::TsaChoice::Free,
            screen_opened_at: "2026-10-11T00:00:00Z".into(),
        },
    )
    .unwrap();
    let id = r.case.case_id.clone();
    // 第22条の窓口（試験の参照情報の手元の投稿先。期限 jp7 は申し出た日から7日）へ、送った日を選んで2度申し立てる。
    // 5日前の申立ての期限は2日後（3日前の窓）、7日前の申立ての期限は今日
    let today = core_common::clock::local_today();
    for back in [5, 7] {
        guidance::record_filing(
            &f.app,
            &guidance::FilingInput {
                case_id: id.clone(),
                venue: "loop:copyright_jp".into(),
                method: core_case::model::FilingMethod::Form,
                sent_at: Some((today - time::Duration::days(back)).to_string()),
                receipt_no: None,
                standing: core_case::model::Standing::CopyrightHolder,
                filing_copy: None,
            },
        )
        .unwrap();
    }
    f.sink.take();
    BackgroundJobs::alarms(&f.app.arc());
    let keys: Vec<String> = f
        .sink
        .take()
        .into_iter()
        .filter_map(|e| match e {
            Ev::Notice { key, .. } if key.starts_with("notice.deadline_") => Some(key),
            _ => None,
        })
        .collect();
    assert!(
        keys.iter().any(|k| k == "notice.deadline_3days")
            && keys.iter().any(|k| k == "notice.deadline_today"),
        "{keys:?}"
    );
    let notified = |f: &Fx| {
        f.os.calls
            .lock()
            .unwrap()
            .iter()
            .filter(|c| c.starts_with("notify:deadline:"))
            .count()
    };
    assert_eq!(notified(&f), 2);
    let ns = notices::notices(&f.app);
    for kind in [":3days", ":today"] {
        assert!(
            ns.iter()
                .any(|n| n.id.starts_with(&format!("deadline:{id}:")) && n.id.ends_with(kind)),
            "{ns:?}"
        );
    }
    // 同じ知らせは2度通知しない
    BackgroundJobs::alarms(&f.app.arc());
    assert_eq!(notified(&f), 2);
    assert_clean(&f);
    cleanup(f);
}
