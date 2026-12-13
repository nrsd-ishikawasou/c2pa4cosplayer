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
        None,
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

/// 合言葉のファイルの鍵保管（Secret Service の無い Linux。第2章 7.5）：解除の前でも組み立てが通り、端末の番号は
/// 合言葉の前後と次の起動で同じで、控えに鍵のファイルも公開鍵のファイルも入らない（段1設計 決め73、core-identity の
/// 決め33〜36。P-14 の L4 で露見）。
#[test]
fn s02_file_keystore_first_run_restart_and_backup() {
    use core_backup::container::{open_identity, open_inner, Secret};
    use core_identity::keystore::KeystoreStatus;
    const PP: &str = "correct horse battery staple 2026";
    let f = build_with(BuildOpts {
        keystore: Some(app_client::KeystoreKind::File),
        ..Default::default()
    });
    let report = Startup::run(&f.app).unwrap();
    assert!(
        !report.keystore_locked,
        "ファイルがまだ無い初回は解除を求めない"
    );
    assert_eq!(identity::keystore_status(&f.app), KeystoreStatus::FileUnset);
    let first = f.app.keystore.device_id().unwrap();
    st::record_consent(&f.app, "1", true).unwrap();
    identity::set_keystore_passphrase(&f.app, PP).unwrap();
    let data = f.root.join("data");
    assert!(
        data.join("keystore/key.age").is_file(),
        "合言葉を決めた時に端末の鍵を書く"
    );
    assert_eq!(
        std::fs::read(data.join("keystore/device.pub"))
            .unwrap()
            .len(),
        32
    );
    assert!(!data.join("identity/key.age").exists());
    identity::create_identity(&f.app, &input("あや", "https://x.com/aya")).unwrap();
    assert_eq!(
        f.app.keystore.device_id().unwrap(),
        first,
        "合言葉の前と同じ端末の番号"
    );
    // 控え：鍵のファイルも公開鍵のファイルも入らない（第8章 2.1、第2章 7.1）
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
    let out = backup::create_backup(&f.app, &added.dest.id, Some(PP)).unwrap();
    let core_backup::writer::BackupOutcome::Written { file } = out else {
        panic!("the first backup is written");
    };
    let secret = open_identity(&file.path, &Secret::Passphrase(PP)).unwrap();
    let inner = open_inner(&file.path, &secret).unwrap();
    // zip 9 は名を ZipResult<Cow<str>> で返す（core-backup の段1設計 決め51 の ZB4）
    let names: Vec<String> = inner
        .file_names()
        .map(|n| n.unwrap().into_owned())
        .collect();
    assert!(
        names.iter().any(|n| n.starts_with("data/identity/")),
        "{names:?}"
    );
    assert!(
        !names
            .iter()
            .any(|n| n.contains("key.age") || n.contains("device.pub")),
        "{names:?}"
    );
    // 次の起動（同じ根の2つ目の App）：施錠のまま組み立てが通り、番号が同じで、合言葉を求める
    let g = build_with(BuildOpts {
        keystore: Some(app_client::KeystoreKind::File),
        root: Some(f.root.clone()),
        ..Default::default()
    });
    assert_eq!(
        identity::keystore_status(&g.app),
        KeystoreStatus::FileLocked
    );
    assert_eq!(g.app.keystore.device_id().unwrap(), first);
    let report = Startup::run(&g.app).unwrap();
    assert!(report.keystore_locked, "次の起動は合言葉を求める");
    identity::unlock_keystore(&g.app, PP).unwrap();
    assert_eq!(g.app.keystore.device_id().unwrap(), first);
    assert!(
        g.app
            .keystore
            .with_signing_key(|k| Ok(!k.is_empty()))
            .unwrap(),
        "解除の後に署名用の鍵を読める"
    );
    drop(g);
    // 公開鍵のファイルが無い施錠：組み立ては通り、設定は解除まで書けず、解除で番号とファイルが戻る
    std::fs::remove_file(data.join("keystore/device.pub")).unwrap();
    let h = build_with(BuildOpts {
        keystore: Some(app_client::KeystoreKind::File),
        root: Some(f.root.clone()),
        ..Default::default()
    });
    let e = h
        .app
        .settings
        .set("export.default_preset", serde_json::json!("instagram"))
        .unwrap_err();
    assert_eq!(e.number_text(), "AUT-004");
    identity::unlock_keystore(&h.app, PP).unwrap();
    assert_eq!(h.app.keystore.device_id().unwrap(), first);
    assert!(data.join("keystore/device.pub").is_file(), "解除で書き直る");
    h.app
        .settings
        .set("export.default_preset", serde_json::json!("instagram"))
        .unwrap();
    assert_clean(&f);
    drop(h);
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
