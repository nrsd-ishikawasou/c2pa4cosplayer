// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! L1 S-12 設定・消去・持ち出しキット・指摘（T-L1-12）：端末に依らない設定、TSA の資格、持ち出しキットの SHA256SUMS、ファイルからの取り込み、
//! 指摘の文面、このアプリについて、消去の確認の語と残る物。

use app_client::commands::{notices, os, settings, startup as st};
use app_client::startup::Startup;
use app_client::testing::*;

#[test]
fn s12a_c_settings_kit_and_imports() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    st::record_consent(&f.app, "1", true).unwrap();
    let all = settings::get_settings(&f.app);
    fixture("get_settings", &all);
    settings::set_setting(
        &f.app,
        "rights.countries",
        settings::JsonValue(serde_json::json!(["JP", "US"])),
    )
    .unwrap();
    fixture("set_setting", &());
    assert!(settings::get_settings(&f.app)
        .iter()
        .any(|s| s.key == "rights.countries" && !s.is_default));
    settings::open_log_dir(&f.app).unwrap();
    fixture("open_log_dir", &());
    settings::set_tsa_account(
        &f.app,
        "digicert",
        "DigiCert",
        "https://tsa.example/tsr",
        "u",
        "p",
    )
    .unwrap();
    fixture("set_tsa_account", &());
    assert_eq!(settings::tsa_accounts(&f.app).len(), 1);
    settings::remove_tsa_account(&f.app, "digicert").unwrap();
    fixture("remove_tsa_account", &());
    let c = settings::consent(&f.app, true).unwrap();
    fixture("consent", &c);
    // 持ち出しキット（検証済みの配布物の写しがある時）
    let art = f.root.join("app.AppImage");
    std::fs::write(&art, b"binary").unwrap();
    app_client::kit::PortableKit::keep_distributable(&f.app, "0.2.0", &art, "SIG", None).unwrap();
    let kit = settings::portable_kit(&f.app, &f.root.join("usb")).unwrap();
    fixture("portable_kit", &kit);
    assert!(kit.sums.exists());
    // ファイルからの取り込み：参照情報の包み（自分の包みの書き出しは同じ版 → 取り込みは「既に最新」）
    let zip = f.app.fetcher.read().unwrap().export_bundle().unwrap();
    let zip_path = f.root.join("bundle.zip");
    std::fs::write(&zip_path, &zip).unwrap();
    let v = settings::import_reference_file(&f.app, &zip_path);
    fixture("import_reference_file", &v.clone().unwrap_or(0));
    // 更新のファイル：キットの形でなければ UPD-004
    let e = settings::import_update_file(&f.app, &art).unwrap_err();
    assert_eq!(e.number_text(), "UPD-004");
    fixture(
        "import_update_file",
        &serde_json::json!({"error": {"number": "UPD-004", "args": []}}),
    );
    let n = settings::retention_notice(&f.app);
    fixture("retention_notice", &n);
    assert_clean(&f);
    cleanup(f);
}

#[test]
fn s12d_notices_help_feedback_about() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    let ns = notices::notices(&f.app);
    assert!(ns.iter().any(|n| n.id == "ref:n1"));
    notices::mark_read(&f.app, "ref:n1").unwrap();
    fixture("mark_read", &());
    let h = notices::help("G-13");
    fixture("help", &h);
    let fb = notices::compose_feedback(&f.app, "bug", "本文", true);
    fixture("compose_feedback", &fb);
    assert!(fb.body.contains("app: 0.1.0"));
    notices::open_mailto(&f.app, "a@b.test", "件名", "本文").unwrap();
    fixture("open_mailto", &());
    let cr = notices::crash_reports();
    fixture("crash_reports", &cr);
    let sent = notices::send_crash_report(&f.app, "no-such", false);
    fixture("send_crash_report", &sent.clone().unwrap_or(None));
    let about = notices::about(&f.app);
    fixture("about", &about);
    let lic = notices::licenses(&f.app);
    fixture("licenses", &lic);
    assert!(lic.starts_with("c2pa4cosplayer"));
    let terms = notices::terms_full(&f.app);
    fixture("terms_full", &terms);
    // OS の接点
    os::open_url(&f.app, "https://example.test/").unwrap();
    fixture("open_url", &());
    let picked = os::pick_files(&f.app, &["jpg"]);
    fixture("pick_files", &picked);
    let folder = os::pick_folder(&f.app);
    fixture("pick_folder", &folder);
    os::dropped(&f.app, vec![f.root.join("x.jpg")], Some("G-13".into()));
    fixture("dropped", &());
    st::webview_info(&f.app, "UA".into(), "ja".into(), "ja".into());
    fixture("webview_info", &());
    assert_clean(&f);
    cleanup(f);
}

/// S-12b：この端末の記録を消す（確認の語、鍵と場所、次の起動は初回）。
#[test]
fn s12b_wipe_device() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    f.app
        .settings
        .set("device.identity.os_auth", serde_json::json!(false))
        .unwrap();
    assert_eq!(
        settings::wipe_device(&f.app, "delete")
            .unwrap_err()
            .number_text(),
        "INP-021"
    );
    let r = settings::wipe_device(&f.app, "消す").unwrap();
    fixture("wipe_device", &r);
    assert!(r.keys_wiped && r.failed.is_empty(), "{:?}", r.failed);
    assert!(!f.app.paths.data_dir().exists());
    let _ = std::fs::remove_dir_all(&f.root);
}
