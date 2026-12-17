// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! L1 S-01 起動（T-L1-01。第17稿 6.2）：起動の直列と8状態、裏の待ち行列の順と前回不正終了の後始末、2つ目の起動・drop・deep-link、閉じる・OS の終了。
//! 本物の core を通し、殻は通らない。網・時計は手元。

use app_client::commands::startup as st;
use app_client::events::Event as Ev;
use app_client::jobs::BackgroundJobs;
use app_client::osbridge::OsBridgeOps;
use app_client::startup::Startup;
use app_client::testing::*;
use app_client::AppState;

/// S-01a：初回の前 → 署名の情報 → 同意なし → 通常。確かめるだけ、引き継ぎ、最低限の版未満。
#[test]
fn s01a_startup_serial_reaches_each_state() {
    let f = fx();
    let r = Startup::run(&f.app).unwrap();
    assert_eq!(r.state, AppState::BeforeFirstRun);
    assert!(r.last_exit_was_clean);
    let s = st::get_startup_state(&f.app);
    fixture("get_startup_state", &s);
    assert_eq!(s.state, AppState::BeforeFirstRun);
    assert!(!s.has_identity);
    st::set_language(&f.app, "en").unwrap();
    fixture("set_language", &());
    assert_eq!(st::get_startup_state(&f.app).lang, "en");
    st::set_language(&f.app, "ja").unwrap();
    let t = st::get_terms(&f.app);
    fixture("get_terms", &t);
    assert_eq!(t.version.as_deref(), Some("1"));
    create_identity(&f);
    assert_eq!(f.app.state(), AppState::NoConsent);
    let after = st::record_consent(&f.app, "1", true).unwrap();
    fixture("record_consent", &after);
    assert_eq!(after, AppState::Normal);
    // 2回目の起動：通常。閉じずに起動すると前回の印が残る
    let r2 = Startup::run(&f.app).unwrap();
    assert_eq!(r2.state, AppState::Normal);
    assert!(!r2.last_exit_was_clean);
    assert!(Startup::on_close(&f.app).is_ok());
    assert!(Startup::run(&f.app).unwrap().last_exit_was_clean);
    assert_clean(&f);
    cleanup(f);

    // 確かめるだけ（G-01 の入口）
    let f = fx();
    Startup::run(&f.app).unwrap();
    let v = st::verify_only(&f.app).unwrap();
    fixture("verify_only", &v);
    assert_eq!(v, AppState::VerifyOnly);
    assert_eq!(Startup::run(&f.app).unwrap().state, AppState::VerifyOnly);
    cleanup(f);

    // 引き継ぎ（state/successor の印）と最低限の版未満
    let f = fx();
    std::fs::write(f.app.paths.state_dir().join("successor"), b"").unwrap();
    assert_eq!(Startup::run(&f.app).unwrap().state, AppState::Successor);
    cleanup(f);
    let f = build("0.0.9", false);
    assert_eq!(
        Startup::run(&f.app).unwrap().state,
        AppState::BelowMinimumVersion
    );
    cleanup(f);
}

/// S-01b：画面を出した後の裏（1本の待ち行列）。前回が不正終了なら後始末が先に走り、積んだ処理が全部動く。
#[test]
fn s01b_background_queue_runs_in_order_after_unclean_exit() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    st::record_consent(&f.app, "1", true).unwrap();
    // 閉じずにもう1度起動 → 前回不正終了
    let r = Startup::run(&f.app).unwrap();
    assert!(!r.last_exit_was_clean);
    f.sink.take();
    let briefs = app_client::commands::home::recover_after_crash(&f.app);
    fixture("recover_after_crash", &briefs);
    BackgroundJobs::schedule_all(&f.app, r.last_exit_was_clean);
    // schedule_all は裏のスレッドも始めるので、ここで動かす数は揺れる。残らない事だけを見る（順は core-net の試験）
    let _ = f.app.scheduler.run_pending();
    for _ in 0..50 {
        if f.app.scheduler.pending_count() == 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert_eq!(f.app.scheduler.pending_count(), 0, "動かせる物は残らない");
    let notices = f.sink.take();
    assert!(
        notices
            .iter()
            .all(|e| !matches!(e, Ev::Notice { number: Some(n), .. } if n.ends_with("-000"))),
        "異常検出の番号は出ない {notices:?}"
    );
    assert_clean(&f);
    cleanup(f);
}

/// S-01c：2つ目の起動の引数と窓への drop は dropped_files に、deep-link は Downloads か監視のフォルダーの下だけ（INP-020）。
#[test]
fn s01c_second_instance_drop_and_deep_link() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    let p = photo_jpeg(&f.root.join(PHOTOS), "a.jpg", 64, 48);
    let got = Startup::second_instance(&f.app, &[p.to_string_lossy().to_string()]);
    assert_eq!(got, vec![p.clone()]);
    assert!(f
        .sink
        .take()
        .iter()
        .any(|e| matches!(e, Ev::DroppedFiles { paths, .. } if paths == &vec![p.clone()])));
    OsBridgeOps::drop(&f.app, std::slice::from_ref(&p), Some("G-13"));
    assert!(f
        .sink
        .take()
        .iter()
        .any(|e| matches!(e, Ev::DroppedFiles { screen: Some(s), .. } if s == "G-13")));
    let e = OsBridgeOps::deep_link(&f.app, "c2pa4cosplayer://import?path=/etc/passwd").unwrap_err();
    assert_eq!(e.number_text(), "INP-020");
    assert_clean(&f);
    cleanup(f);
}

/// S-01d：閉じる時は印を消し、控えた更新が無ければ偽。OS の終了は印を残す。
#[test]
fn s01d_close_and_os_exit() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    assert!(f.app.paths.state_dir().join("running").exists());
    assert!(!Startup::on_close(&f.app).unwrap(), "控えた更新は無い");
    assert!(!f.app.paths.state_dir().join("running").exists());
    Startup::run(&f.app).unwrap();
    Startup::on_os_exit(&f.app).unwrap();
    assert!(
        !f.app.paths.state_dir().join("running").exists(),
        "OS の終了でも印は消す"
    );
    assert!(
        !f.app.paths.state_dir().join("update-pending").exists(),
        "控えた更新が無ければ入れ替えの印は置かない"
    );
    cleanup(f);
}

/// T-L1-01 の「20年超」（段1設計 決め149、core-identity の段1設計 決め50。第2章 3.4、8）：個人のルートを作ってから
/// 19年は通常の状態で19年の知らせ、20年で状態が `Over20Years` になり20年の知らせ。倉の時計だけを進める。
#[test]
fn s01e_root_age_19_and_20_years() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    st::record_consent(&f.app, "1", true).unwrap();
    assert_eq!(Startup::run(&f.app).unwrap().state, AppState::Normal);
    let keys = |f: &Fx| -> Vec<String> {
        app_client::commands::notices::notices(&f.app)
            .into_iter()
            .map(|n| n.key)
            .collect()
    };
    // 19年と6日（暦の19年に閏日は高々5）
    f.app
        .identity
        .advance_clock_for_test(time::Duration::days(365 * 19 + 6));
    assert_eq!(Startup::run(&f.app).unwrap().state, AppState::Normal);
    let k19 = keys(&f);
    assert!(k19.iter().any(|k| k == "notice.root_19y"), "{k19:?}");
    f.app
        .identity
        .advance_clock_for_test(time::Duration::days(400));
    assert_eq!(Startup::run(&f.app).unwrap().state, AppState::Over20Years);
    let k20 = keys(&f);
    assert!(k20.iter().any(|k| k == "notice.root_20y"), "{k20:?}");
    cleanup(f);
}
