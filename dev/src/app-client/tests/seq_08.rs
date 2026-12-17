// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! L1 S-08 控え（T-L1-08）：作って読み直し、差分、戻して連鎖の検証が通る、壊した控え、回復の鍵の QR、違うルートの控え、引き継ぎとして開く。

use app_client::commands::{backup, editor, exporting as ex, startup as st};
use app_client::jobs::BackgroundJobs;
use app_client::startup::Startup;
use app_client::testing::*;
use app_client::AppState;
use core_backup::destinations::DestKind;
use core_backup::reader::MergePolicy;
use core_backup::writer::{BackupFile, BackupOutcome, OriginalsEstimate};

// D-10 の目印を含む合言葉（記録に出てはならない。T-L1-17）
const PASS: &str = "correct horse battery staple D10MARKPASS";

/// 写真を1枚 SNS 用に書き出し、原本の道を返す（seq_05 の `export_one` と同じ形）。
fn export_one(f: &Fx) -> std::path::PathBuf {
    let p = photo_jpeg(&f.root.join(PHOTOS), "a.jpg", 480, 360);
    let t = editor::templates_create(&f.app).unwrap();
    let s = ex::create_session(
        &f.app,
        &ex::CreateSessionInput {
            name: "撮影".into(),
            photos: vec![p.clone()],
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
    assert_eq!(r.exported.len(), 1, "1枚書き出した");
    p
}

/// core-backup の決め49・app-client の決め93：初回の控えに原本を含める窓の見積もり（第8章 5.5、第10章 3.6）。身元を
/// 作った直後は原本が無いので0、1枚書き出した後はその原本1つとファイルの大きさ。
#[test]
fn s08_originals_estimate_counts_exported_originals() {
    // 書き出しは透かしと自動配置の模型が要る（seq_05 と同じ）
    let f = build("0.1.0", true);
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    st::record_consent(&f.app, "1", true).unwrap();
    assert_eq!(
        backup::backup_originals_estimate(&f.app),
        OriginalsEstimate { count: 0, bytes: 0 }
    );
    let original = export_one(&f);
    let est = backup::backup_originals_estimate(&f.app);
    assert_eq!(
        est,
        OriginalsEstimate {
            count: 1,
            bytes: std::fs::metadata(&original).unwrap().len()
        }
    );
    fixture("backup_originals_estimate", &est);
    cleanup(f);
}

fn written(o: BackupOutcome) -> BackupFile {
    match o {
        BackupOutcome::Written { file } => *file,
        other => panic!("expected a written backup, got {other:?}"),
    }
}

fn first_backup(f: &Fx) -> (String, BackupFile, String) {
    let dest = f.root.join("usb");
    std::fs::create_dir_all(&dest).unwrap();
    let added = backup::add_destination(
        &f.app,
        DestKind::Removable {
            label: "USB".into(),
        },
        Some(&dest),
    )
    .unwrap();
    let secret = added.recovery_secret.clone().expect("回復の鍵");
    let file = written(backup::create_backup(&f.app, &added.dest.id, Some(PASS)).unwrap());
    (added.dest.id, file, secret)
}

/// app-client の段1設計 決め31：引き継ぎの窓（読み取り専用）の時刻証明は、身元があっても個人のルートを延ばさない。
#[test]
fn epoch_hook_is_quiet_in_a_successor_window() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    st::record_consent(&f.app, "1", true).unwrap();
    let (_dest, full, secret) = first_backup(&f);
    let tsa = core_sign::testing::fake_tsa();
    let s = build_with(BuildOpts {
        successor: Some("t2".into()),
        online: true,
        tsa: Some(vec![tsa.credential(1)]),
        ..Default::default()
    });
    Startup::run(&s.app).unwrap();
    pick(&s.app, &full.path);
    backup::open_as_successor(&s.app, &full.path, &secret).unwrap();
    assert!(
        s.app.identity.current().is_some(),
        "引き継ぎの窓に身元がある"
    );
    let first = |x: &Fx| {
        x.app
            .identity
            .epoch_info()
            .and_then(|e| e.first_timestamp_date)
    };
    let before = first(&s);
    let set = app_client::commands::cases::tsa_set(&s.app, false);
    s.app
        .timestamps
        .timestamp(&s.app.http, b"successor", &set)
        .unwrap();
    assert_eq!(first(&s), before, "延ばさない");
    cleanup(s);
    cleanup(f);
}

/// app-client の段1設計 決め99：手動の「控えから戻す」も、控えの身元を入れた結果を知らせる（裏の追いつき・同期と同じ
/// `identity_notices`。台帳の AUT-013・014 の「入れずに知らせる」も同じ口）。元の端末で表示の名を直してから差分を作り、
/// 別の端末で全体→差分の順に戻す（core-backup の `catch_up_adopts_newer_identity` と同じ場面）。
#[test]
fn s08_restore_notices_the_identity() {
    use app_client::commands::identity_status;
    use app_client::events::Event as Ev;
    use core_identity::validator::{IdentityInput, Role};
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    st::record_consent(&f.app, "1", true).unwrap();
    let (dest_id, full, _secret) = first_backup(&f);
    identity_status::update_identity(
        &f.app,
        &IdentityInput {
            handle: "あや2".into(),
            role: Some(Role::Cosplayer),
            accounts: vec!["https://x.com/aya".into()],
        },
    )
    .unwrap();
    let diff = written(backup::create_backup(&f.app, &dest_id, Some(PASS)).unwrap());
    let g = fx();
    Startup::run(&g.app).unwrap();
    pick(&g.app, &full.path);
    pick(&g.app, &diff.path);
    pick(&g.app, &f.root);
    let pass = || backup::SecretInput::Passphrase { value: PASS.into() };
    backup::restore_backup(&g.app, &full.path, &pass(), Some(MergePolicy::Fresh), false).unwrap();
    g.sink.take();
    let r2 = backup::restore_backup(
        &g.app,
        &diff.path,
        &pass(),
        Some(MergePolicy::SameRoot),
        false,
    )
    .unwrap();
    assert_eq!(
        r2.identity,
        Some(core_identity::identity::AdoptOutcome::Adopted {
            root_changed: false
        })
    );
    let evs = g.sink.take();
    assert!(
        evs.iter()
            .any(|e| matches!(e, Ev::Notice { key, .. } if key == "notice.identity_adopted")),
        "{evs:?}"
    );
    cleanup(g);
    cleanup(f);
}

#[test]
fn s08_create_diff_restore_and_successor() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    st::record_consent(&f.app, "1", true).unwrap();
    editor::templates_create(&f.app).unwrap();
    let (dest_id, full, secret) = first_backup(&f);
    assert!(full.path.exists());
    // 変化の後の2つ目（差分）
    editor::templates_create(&f.app).unwrap();
    let diff = written(backup::create_backup(&f.app, &dest_id, Some(PASS)).unwrap());
    assert_ne!(diff.path, full.path);
    assert_eq!(diff.manifest.kind, core_backup::manifest::BackupKind::Diff);
    // 変わった物が無ければ書かない（決め29）
    assert_eq!(
        backup::create_backup(&f.app, &dest_id, None).unwrap(),
        BackupOutcome::UpToDate
    );
    let v = backup::backup_destinations(&f.app);
    assert_eq!(v.configured[0].backups.len(), 2);
    // 回復の鍵の QR を読む
    let qr = qr_png(
        &f.app.paths.cache_dir().join("qr"),
        &core_common::url::AppUrl::Recovery {
            age_secret_key: zeroize::Zeroizing::new(secret.clone()),
        },
    );
    let decoded = backup::decode_recovery_qr(&f.app, &qr).unwrap();
    fixture("decode_recovery_qr", &"AGE-SECRET-KEY-***".to_string());
    assert_eq!(decoded, secret);
    // 別の端末（空の記録）に戻す：全体 → 差分の順で連鎖が揃い、検証が通る
    let g = fx();
    Startup::run(&g.app).unwrap();
    // 別の App の置き場の控えは、利用者が選んだ物として範囲に足す（段2設計 項2）
    pick(&g.app, &full.path);
    pick(&g.app, &diff.path);
    pick(&g.app, &f.root);
    let r = backup::restore_backup(
        &g.app,
        &full.path,
        &backup::SecretInput::Passphrase { value: PASS.into() },
        Some(MergePolicy::Fresh),
        false,
    )
    .unwrap();
    fixture("restore_backup", &r);
    assert!(r.keys_imported);
    let r2 = backup::restore_backup(
        &g.app,
        &diff.path,
        &backup::SecretInput::Passphrase { value: PASS.into() },
        Some(MergePolicy::SameRoot),
        false,
    )
    .unwrap();
    assert!(r2.rows_rejected.is_empty(), "{:?}", r2.rows_rejected);
    assert_eq!(
        r2.applied_seqs,
        vec![1, 2],
        "the whole chain up to the picked file"
    );
    assert_eq!(
        editor::templates_list(&g.app).len(),
        editor::templates_list(&f.app).len()
    );
    assert_clean(&g);
    // 壊した控えは通らない（BAK）
    let broken = f.root.join("broken.zip");
    let mut bytes = std::fs::read(&full.path).unwrap();
    let n = bytes.len();
    bytes[n / 2] ^= 0xff;
    std::fs::write(&broken, &bytes).unwrap();
    let e = backup::restore_backup(
        &g.app,
        &broken,
        &backup::SecretInput::Passphrase { value: PASS.into() },
        Some(MergePolicy::SameRoot),
        false,
    )
    .unwrap_err();
    assert_eq!(e.category, core_common::error::Category::BAK);
    cleanup(g);
    // 違うルート（別の人）の記録がある端末に戻すと選択を求める
    let h = fx();
    Startup::run(&h.app).unwrap();
    create_identity(&h);
    pick(&h.app, &full.path);
    let e = backup::restore_backup(
        &h.app,
        &full.path,
        &backup::SecretInput::Passphrase { value: PASS.into() },
        None,
        false,
    )
    .unwrap_err();
    assert_eq!(e.number_text(), "BAK-007");
    cleanup(h);
    // 引き継ぎとして開く（別の窓・別の置き場。回復の鍵。読み取り専用。決め31）。本人のアプリでは開かない
    assert_eq!(
        backup::open_as_successor(&f.app, &full.path, &secret)
            .unwrap_err()
            .number_text(),
        "INP-019"
    );
    let s = build_with(BuildOpts {
        successor: Some("t1".into()),
        ..Default::default()
    });
    assert_eq!(
        s.app.identifier, "jp.nrsd.c2pa4cosplayer.successor.t1",
        "its own place and single-instance key"
    );
    Startup::run(&s.app).unwrap();
    assert!(st::get_startup_state(&s.app).successor_instance);
    pick(&s.app, &full.path);
    let rep = backup::open_as_successor(&s.app, &full.path, &secret).unwrap();
    fixture("open_as_successor", &rep);
    assert_eq!(s.app.state(), AppState::Successor);
    assert!(!rep.keys_imported);
    // 引き継ぎの窓は裏の控え（作成・まとめ直し・月1の確かめ）を動かさない（読み取り専用。core-backup の
    // 段2設計の実装の敵対的監査 BM19）
    s.sink.take();
    app_client::jobs::BackgroundJobs::backup_due(&s.app).unwrap();
    assert_eq!(
        s.app.settings.get(core_backup::keys::LAST_CONSOLIDATED),
        None
    );
    assert!(!s.sink.take().iter().any(|e| matches!(
        e,
        app_client::events::AppEvent::Notice { key, .. } if key == "notice.backup_verify_failed"
    )));
    // 合言葉を1度入れる（鍵が揃っていても同じ鍵を入れ直すだけ）、回復の鍵を作り直す（決め33・36）
    backup::unlock_backup_key(&f.app, PASS).unwrap();
    fixture("unlock_backup_key", &());
    let renewed =
        backup::recreate_recovery_key(&f.app, "violet tractor sings at midnight 47").unwrap();
    assert!(renewed.starts_with("AGE-SECRET-KEY-1"));
    assert_ne!(renewed, secret);
    fixture("recreate_recovery_key", &"AGE-SECRET-KEY-***".to_string());
    assert!(app_client::guard::Guard::check_state("start_export", AppState::Successor).is_err());
    cleanup(s);
    assert_clean(&f);
    // 回復の鍵は流すたびに変わる字なので、受けた字をその場で工程の記録から探す（D-10。T-L1-17。決め110 (b)）
    let hits = core_common::logging::find_in_logs(test_log_dir(), &[&secret, &renewed]);
    assert!(hits.is_empty(), "記録に回復の鍵が出ている {hits:?}");
    cleanup(f);
}

/// 身元・同意・テンプレート1つの端末で最初の全体の控えを作る（T-L1-08 の足した3本の準備）。
fn device_with_backup(version: &str) -> (Fx, String, BackupFile, String) {
    let f = build(version, false);
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    st::record_consent(&f.app, "1", true).unwrap();
    editor::templates_create(&f.app).unwrap();
    let (dest_id, full, secret) = first_backup(&f);
    (f, dest_id, full, secret)
}

/// T-L1-08 の「欠けた差分で止まる」と回復の鍵での戻し（段1設計 決め154。第8章 5.3、台帳 BAK-010）：連なりに欠けが
/// あれば何も当てずに止め、欠けの手前までの選びでは全体だけを当てる。
#[test]
fn s08_missing_diff_stops_and_recovery_key_restores() {
    let (f, dest_id, _full, secret) = device_with_backup("0.1.0");
    editor::templates_create(&f.app).unwrap();
    let d2 = written(backup::create_backup(&f.app, &dest_id, Some(PASS)).unwrap());
    editor::templates_create(&f.app).unwrap();
    let d3 = written(backup::create_backup(&f.app, &dest_id, Some(PASS)).unwrap());
    assert_eq!((d2.manifest.seq, d3.manifest.seq), (2, 3));
    std::fs::remove_file(&d2.path).unwrap();
    // 別の端末（空の記録）で、差分2の欠けた連なりの差分3を回復の鍵で戻す
    let g = fx();
    Startup::run(&g.app).unwrap();
    pick(&g.app, &f.root);
    // 起動は既定のテンプレートを置く（id が固定で、戻すと同じ物に重なる。core-work の templates.rs）
    let defaults = editor::templates_list(&g.app).len();
    let key = backup::SecretInput::RecoveryKey {
        value: secret.clone(),
    };
    let e = backup::restore_backup(&g.app, &d3.path, &key, Some(MergePolicy::Fresh), false)
        .unwrap_err();
    assert_eq!(e.number_text(), "BAK-010");
    assert_eq!(
        editor::templates_list(&g.app).len(),
        defaults,
        "何も当てずに止める"
    );
    let r = backup::restore_backup(&g.app, &d3.path, &key, Some(MergePolicy::Fresh), true).unwrap();
    assert_eq!(r.applied_seqs, vec![1], "欠けの手前（全体）まで");
    assert_eq!(
        editor::templates_list(&g.app).len(),
        defaults + 1,
        "全体の時のテンプレート1つ"
    );
    assert_clean(&g);
    cleanup(g);
    cleanup(f);
}

/// T-L1-08 の「新しい版の控え」（段1設計 決め154。第8章 5.3、台帳 BAK-005）：自分より新しいアプリで作った控えは
/// 取り込まない（誤りの文言が更新を促す）。
#[test]
fn s08_backup_from_a_newer_app_is_refused() {
    let (f, _dest_id, full, _secret) = device_with_backup("9.9.9");
    assert_eq!(full.manifest.app_version, "9.9.9");
    let g = fx();
    Startup::run(&g.app).unwrap();
    pick(&g.app, &f.root);
    let defaults = editor::templates_list(&g.app).len();
    let e = backup::restore_backup(
        &g.app,
        &full.path,
        &backup::SecretInput::Passphrase { value: PASS.into() },
        Some(MergePolicy::Fresh),
        false,
    )
    .unwrap_err();
    assert_eq!(e.number_text(), "BAK-005");
    assert_eq!(
        editor::templates_list(&g.app).len(),
        defaults,
        "取り込まない"
    );
    cleanup(g);
    cleanup(f);
}

/// T-L1-08 の「まとめ直し」（段1設計 決め154。第8章 5.6）：裏の控えの仕事がまとめ直しの期限に新しい全体を作り、それ
/// より前のこの端末の差分を消す。2度目は期限まで行わない。
#[test]
fn s08_consolidation_writes_a_full_and_drops_older_diffs() {
    let (f, dest_id, full, _secret) = device_with_backup("0.1.0");
    editor::templates_create(&f.app).unwrap();
    let diff = written(backup::create_backup(&f.app, &dest_id, Some(PASS)).unwrap());
    let seqs = |f: &Fx| -> Vec<u32> {
        backup::backup_destinations(&f.app).configured[0]
            .backups
            .iter()
            .map(|b| b.seq)
            .collect()
    };
    assert_eq!(seqs(&f), vec![1, 2]);
    BackgroundJobs::backup_due(&f.app.arc()).unwrap();
    assert!(full.path.exists(), "全体は消さない");
    assert!(!diff.path.exists(), "新しい全体より前の差分を消す");
    assert_eq!(seqs(&f), vec![1, 1], "前の全体と新しい全体");
    BackgroundJobs::backup_due(&f.app.arc()).unwrap();
    assert_eq!(seqs(&f), vec![1, 1], "期限まではまとめ直さない");
    assert_clean(&f);
    cleanup(f);
}
