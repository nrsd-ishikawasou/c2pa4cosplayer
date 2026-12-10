// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 手順9・10：台帳 UPD-001〜005・INP-019〜021 と、第1章 7・9.3、第9章 2.3・4.1・4.5・5、第10章 8 の確かめ。
//! 鍵保管は記憶、HTTP 無し、参照情報は同梱の包み（core-ref の `Writer` で作る）。

use std::path::{Path, PathBuf};

use serde_json::json;

use crate::commands::{
    self, backup, editor, exporting, grants, guidance, home, notices, os, settings,
    startup as cmd_startup, works,
};
use crate::events::{Event as Ev, PeerEventKind};
use crate::guard::Guard;
use crate::minisign;
use crate::osbridge::{OsBridgeOps, WATCH_FOLDER_KEY};
use crate::startup::Startup;
use crate::updater::{ApplyTrigger, CodeSignVerifier as _, Staged, Updater};
use crate::wipe::Wipe;
use crate::AppState;

use crate::testing::*;

// ---------------------------------------------------------------------------

#[test]
fn guard_table_follows_screen_states() {
    // T-L2-01（命令の門）
    use AppState::*;
    // 初回の前：起動・確かめる・控えから戻す・お知らせだけ
    assert!(Guard::check_state("get_startup_state", BeforeFirstRun).is_ok());
    assert!(Guard::check_state("inspect_image", BeforeFirstRun).is_ok());
    assert!(Guard::check_state("restore_backup", BeforeFirstRun).is_ok());
    assert!(Guard::check_state("create_backup", BeforeFirstRun).is_ok());
    assert_eq!(
        Guard::check_state("start_export", BeforeFirstRun)
            .unwrap_err()
            .number_text(),
        "INP-019"
    );
    assert_eq!(
        Guard::check_state("register_case", BeforeFirstRun)
            .unwrap_err()
            .number_text(),
        "INP-019"
    );
    // 確かめるだけ：G-13 とヘルプ
    assert!(Guard::check_state("clues", VerifyOnly).is_ok());
    assert!(Guard::check_state("help", VerifyOnly).is_ok());
    assert_eq!(
        Guard::check_state("list_works", VerifyOnly)
            .unwrap_err()
            .number_text(),
        "INP-019"
    );
    // 同意なし：参照情報の取得以外は使える
    assert!(Guard::check_state("start_export", NoConsent).is_ok());
    assert!(Guard::check_state("register_case", NoConsent).is_ok());
    // 20年超・最低限の版未満：書き出し・登録の入口は押せない。証拠一式の取り出しは可
    assert_eq!(
        Guard::check_state("start_export", Over20Years)
            .unwrap_err()
            .number_text(),
        "INP-019"
    );
    assert_eq!(
        Guard::check_state("register_case", BelowMinimumVersion)
            .unwrap_err()
            .number_text(),
        "INP-019"
    );
    assert!(Guard::check_state("export_bundle", Over20Years).is_ok());
    // 新しい端末のリンクの QR は初回の前に通る（core-sync の段1設計 決め25。身元のある端末は SYN-008：
    // `device_link_qr_refuses_with_identity`）。OS のパスワードの確かめはどの状態でも
    assert!(Guard::check_state("device_link_qr", BeforeFirstRun).is_ok());
    assert!(Guard::check_state("verify_os_password", BeforeFirstRun).is_ok());
    assert!(Guard::check_state("verify_os_password", Normal).is_ok());
    assert!(Guard::check_state("rotate_root", Over20Years).is_ok());
    assert!(Guard::check_state("import_update_file", BelowMinimumVersion).is_ok());
    // 読み取り専用：読むだけ。記録を変える命令は断る
    assert!(Guard::check_state("list_cases", MigrationFailed).is_ok());
    assert!(Guard::check_state("regenerate_enclosure", Successor).is_ok());
    assert_eq!(
        Guard::check_state("session_delete", Successor)
            .unwrap_err()
            .number_text(),
        "INP-019"
    );
    assert_eq!(
        Guard::check_state("wipe_device", MigrationFailed)
            .unwrap_err()
            .number_text(),
        "INP-019"
    );
    assert_eq!(
        Guard::check_state("create_backup", Successor)
            .unwrap_err()
            .number_text(),
        "INP-019"
    );
    // 知らない命令
    assert_eq!(
        Guard::check_state("no_such", Normal)
            .unwrap_err()
            .number_text(),
        "INP-019"
    );
}

#[test]
fn startup_state_machine() {
    // 初回の前 → 署名の情報 → 同意なし → 通常
    let f = fx();
    let r = Startup::run(&f.app).unwrap();
    assert_eq!(r.state, AppState::BeforeFirstRun);
    assert!(r.last_exit_was_clean, "初回は正しく閉じた扱い");
    assert!(!r.terms_changed);
    let st = cmd_startup::get_startup_state(&f.app);
    assert_eq!(st.lang, "ja");
    assert!(!st.has_identity);
    create_identity(&f);
    assert_eq!(f.app.state(), AppState::NoConsent);
    assert_eq!(
        cmd_startup::record_consent(&f.app, "1", true).unwrap(),
        AppState::Normal
    );
    // 2回目の起動：通常。正しく閉じずに起動すると印が残る
    let r2 = Startup::run(&f.app).unwrap();
    assert_eq!(r2.state, AppState::Normal);
    assert!(
        !r2.last_exit_was_clean,
        "前の起動の running の印が残っている"
    );
    assert!(Startup::on_close(&f.app).is_ok());
    let r3 = Startup::run(&f.app).unwrap();
    assert!(r3.last_exit_was_clean);
    // 規約の全文は同梱の包みから
    let t = cmd_startup::get_terms(&f.app);
    assert_eq!(t.version.as_deref(), Some("1"));
    assert!(t.text.unwrap().contains("利用規約"));
    cleanup(f);

    // 確かめるだけ
    let f = fx();
    Startup::run(&f.app).unwrap();
    assert_eq!(
        cmd_startup::verify_only(&f.app).unwrap(),
        AppState::VerifyOnly
    );
    assert_eq!(Startup::run(&f.app).unwrap().state, AppState::VerifyOnly);
    cleanup(f);

    // 引き継ぎ（state/successor の印）
    let f = fx();
    std::fs::write(f.app.paths.state_dir().join("successor"), b"").unwrap();
    assert_eq!(Startup::run(&f.app).unwrap().state, AppState::Successor);
    cleanup(f);

    // 最低限の版未満（同梱の包みの minimum_version は 0.1.0）
    let f = build("0.0.9", false);
    assert_eq!(
        Startup::run(&f.app).unwrap().state,
        AppState::BelowMinimumVersion
    );
    cleanup(f);
}

#[test]
fn second_instance_and_drop_emit_dropped_files() {
    let f = fx();
    let p = f.root.join("a.jpg");
    std::fs::write(&p, b"x").unwrap();
    let got = Startup::second_instance(
        &f.app,
        &[
            "--flag".into(),
            p.to_string_lossy().into_owned(),
            "/no/such".into(),
        ],
    );
    assert_eq!(got, vec![p.clone()]);
    OsBridgeOps::drop(&f.app, std::slice::from_ref(&p), Some("G-13"));
    let ev = f.sink.take();
    assert_eq!(ev.len(), 2);
    assert!(matches!(&ev[1], Ev::DroppedFiles { screen: Some(s), .. } if s == "G-13"));
    // 落とした物は範囲に入る（Guard::scope）
    assert!(Guard::scope(&f.app, &p).is_ok());
    assert_eq!(
        Guard::scope(&f.app, Path::new("/etc/passwd"))
            .unwrap_err()
            .number_text(),
        "INP-020"
    );
    assert_eq!(
        Guard::scope(&f.app, &f.root.join("a.jpg").join("..").join("b"))
            .unwrap_err()
            .number_text(),
        "INP-020"
    );
    cleanup(f);
}

#[test]
fn deep_link_path_must_be_under_downloads_or_watch_folder() {
    let f = fx();
    let watch = f.root.join("watch");
    std::fs::create_dir_all(&watch).unwrap();
    let inside = watch.join("page.wacz");
    std::fs::write(&inside, b"not a wacz").unwrap();
    assert_eq!(
        OsBridgeOps::check_import_path(&f.app, &f.root.join("elsewhere.wacz"))
            .unwrap_err()
            .number_text(),
        "INP-020"
    );
    f.app
        .settings
        .set(WATCH_FOLDER_KEY, json!(watch.to_string_lossy()))
        .unwrap();
    assert_eq!(
        OsBridgeOps::check_import_path(&f.app, &inside).unwrap(),
        inside
    );
    assert_eq!(
        OsBridgeOps::check_import_path(&f.app, &watch.join("..").join("x.wacz"))
            .unwrap_err()
            .number_text(),
        "INP-020"
    );
    // deep-link：外れたパスは INP-020、形の違う URL は INP-007
    let url = format!(
        "c2pa4cosplayer://import?path={}",
        f.root.join("x.wacz").display()
    );
    assert_eq!(
        OsBridgeOps::deep_link(&f.app, &url)
            .unwrap_err()
            .number_text(),
        "INP-020"
    );
    assert_eq!(
        OsBridgeOps::deep_link(&f.app, "c2pa4cosplayer://link?dev=AAAA&nonce=AAAA")
            .unwrap_err()
            .number_text(),
        "INP-007"
    );
    // 監視のフォルダー：記録の無い端末では取り込めない（AUT-002）が、見た物は2度拾わない
    assert!(OsBridgeOps::scan_watch_folder(&f.app).is_empty());
    assert!(OsBridgeOps::scan_watch_folder(&f.app).is_empty());
    cleanup(f);
}

#[test]
fn updater_offline_check_and_staged_flow() {
    let f = fx();
    let u = Updater::new(&f.app);
    assert_eq!(u.check().unwrap(), None, "オフラインでは確かめない");
    assert!(u.staged().is_none());
    // 控えた配布物（大きさと SHA-256 が合う）
    let dir = f.app.paths.cache_dir().join("update");
    std::fs::create_dir_all(&dir).unwrap();
    let content = b"new version bytes".to_vec();
    let path = dir.join("0.2.0-app.AppImage");
    std::fs::write(&path, &content).unwrap();
    let sha = core_common::hash::hex(&core_common::hash::sha256(&content));
    let sig = minisign::sign(
        &f.update_key,
        KEY_ID,
        &content,
        "timestamp:1 file:app.AppImage",
    );
    let staged = Staged {
        version: "0.2.0".into(),
        path: path.clone(),
        sha256: sha.clone(),
        signature: sig.clone(),
        verified: false,
    };
    Updater::check_size_and_hash(&staged, content.len() as u64).unwrap();
    let bad = Staged {
        sha256: "00".repeat(32),
        ..staged.clone()
    };
    // SHA-256 が合わなければ UPD-002（ファイルは捨てる）
    std::fs::write(&path, &content).unwrap();
    assert_eq!(
        Updater::check_size_and_hash(&bad, 0)
            .unwrap_err()
            .number_text(),
        "UPD-002"
    );
    assert!(!path.exists());
    std::fs::write(&path, &content).unwrap();
    let v = u.verify(&staged).unwrap();
    assert!(v.verified);
    assert_eq!(u.staged().unwrap().version, "0.2.0");
    // 版が今の版以下なら UPD-003
    let old = Staged {
        version: "0.1.0".into(),
        ..staged.clone()
    };
    assert_eq!(u.verify(&old).unwrap_err().number_text(), "UPD-003");
    // 入れ替えの時期：NextStart は印、次の起動で印を消して控えを返す
    assert!(u.apply_on(ApplyTrigger::Close).unwrap().is_some());
    assert!(!u.pending_marker().exists());
    u.apply_on(ApplyTrigger::NextStart).unwrap();
    assert!(u.pending_marker().exists());
    assert!(u.apply_pending().unwrap());
    assert!(!u.pending_marker().exists());
    // OS の終了：印を置くだけ
    Startup::on_os_exit(&f.app).unwrap();
    assert!(u.pending_marker().exists());
    u.clear_staged().unwrap();
    assert!(u.staged().is_none());
    assert!(!path.exists());
    // お知らせに「更新の準備」が出るのは控えがある間だけ
    assert!(!notices::notices(&f.app).iter().any(|n| n.kind == "update"));
    cleanup(f);
}

#[test]
fn import_update_file_checks_size_and_kit_layout() {
    let f = fx();
    let u = Updater::new(&f.app);
    let lone = f.root.join("app.AppImage");
    std::fs::write(&lone, b"x").unwrap();
    assert_eq!(
        u.import_update_file(&lone).unwrap_err().number_text(),
        "UPD-004"
    );
    // キットの形はあるが TUF が無い → 検証に通らない（適用しない）
    let kit = f.root.join("c2pa4cosplayer-kit");
    std::fs::create_dir_all(kit.join("dist").join("0.2.0").join("linux-x86_64")).unwrap();
    std::fs::create_dir_all(kit.join("reference").join("tuf")).unwrap();
    std::fs::write(kit.join("SHA256SUMS"), b"").unwrap();
    let art = kit
        .join("dist")
        .join("0.2.0")
        .join("linux-x86_64")
        .join("app.AppImage");
    std::fs::write(&art, b"bytes").unwrap();
    assert_eq!(Updater::kit_root_of(&art).unwrap(), kit);
    assert!(u.import_update_file(&art).is_err());
    // OS のコード署名の検証はこの環境では行えない（UPD-005）
    assert_eq!(
        crate::updater::NoCodeSignVerifier
            .verify(&art)
            .unwrap_err()
            .number_text(),
        "UPD-005"
    );
    cleanup(f);
}

#[test]
fn wipe_requires_confirm_word_and_removes_dirs() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    f.app
        .settings
        .set("device.identity.os_auth", json!(false))
        .unwrap();
    let n = settings::retention_notice(&f.app);
    assert_eq!(n.confirm_word, "消す");
    assert!(n.backup_recommended, "控えが無い");
    assert_eq!(
        settings::wipe_device(&f.app, "delete")
            .unwrap_err()
            .number_text(),
        "INP-021"
    );
    assert!(f.app.paths.data_dir().exists());
    let r = settings::wipe_device(&f.app, "消す").unwrap();
    assert!(r.keys_wiped);
    assert!(r.failed.is_empty(), "{:?}", r.failed);
    assert!(!f.app.paths.data_dir().exists());
    assert!(!f.app.paths.cache_dir().exists());
    assert!(!f.app.keystore.has_keys().unwrap());
    assert_eq!(Wipe::retention_notice(&f.app).filed_cases, 0);
    let _ = std::fs::remove_dir_all(&f.root);
}

#[test]
fn portable_kit_layout_from_cache_and_reference() {
    let f = fx();
    // 検証済みの配布物の写し（キャッシュ）
    let art = f.root.join("app.AppImage");
    std::fs::write(&art, b"binary").unwrap();
    crate::kit::PortableKit::keep_distributable(&f.app, "0.2.0", &art, "SIG").unwrap();
    let dest = f.root.join("usb");
    let r = settings::portable_kit(&f.app, &dest).unwrap();
    assert_eq!(r.root, dest.join("c2pa4cosplayer-kit"));
    assert!(r.root.join("README.txt").exists());
    assert_eq!(r.dist_files.len(), 2, "配布物と .sig");
    assert!(r
        .root
        .join("dist")
        .join("0.2.0")
        .join("linux-x86_64")
        .join("app.AppImage")
        .exists());
    assert!(r.reference_files > 0);
    assert!(r
        .root
        .join("reference")
        .join("reference")
        .join("1")
        .join("index.json")
        .exists());
    let sums = std::fs::read_to_string(&r.sums).unwrap();
    assert!(sums
        .lines()
        .any(|l| l.ends_with("dist/0.2.0/linux-x86_64/app.AppImage")));
    assert!(sums.lines().any(|l| l.ends_with("README.txt")));
    for l in sums.lines() {
        let (h, name) = l.split_once("  ").unwrap();
        let p = r.root.join(name);
        let actual = core_common::hash::hex(&core_common::hash::sha256_file(&p).unwrap());
        assert_eq!(h, actual, "{name}");
    }
    cleanup(f);
}

#[test]
fn notices_aggregate_and_mark_read() {
    // T-L2-03（知らせ）
    let f = fx();
    Startup::run(&f.app).unwrap();
    let all = notices::notices(&f.app);
    let n1 = all
        .iter()
        .find(|n| n.id == "ref:n1")
        .expect("同梱の包みのお知らせ");
    assert!(!n1.read);
    assert!(all.iter().any(|n| n.id == "vex:1"));
    notices::mark_read(&f.app, "ref:n1").unwrap();
    let all = notices::notices(&f.app);
    assert!(all.iter().find(|n| n.id == "ref:n1").unwrap().read);
    assert_eq!(notices::help("G-13"), "help.g_13");
    let fb = notices::compose_feedback(&f.app, "bug", "本文", true);
    assert!(fb.body.contains("app: 0.1.0"));
    assert!(fb.mailto.is_some());
    let long = notices::compose_feedback(&f.app, "bug", &"あ".repeat(3000), false);
    assert!(long.mailto.is_none(), "2,000 文字を超えれば写すだけ");
    assert_eq!(notices::about(&f.app).reference_version, 1);
    assert!(notices::terms_full(&f.app).unwrap().contains("利用規約"));
    assert!(
        notices::licenses(&f.app)
            .starts_with("c2pa4cosplayer\nCopyright © 2026 株式会社流山ソフトウェア開発"),
        "G-23 のライセンスの先頭は NOTICE（第11章 9）"
    );
    cleanup(f);
}

#[test]
fn backup_flow_destination_kit_and_create() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    let v = backup::backup_destinations(&f.app);
    assert!(v.configured.is_empty());
    assert!(!v.has_recovery_key);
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
    assert!(added.recovery_secret.is_some(), "初めての置き場で回復の鍵");
    assert!(backup::backup_destinations(&f.app).has_recovery_key);
    let kit = backup::emergency_kit(&f.app).unwrap();
    assert!(std::fs::read(&kit).unwrap().starts_with(b"%PDF"));
    assert!(!backup::check_passphrase(&f.app, "short").accepted);
    let core_backup::writer::BackupOutcome::Written { file } = backup::create_backup(
        &f.app,
        &added.dest.id,
        Some("correct horse battery staple 2026"),
    )
    .unwrap() else {
        panic!("the first backup is written");
    };
    assert!(file.path.exists());
    assert!(f.os.take().iter().any(|c| c == "notify:backup:backup.done"));
    assert!(
        backup::set_backup_schedule(&f.app, false),
        "自動の控えは切れない"
    );
    assert_eq!(
        backup::backup_destinations(&f.app).configured[0]
            .backups
            .len(),
        1
    );
    assert!(home::home_summary(&f.app).last_backup_at.is_some());
    cleanup(f);
}

/// core-backup の段1設計 決め41：取り込みはデータの門の書きの鍵を取るので、裏の処理（読みの鍵）が終わるまで待つ。
#[test]
fn restore_waits_for_jobs_holding_the_data_gate() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    let app = f.app.clone();
    let reader = f.app.data_gate.read().unwrap();
    let missing = f.root.join("none.nrsdbak");
    let h = std::thread::spawn(move || {
        backup::restore_backup(
            &app,
            &missing,
            &backup::SecretInput::Passphrase {
                value: "correct horse battery staple 2026".into(),
            },
            None,
            false,
        )
    });
    std::thread::sleep(std::time::Duration::from_millis(400));
    assert!(!h.is_finished(), "waits while a job holds the gate");
    drop(reader);
    assert!(
        h.join().unwrap().is_err(),
        "the missing file fails after the wait"
    );
    cleanup(f);
}

/// core-backup の段1設計 決め30：控えが止まれば知らせの一覧に理由つきで出る（初回の入力の前は出さない）。
#[test]
fn stale_backups_are_noticed_with_the_reason() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    let keys = |f: &Fx| -> Vec<String> {
        crate::notices::Notices::all(&f.app)
            .into_iter()
            .map(|n| n.key)
            .collect()
    };
    assert!(
        !keys(&f).contains(&"notice.backup_stale".to_string()),
        "no identity yet"
    );
    create_identity(&f);
    let n = crate::notices::Notices::all(&f.app)
        .into_iter()
        .find(|n| n.key == "notice.backup_stale")
        .expect("no destination is stale");
    assert_eq!(n.kind, "backup");
    assert_eq!(n.detail["reason"], json!("no_destination"));
    cleanup(f);
}

/// 第8章 5.2 の2：手の控えは書き出し・登録の途中なら終わるまで待つ。
#[test]
fn create_backup_waits_for_export_and_registration() {
    use std::sync::atomic::Ordering;
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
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
    f.app.registering.store(true, Ordering::SeqCst);
    let app = f.app.clone();
    let id = added.dest.id.clone();
    let h = std::thread::spawn(move || {
        backup::create_backup(&app, &id, Some("correct horse battery staple 2026"))
    });
    std::thread::sleep(std::time::Duration::from_millis(1500));
    assert!(!h.is_finished(), "waits while a registration runs");
    f.app.registering.store(false, Ordering::SeqCst);
    assert!(matches!(
        h.join().unwrap(),
        Ok(core_backup::writer::BackupOutcome::Written { .. })
    ));
    cleanup(f);
}

/// core-backup の段1設計 決め43：利用者の控えの処理は裏の控えを止めてその終わりを待ち、その間の裏の控えは飛ばす。
/// 待つ間も取り消せ（BAK-015）、裏の控えが終われば作る。
#[test]
fn user_backup_stops_background_backup() {
    use std::sync::atomic::Ordering;
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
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
    // 裏の控えが走っている形（走る印と、その時の裏の印）
    f.app.backup_bg_running.store(true, Ordering::SeqCst);
    let bg = f.app.backup_bg_cancel.lock().unwrap().clone();
    let app = f.app.clone();
    let id = added.dest.id.clone();
    let h = std::thread::spawn(move || {
        backup::create_backup(&app, &id, Some("correct horse battery staple 2026"))
    });
    // 合言葉を包む（scrypt）間は待つ。利用者の印が立ってから見る
    let t0 = std::time::Instant::now();
    while !f.app.backup_user_active.load(Ordering::SeqCst) {
        assert!(t0.elapsed() < std::time::Duration::from_secs(300));
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    std::thread::sleep(std::time::Duration::from_millis(1000));
    assert!(bg.is_requested(), "the background backup is asked to stop");
    assert!(!h.is_finished(), "waits for the background backup to end");
    // 利用者の処理の間、裏の控えは飛ばす（走る印を立て直さない）
    crate::jobs::BackgroundJobs::backup_due(&f.app).unwrap();
    assert!(f.app.backup_bg_running.load(Ordering::SeqCst));
    assert!(backups_in(&dest).is_empty());
    // 待つ間の取り消し
    backup::cancel_backup(&f.app);
    fixture("cancel_backup", &());
    assert_eq!(h.join().unwrap().unwrap_err().number_text(), "BAK-015");
    assert!(!f.app.backup_user_active.load(Ordering::SeqCst));
    assert!(f.sink.take().iter().any(|e| matches!(
        e,
        Ev::Progress { op, done: 1, total: 1, .. } if op == "backup"
    )));
    // 裏の控えが終われば作る
    f.app.backup_bg_running.store(false, Ordering::SeqCst);
    assert!(matches!(
        backup::create_backup(&f.app, &added.dest.id, None),
        Ok(core_backup::writer::BackupOutcome::Written { .. })
    ));
    assert_eq!(backups_in(&dest).len(), 1);
    cleanup(f);
}

/// core-backup の段1設計 決め28（第2章 7.4）：取り込みと新しい引き継ぎの開きは、何かに触れる前に OS の本人の確かめを
/// 通る。断られれば AUT-003 で何も始めない。設定で切れば求めない。
#[test]
fn restore_requires_os_verification() {
    use core_identity::osauth::AuthOutcome;
    use std::sync::atomic::Ordering;
    let f = fx();
    Startup::run(&f.app).unwrap();
    let bogus = f.root.join("backup-20261210-120000-1.nrsdbak");
    std::fs::write(&bogus, b"not a backup").unwrap();
    let secret = backup::SecretInput::Passphrase {
        value: "correct horse battery staple 2026".into(),
    };
    f.app
        .settings
        .set("device.identity.os_auth", json!(true))
        .unwrap();
    *f.os.verify_result.lock().unwrap() = Some(AuthOutcome::Denied);
    f.os.take();
    let e = backup::restore_backup(&f.app, &bogus, &secret, None, false).unwrap_err();
    assert_eq!(e.number_text(), "AUT-003");
    assert_eq!(f.os.take(), vec!["user_verify:restore".to_string()]);
    assert!(!f.app.backup_user_active.load(Ordering::SeqCst));
    let e = backup::open_successor_window(&f.app, None).unwrap_err();
    assert_eq!(e.number_text(), "AUT-003");
    // 求めて通れば先へ進む（壊れた控えなので確かめの後の誤り）
    *f.os.verify_result.lock().unwrap() = Some(AuthOutcome::Verified);
    let e = backup::restore_backup(&f.app, &bogus, &secret, None, false).unwrap_err();
    assert_ne!(e.number_text(), "AUT-003");
    // 設定で切れば求めない
    f.app
        .settings
        .set("device.identity.os_auth", json!(false))
        .unwrap();
    *f.os.verify_result.lock().unwrap() = Some(AuthOutcome::Denied);
    f.os.take();
    let e = backup::restore_backup(&f.app, &bogus, &secret, None, false).unwrap_err();
    assert_ne!(e.number_text(), "AUT-003");
    assert!(f.os.take().is_empty());
    cleanup(f);
}

/// core-backup の段1設計 決め41：取り込みの間は同期を止め、終われば（失敗・取り消しでも）始め直す。
#[test]
fn restore_stops_and_restarts_sync() {
    let f = build_with(BuildOpts {
        lookup: Some(std::sync::Arc::new(core_sync::lookup::MemoryLookup::new())),
        directory: Some(std::sync::Arc::new(
            core_sync::codephrase::MemoryDirectory::new(),
        )),
        device_name: Some("A".into()),
        ..Default::default()
    });
    Startup::run(&f.app).unwrap();
    f.app.arc().start_sync();
    let before = f.app.sync_node().expect("sync started");
    let bogus = f.root.join("backup-20261210-120000-1.nrsdbak");
    std::fs::write(&bogus, b"not a backup").unwrap();
    let e = backup::restore_backup(
        &f.app,
        &bogus,
        &backup::SecretInput::Passphrase {
            value: "correct horse battery staple 2026".into(),
        },
        None,
        false,
    )
    .unwrap_err();
    assert_ne!(e.number_text(), "AUT-003");
    let after = f.app.sync_node().expect("sync restarted after the restore");
    assert!(
        !std::sync::Arc::ptr_eq(&before, &after),
        "the node was stopped and a new one started"
    );
    cleanup(f);
}

/// core-backup の段2設計 12（実装の監査 BM21）：引き継ぎの窓は OS の知らせを出さない（窓の識別子は OS に登録されて
/// いない）。本人のアプリは出す。
#[test]
fn successor_window_sends_no_os_notifications() {
    let s = build_with(BuildOpts {
        successor: Some("t2".into()),
        ..Default::default()
    });
    s.app.os.notify("export", "export.done");
    assert!(s.os.take().is_empty());
    let f = fx();
    f.app.os.notify("export", "export.done");
    assert_eq!(f.os.take(), vec!["notify:export:export.done".to_string()]);
    cleanup(s);
    cleanup(f);
}

/// core-backup の段1設計 決め41（段2設計の実装の監査 BM22）：取り込みが門の書きの鍵を持つ間、控えの設定と鍵を書く
/// 短い命令は待たずに BAK-016 で断り、終われば通る。
#[test]
fn backup_key_commands_refuse_during_a_restore() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    let restoring = f.app.data_gate.write().unwrap();
    for e in [
        backup::unlock_backup_key(&f.app, "x").unwrap_err(),
        backup::recreate_recovery_key(&f.app, "x").unwrap_err(),
        backup::set_backup_options(&f.app, false).unwrap_err(),
        backup::remove_destination(&f.app, "none").unwrap_err(),
        backup::emergency_kit(&f.app).unwrap_err(),
    ] {
        assert_eq!(e.number_text(), "BAK-016");
    }
    drop(restoring);
    backup::set_backup_options(&f.app, false).unwrap();
    assert_ne!(
        backup::unlock_backup_key(&f.app, "x")
            .unwrap_err()
            .number_text(),
        "BAK-016"
    );
    cleanup(f);
}

fn backups_in(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().and_then(|x| x.to_str()) == Some(core_backup::EXT))
                .collect()
        })
        .unwrap_or_default()
}

/// core-backup の段1設計 決め31：前に開いた引き継ぎの一覧と消し方、窓の名の規則。
#[test]
fn successor_entries_are_listed_and_removed() {
    use crate::commands::backup::{successor_identifier, valid_successor_name};
    assert!(valid_successor_name("ab12-cd"));
    assert!(!valid_successor_name(""));
    assert!(!valid_successor_name("AB"));
    assert!(!valid_successor_name("../x"));
    assert!(!valid_successor_name(&"a".repeat(33)));
    let f = fx();
    Startup::run(&f.app).unwrap();
    let parent = f.app.paths.data_dir().parent().unwrap().to_path_buf();
    let dir = parent.join(successor_identifier("ab12"));
    std::fs::create_dir_all(dir.join("state")).unwrap();
    std::fs::write(
        dir.join("state/successor"),
        json!({"notice_code": "NRSD-X", "opened_at": "2026-12-10T00:00:00Z"}).to_string(),
    )
    .unwrap();
    let l = backup::list_successors(&f.app);
    assert_eq!(l.len(), 1);
    assert_eq!(l[0].name, "ab12");
    assert_eq!(l[0].notice_code.as_deref(), Some("NRSD-X"));
    fixture("list_successors", &l);
    // 窓を開く命令は殻を起動するので試験では呼ばない（戻りの形だけ）
    fixture("open_successor_window", &"ab12".to_string());
    assert_eq!(
        backup::remove_successor(&f.app, "../x")
            .unwrap_err()
            .number_text(),
        "INP-001"
    );
    backup::remove_successor(&f.app, "ab12").unwrap();
    fixture("remove_successor", &());
    assert!(!dir.exists());
    assert!(backup::list_successors(&f.app).is_empty());
    cleanup(f);
}

#[test]
fn cases_normalize_guidance_references_and_tsa() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    let hint = commands::cases::normalize_url(&f.app, "https://x.com/hanako/status/1?utm_source=a")
        .unwrap();
    assert_eq!(hint.platform.as_deref(), Some("x"));
    assert!(hint.ip_visible);
    assert_eq!(commands::cases::tsa_set(&f.app, false).len(), 1, "無料だけ");
    let refs = commands::cases::case_refs(&f.app).unwrap();
    assert_eq!(refs.platforms.len(), 1);
    assert_eq!(refs.tsa_free.len(), 1);
    assert!(
        refs.tsa_paid.is_empty(),
        "資格情報の無い有料の TSA は入らない"
    );
    let r = guidance::references(&f.app, Some("JP")).unwrap();
    assert_eq!(r.laws.len(), 1);
    // 「さらに備えるには」は laws.json の登録の行（手元の包みには無い。core-guidance の決め25）
    assert!(r.further_steps.iter().all(|l| l.area == "registration"));
    let o = guidance::guidance_options(&f.app, None, None).unwrap();
    assert_eq!(o.standing_choices.len(), 3);
    assert!(o.venues.is_empty() && o.operator_steps.is_empty() && o.weak_match.is_none());
    assert!(commands::cases::list_cases(&f.app, true).is_empty());
    assert!(commands::cases::case_detail(&f.app, "no-such").is_err());
    assert_eq!(works::search_urls(&f.app).len(), 2);
    cleanup(f);
}

#[test]
fn settings_tsa_account_devices_and_link_qr() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    settings::set_tsa_account(
        &f.app,
        "digicert",
        "DigiCert",
        "https://tsa.example/tsr",
        "u",
        "p",
    )
    .unwrap();
    assert_eq!(settings::tsa_accounts(&f.app).len(), 1);
    assert_eq!(
        f.app
            .keystore
            .get_secret("tsa-digicert")
            .unwrap()
            .unwrap()
            .as_slice(),
        b"u:p"
    );
    assert!(commands::cases::tsa_set(&f.app, true)
        .iter()
        .any(|t| t.id == "digicert" && t.auth.is_some()));
    settings::remove_tsa_account(&f.app, "digicert").unwrap();
    assert!(settings::tsa_accounts(&f.app).is_empty());
    assert!(f.app.keystore.get_secret("tsa-digicert").unwrap().is_none());
    // 設定の一覧は既定を含む
    let all = settings::get_settings(&f.app);
    assert!(all
        .iter()
        .any(|s| s.key == "device.sync.use_relay" && s.is_default));
    assert_eq!(
        settings::set_setting(
            &f.app,
            "device.update.staged",
            settings::JsonValue(json!(1))
        )
        .unwrap_err()
        .number_text(),
        "INP-001"
    );
    // 端末のリンク（読む側。新しい端末の QR は `device_link_qr_refuses_with_identity`）
    assert!(settings::devices(&f.app).is_empty());
    assert_eq!(
        settings::link_device(&f.app, "1-apple-adviser")
            .unwrap_err()
            .number_text(),
        "SYN-005"
    );
    // 相手の QR も出せる
    let c = grants::contact_qr(&f.app).unwrap();
    assert!(c.url.starts_with("c2pa4cosplayer://contact?"));
    // 自分の承認書を自分で取り込むと「あなた宛てではない」
    let doc = grants::create_grant(
        &f.app,
        &grants::GrantInput {
            to: core_identity::grants::Counterparty {
                handle: "chie".into(),
                notice_code: "NRSD-00000-00000-00000-00000".into(),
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
        Some(&f.root.join("out")),
    )
    .unwrap();
    assert!(f
        .root
        .join("out")
        .join(format!("{}.nrsdgrant", doc.id))
        .exists());
    assert_eq!(grants::list_grants(&f.app).len(), 1);
    cleanup(f);
}

#[test]
fn editor_template_edit_undo_redo_and_fonts() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    let t = editor::templates_create(&f.app).unwrap();
    assert!(editor::templates_list(&f.app).iter().any(|x| x.id == t.id));
    let target = editor::EditTarget::Template { id: t.id };
    editor::open_edit(&f.app, &target).unwrap();
    let block = t.blocks[0].id.clone();
    editor::apply_edit(
        &f.app,
        &target,
        &core_work::EditOp::SetBlockScale {
            block: block.clone(),
            scale: 1.5,
        },
    )
    .unwrap();
    let h = editor::history(&f.app, &target);
    assert_eq!(h.len(), 1);
    assert!(editor::undo(&f.app, &target).unwrap().is_some());
    assert!(editor::redo(&f.app, &target).unwrap().is_some());
    let first = editor::history(&f.app, &target)[0].0.seq;
    assert!(editor::goto(&f.app, &target, core_common::num::U64(first)).unwrap());
    let saved = editor::save_template(&f.app, &t.id).unwrap();
    assert!(saved.version >= t.version);
    let dup = editor::templates_duplicate(&f.app, &t.id).unwrap();
    editor::templates_rename(&f.app, &dup.id, "写し").unwrap();
    let out = f.root.join("tpl");
    let file = editor::templates_export(&f.app, &dup.id, &out).unwrap();
    assert!(file.extension().is_some_and(|e| e == "nrsdtpl"));
    editor::templates_delete(&f.app, &dup.id).unwrap();
    assert!(matches!(
        editor::templates_import(&f.app, &file),
        core_work::templates::ImportTplResult::Imported(_)
    ));
    // 字の有無（同梱のフォント）
    assert!(editor::missing_glyphs(&f.app, "あいう abc", None, false).is_empty());
    assert_eq!(
        editor::import_font(&f.app, &f.root.join("no.ttf"))
            .unwrap_err()
            .number_text(),
        "STO-006"
    );
    cleanup(f);
}

#[test]
fn export_session_flow_with_models() {
    let f = build("0.1.0", true);
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    assert!(f.app.watermark.is_some(), "同梱のモデルと ONNX ランタイム");
    let photos_dir = f.root.join("photos");
    let p1 = photo_jpeg(&photos_dir, "a.jpg", 640, 480);
    let p2 = photo_jpeg(&photos_dir, "b.jpg", 480, 640);
    let probes = exporting::probe_photos(&f.app, &[p1.clone(), p2.clone(), p1.clone()]);
    assert_eq!(probes.len(), 2, "同じ写真は1度だけ");
    assert!(probes.iter().all(|p| p.ok && !p.blocked));
    let t = editor::templates_create(&f.app).unwrap();
    let s = exporting::create_session(
        &f.app,
        &exporting::CreateSessionInput {
            name: "撮影".into(),
            photos: vec![p1.clone(), p2.clone()],
            template_id: t.id,
            purpose: exporting::Purpose::Sns,
            shoot: Some("夏".into()),
            id_in_filename: true,
            presets: vec![],
            coholder: None,
            grant_id: None,
            dest: None,
        },
    )
    .unwrap();
    assert_eq!(s.photo_count, 2);
    assert_eq!(s.presets, vec![core_work::presets::PresetId::X]);
    assert_eq!(exporting::session_grid(&f.app, &s.id).photos.len(), 2);
    exporting::auto_place_all(&f.app, &s.id).unwrap();
    assert!(f
        .sink
        .take()
        .iter()
        .any(|e| matches!(e, Ev::SaveState { ok: true, .. })));
    let out = f.root.join("out");
    std::fs::create_dir_all(&out).unwrap();
    let pre = exporting::precheck(&f.app, &s.id, Some(&out)).unwrap();
    assert!(pre.can_start, "{:?}", pre.issues);
    exporting::start_export(&f.app, &s.id, &out).unwrap();
    // 裏のスレッドが終わるまで（動作中の印が消え、進みの知らせが来ている）
    let mut saw = false;
    let mut finished = false;
    for _ in 0..600 {
        if f.sink
            .take()
            .iter()
            .any(|e| matches!(e, Ev::Progress { op, .. } if op == "export"))
        {
            saw = true;
        }
        if !exporting::export_result(&f.app, &s.id).unwrap().running {
            finished = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    assert!(finished && saw, "書き出しが終わる");
    let r = exporting::export_result(&f.app, &s.id).unwrap();
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    assert_eq!(r.exported.len(), 2);
    assert_eq!(
        works::list_works(&f.app, &core_sign::works::Query::default()).len(),
        2
    );
    assert!(f.os.take().iter().any(|c| c == "notify:export:export.done"));
    // 出力を G-13 で確かめると自分のルート
    let w = f.app.works.works(&core_sign::works::Query::default());
    assert!(!r.output_dirs.is_empty());
    let out_file = PathBuf::from(&w[0].data.output.locations[0]).join(&w[0].data.output.file_name);
    assert!(out_file.is_file(), "{}", out_file.display());
    let insp = works::inspect_image(&f.app, &out_file).unwrap();
    assert_eq!(
        insp.existing,
        core_sign::inspector::ExistingSignature::OwnRoot
    );
    assert!(insp.watermark_id.is_some());
    assert!(home::home_summary(&f.app).recent_works.len() == 2);
    assert_eq!(
        home::home_summary(&f.app).pending_timestamps,
        2,
        "オフラインは時刻証明の待ち"
    );
    cleanup(f);
}

#[test]
fn os_bridge_open_url_and_pick() {
    let f = fx();
    assert_eq!(
        os::open_url(&f.app, "file:///etc/passwd")
            .unwrap_err()
            .number_text(),
        "INP-007"
    );
    os::open_url(&f.app, "https://x.com/aya").unwrap();
    assert_eq!(f.os.take(), vec!["open_url:https://x.com/aya".to_string()]);
    *f.os.pick_folder_result.lock().unwrap() = Some(f.root.clone());
    assert_eq!(os::pick_folder(&f.app), Some(f.root.clone()));
    assert!(Guard::scope(&f.app, &f.root.join("x")).is_ok());
    // 裏の処理（オフライン・記録なし）は落ちない
    crate::jobs::BackgroundJobs::cleanup_after_crash(&f.app);
    crate::jobs::BackgroundJobs::pending_timestamps(&f.app).unwrap();
    crate::jobs::BackgroundJobs::alarms(&f.app);
    crate::jobs::BackgroundJobs::device_sync(&f.app);
    assert!(!f.sink.take().iter().any(|e| matches!(
        e,
        Ev::PeerEvent {
            peer: PeerEventKind::Synced,
            ..
        }
    )));
    cleanup(f);
}

/// Flatpak の版は自己更新を切る（第9章 2.1。P-9 で足した `self_update`）。更新の確かめを呼ばず UpdateReady を出さない。
#[test]
fn self_update_off_skips_the_update_check() {
    let f = build_opts("0.0.9", false, false);
    assert!(!f.app.self_update);
    Startup::run(&f.app).unwrap();
    f.sink.take();
    crate::jobs::BackgroundJobs::ref_and_update(&f.app).ok();
    assert!(
        !f.sink
            .take()
            .iter()
            .any(|e| matches!(e, Ev::UpdateReady { .. })),
        "自己更新が切れていれば UpdateReady は出ない"
    );
    let on = build("0.0.9", false);
    assert!(on.app.self_update);
    cleanup(on);
    cleanup(f);
}

/// INP-022・第1章 10.5：書き出しは同じ種類で1つ。動作中の印が立っていればもう1つは断る。
#[test]
fn start_export_refuses_second_run_of_same_kind() {
    let f = fx();
    create_identity(&f);
    f.app
        .export_running
        .store(true, std::sync::atomic::Ordering::Release);
    let out = f.root.join("out");
    let e = exporting::start_export(&f.app, &uuid::Uuid::now_v7(), &out)
        .err()
        .unwrap();
    assert_eq!(e.number_text(), "INP-022");
    cleanup(f);
}

/// 期限のお知らせの番号は事件と期限の番号と知らせの種類（別の事件の同じ規則の知らせが重ならない。
/// core-guidance の段1設計 CG4・決め18）。
#[test]
fn deadline_notice_ids_carry_the_case_and_the_deadline_key() {
    use crate::notices::Notices;
    use core_guidance::deadlines::{Alarm, AlarmKind, DeadlineDue, Trigger};
    let due = |case: &str| DeadlineDue {
        case_id: case.into(),
        key: "D1-3-jp_platform_7d".into(),
        id: "jp_platform_7d".into(),
        due: time::macros::date!(2026 - 10 - 12),
        trigger: Trigger::Filed,
        country: "JP".into(),
        days: 7,
        unit: "calendar".into(),
        basis: "b".into(),
        text: core_ref::bundle::Text3 {
            ja: "7".into(),
            zh: "7".into(),
            en: "7".into(),
        },
    };
    let a = |case: &str, kind| Alarm {
        deadline: due(case),
        kind,
        on: time::macros::date!(2026 - 10 - 09),
    };
    assert_eq!(
        Notices::alarm_id(&a("C1", AlarmKind::ThreeDaysBefore)),
        "deadline:C1:D1-3-jp_platform_7d:3days"
    );
    assert_ne!(
        Notices::alarm_id(&a("C1", AlarmKind::Today)),
        Notices::alarm_id(&a("C2", AlarmKind::Today))
    );
}

fn grant_input() -> grants::GrantInput {
    grants::GrantInput {
        to: core_identity::grants::Counterparty {
            handle: "chie".into(),
            notice_code: "NRSD-00000-00000-00000-00000".into(),
        },
        scope: core_identity::grants::Scope {
            all: true,
            shoots: vec![],
            period: None,
        },
        term: None,
        text: "使ってよい".into(),
        renews: None,
    }
}

/// 台帳 AUT-016（段1設計 決め35）：polkit が使えず PAM が要る時は、印が無ければ AUT-016。誤ったパスワードは AUT-003。
/// 正しいパスワードの後のやり直しは通り、印は1回で消える。
#[test]
fn os_password_path_retries_the_guarded_command() {
    use core_identity::osauth::AuthOutcome;
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    f.app
        .settings
        .set("device.identity.os_auth", json!(true))
        .unwrap();
    *f.os.verify_result.lock().unwrap() = Some(AuthOutcome::NeedsPassword);
    let out = f.root.join("out");
    let code = |f: &Fx| {
        grants::create_grant(&f.app, &grant_input(), Some(&out))
            .err()
            .map(|e| e.number_text())
    };
    assert_eq!(code(&f).as_deref(), Some("AUT-016"));
    assert_eq!(
        settings::verify_os_password(&f.app, "wrong")
            .unwrap_err()
            .number_text(),
        "AUT-003"
    );
    assert_eq!(code(&f).as_deref(), Some("AUT-016"), "誤りでは印を置かない");
    settings::verify_os_password(&f.app, "correct").unwrap();
    fixture("verify_os_password", &());
    assert_eq!(code(&f), None, "やり直しは通る");
    assert_eq!(code(&f).as_deref(), Some("AUT-016"), "印は1回で消える");
    assert!(f.os.take().contains(&"verify_password".to_string()));
    cleanup(f);
}

/// 第2章 7.4 の直前（段1設計 決め35）：断られたら各命令が AUT-003 で、確かめの名が残る。
#[test]
fn os_verify_guards_the_spec_commands() {
    use core_identity::osauth::AuthOutcome;
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    let out = f.root.join("out");
    // 2人目の署名を断る試しに、通る時に1通作る
    let doc = grants::create_grant(&f.app, &grant_input(), Some(&out)).unwrap();
    f.app
        .settings
        .set("device.identity.os_auth", json!(true))
        .unwrap();
    *f.os.verify_result.lock().unwrap() = Some(AuthOutcome::Denied);
    f.os.take();
    let aut3 = |r: Result<(), core_common::error::Event>| {
        assert_eq!(r.unwrap_err().number_text(), "AUT-003");
    };
    aut3(exporting::start_export(&f.app, &uuid::Uuid::now_v7(), &out));
    aut3(grants::create_grant(&f.app, &grant_input(), Some(&out)).map(|_| ()));
    aut3(grants::create_revoke(&f.app, &doc.id, "", Some(&out)).map(|_| ()));
    aut3(
        grants::co_rights_draft(
            &f.app,
            &doc.issuer,
            core_identity::grants::Scope {
                all: true,
                shoots: vec![],
                period: None,
            },
            None,
            "半分ずつ",
            Some(&out),
        )
        .map(|_| ()),
    );
    aut3(grants::co_rights_countersign(&f.app, &doc, Some(&out)).map(|_| ()));
    aut3(grants::confirm_contact(&f.app, &uuid::Uuid::now_v7()));
    aut3(settings::link_device(&f.app, "1-apple-adviser").map(|_| ()));
    aut3(settings::wipe_device(&f.app, "消す").map(|_| ()));
    assert_eq!(
        f.os.take(),
        ["export", "document", "document", "document", "document", "contact", "link", "wipe"]
            .iter()
            .map(|n| format!("user_verify:{n}"))
            .collect::<Vec<_>>()
    );
    assert!(f.app.paths.data_dir().exists(), "断られた消去は消さない");
    cleanup(f);
}

/// 段1設計 決め35（監査 OA4）：確かめを入から切にする時は確かめる。切から入は求めない。
#[test]
fn turning_os_auth_off_needs_verification() {
    use core_identity::osauth::AuthOutcome;
    let f = fx();
    Startup::run(&f.app).unwrap();
    let key = "device.identity.os_auth";
    f.app.settings.set(key, json!(true)).unwrap();
    *f.os.verify_result.lock().unwrap() = Some(AuthOutcome::Denied);
    f.os.take();
    let set = |v: bool| settings::set_setting(&f.app, key, settings::JsonValue(json!(v)));
    assert_eq!(set(false).unwrap_err().number_text(), "AUT-003");
    assert_eq!(f.app.settings.get(key), Some(json!(true)));
    assert_eq!(f.os.take(), vec!["user_verify:settings".to_string()]);
    *f.os.verify_result.lock().unwrap() = Some(AuthOutcome::Verified);
    set(false).unwrap();
    assert_eq!(f.app.settings.get(key), Some(json!(false)));
    *f.os.verify_result.lock().unwrap() = Some(AuthOutcome::Denied);
    f.os.take();
    set(true).unwrap();
    assert!(f.os.take().is_empty(), "強める変更は求めない");
    cleanup(f);
}

/// 段1設計 決め33：帯の知らせの差し込みは名 → 値の表（文言の `{n}` 等の名で渡す）。
#[test]
fn notice_args_are_named() {
    let f = fx();
    f.app.events().notice(
        "notice.grant_renewals",
        None,
        vec![("n", core_common::error::Arg::Number(2))],
    );
    let ev = f
        .sink
        .take()
        .into_iter()
        .find(|e| matches!(e, Ev::Notice { key, .. } if key == "notice.grant_renewals"))
        .expect("帯の知らせ");
    let v = serde_json::to_value(&ev).unwrap();
    assert_eq!(v["args"], json!({"n": {"Number": 2}}));
    cleanup(f);
}

/// core-sync の段1設計 決め25（(49)）：新しい端末（身元が無い）は QR と合い言葉を出し、身元のある端末は断る。
#[test]
fn device_link_qr_refuses_with_identity() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    let (qr, phrase) = settings::device_link_qr(&f.app).unwrap();
    assert!(qr.url.starts_with("c2pa4cosplayer://link?"));
    assert!(qr.svg.contains("<svg"));
    assert_eq!(phrase.split('-').count(), 3);
    create_identity(&f);
    assert_eq!(
        settings::device_link_qr(&f.app).unwrap_err().number_text(),
        "SYN-008"
    );
    cleanup(f);
}

/// 段1設計 決め31：初めて時刻証明を得た日で個人のルートを延ばす（変更の履歴は `epoch`）。
#[test]
fn first_timestamp_extends_the_root() {
    let tsa = core_sign::testing::fake_tsa();
    let f = build_with(BuildOpts {
        online: true,
        tsa: Some(vec![tsa.credential(1)]),
        ..Default::default()
    });
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    let first = |f: &Fx| {
        f.app
            .identity
            .epoch_info()
            .and_then(|e| e.first_timestamp_date)
    };
    assert_eq!(first(&f), None, "作った時は延ばす前");
    let root_before = f.app.identity.current().unwrap().root_cert;
    let set = commands::cases::tsa_set(&f.app, false);
    f.app
        .timestamps
        .timestamp(&f.app.http, b"first", &set)
        .unwrap();
    assert!(first(&f).is_some(), "初めての時刻証明の日");
    let now = f.app.identity.current().unwrap();
    assert_ne!(now.root_cert, root_before, "延ばした証明書");
    assert_eq!(
        core_store::jws::root_fingerprint(&now.root_cert).unwrap(),
        core_store::jws::root_fingerprint(&root_before).unwrap(),
        "同じ鍵"
    );
    let hist = commands::identity_status::identity_history(&f.app).unwrap();
    assert_eq!(hist.last().unwrap().change.field, "epoch");
    cleanup(f);
}

/// 段1設計 決め32：`known_roots` は承認書の発行者の個人のルートの指紋（16進）。
#[test]
fn known_roots_are_fingerprints() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    grants::create_grant(&f.app, &grant_input(), Some(&f.root.join("out"))).unwrap();
    let mine = core_common::hash::hex(
        &core_store::jws::root_fingerprint(&f.app.identity.current().unwrap().root_cert).unwrap(),
    );
    assert_eq!(f.app.known_roots(), vec![mine.clone()]);
    assert_eq!(mine.len(), 64);
    cleanup(f);
}
