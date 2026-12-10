// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! L1 S-02 初回（T-L1-02）：規約と同意、署名の情報の入力の確かめ、身元と告知コード、控えの置き場と緊急キット、不同意の道。

use app_client::commands::{backup, identity, startup as st};
use app_client::startup::Startup;
use app_client::testing::*;
use app_client::AppState;
use core_identity::validator::{IdentityInput as IdInput, Role as IdRole};

fn input(handle: &str, account: &str) -> IdInput {
    IdInput {
        handle: handle.into(),
        role: Some(IdRole::Cosplayer),
        accounts: vec![account.into()],
    }
}

#[test]
fn s02_first_run_from_terms_to_backup() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    // G-02 規約と同意
    let t = st::get_terms(&f.app);
    assert!(t.text.as_deref().unwrap_or("").contains("利用規約"));
    assert_eq!(
        st::record_consent(&f.app, "1", true).unwrap(),
        AppState::BeforeFirstRun,
        "身元が無い間は初回の前"
    );
    // G-03 入力の確かめ（正常・誤り）
    let ok = identity::validate_identity_input(&f.app, &input("あや", "https://x.com/aya"));
    fixture("validate_identity_input", &ok);
    assert!(ok.ok, "{:?}", ok.errors);
    let bad = identity::validate_identity_input(&f.app, &input("", "not a url"));
    assert!(!bad.ok);
    identity::identity_draft_save(&f.app, &input("あや", "https://x.com/aya")).unwrap();
    fixture("identity_draft_save", &());
    let d = identity::identity_draft_load(&f.app).unwrap();
    fixture("identity_draft_load", &d);
    assert_eq!(d.handle, "あや");
    let ks = identity::keystore_status(&f.app);
    fixture("keystore_status", &ks);
    let created = identity::create_identity(&f.app, &input("あや", "https://x.com/aya")).unwrap();
    fixture("create_identity", &created);
    assert!(created.notice_code.starts_with("NRSD-"));
    assert!(
        identity::identity_draft_load(&f.app).is_none(),
        "下書きは消える"
    );
    assert_eq!(f.app.state(), AppState::Normal, "同意済みなので通常");
    // G-04 告知
    let code = identity::notice_code(&f.app).unwrap();
    fixture("notice_code", &code);
    assert_eq!(code, created.notice_code);
    let texts = identity::notice_texts(
        &f.app,
        core_rights::rights_text::NoticeLevel::Short,
        "ja",
        Some("x"),
    )
    .unwrap();
    fixture("notice_texts", &texts);
    assert!(texts.text.contains(&code) || texts.text.contains("NRSD"));
    // G-05 控え
    let v = backup::backup_destinations(&f.app);
    assert!(v.configured.is_empty());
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
    fixture("add_destination", &added);
    assert!(added.recovery_secret.is_some());
    fixture("backup_destinations", &backup::backup_destinations(&f.app));
    let strength = backup::check_passphrase(&f.app, "correct horse battery staple 2026");
    fixture("check_passphrase", &strength);
    assert!(strength.accepted);
    backup::set_backup_options(&f.app, true).unwrap();
    fixture("set_backup_options", &());
    let kit = backup::emergency_kit(&f.app).unwrap();
    fixture("emergency_kit", &kit);
    assert!(std::fs::read(&kit).unwrap().starts_with(b"%PDF"));
    let out = backup::create_backup(
        &f.app,
        &added.dest.id,
        Some("correct horse battery staple 2026"),
    )
    .unwrap();
    fixture("create_backup", &out);
    let core_backup::writer::BackupOutcome::Written { file } = out else {
        panic!("the first backup is written");
    };
    assert!(file.path.exists());
    fixture(
        "set_backup_schedule",
        &backup::set_backup_schedule(&f.app, true),
    );
    let dest2 = f.root.join("usb2");
    std::fs::create_dir_all(&dest2).unwrap();
    let added2 = backup::add_destination(
        &f.app,
        core_backup::destinations::DestKind::Removable {
            label: "USB2".into(),
        },
        Some(&dest2),
    )
    .unwrap();
    backup::remove_destination(&f.app, &added2.dest.id).unwrap();
    fixture("remove_destination", &());
    assert_eq!(backup::backup_destinations(&f.app).configured.len(), 1);
    // 鍵保管の合言葉（記憶の鍵保管では強さの判定だけ）
    let st2 = identity::set_keystore_passphrase(&f.app, "correct horse battery staple 2026");
    fixture("set_keystore_passphrase", &st2.clone().ok());
    let un = identity::unlock_keystore(&f.app, "correct horse battery staple 2026");
    fixture("unlock_keystore", &un.clone().ok());
    assert_eq!(f.app.state(), AppState::Normal);
    assert_clean(&f);
    cleanup(f);
}

/// 不同意：参照情報を取らず、他（身元の作成・書き出しの入口）は動く（第12章 DD-12-3）。
#[test]
fn s02_decline_consent_keeps_everything_but_fetching() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    assert_eq!(
        st::record_consent(&f.app, "1", false).unwrap(),
        AppState::BeforeFirstRun
    );
    identity::create_identity(&f.app, &input("あや", "https://x.com/aya")).unwrap();
    assert_eq!(f.app.state(), AppState::NoConsent);
    assert!(app_client::guard::Guard::check_state("start_export", AppState::NoConsent).is_ok());
    assert!(!f.app.consent.is_consented(&f.app.ref_store));
    assert_clean(&f);
    cleanup(f);
}
