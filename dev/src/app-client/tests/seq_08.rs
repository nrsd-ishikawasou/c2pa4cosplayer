// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! L1 S-08 控え（T-L1-08）：作って読み直し、差分、戻して連鎖の検証が通る、壊した控え、回復の鍵の QR、違うルートの控え、引き継ぎとして開く。

use app_client::commands::{backup, editor, startup as st};
use app_client::startup::Startup;
use app_client::testing::*;
use app_client::AppState;
use core_backup::destinations::DestKind;
use core_backup::reader::MergePolicy;

const PASS: &str = "correct horse battery staple 2026";

fn first_backup(f: &Fx) -> (String, core_backup::writer::BackupFile, String) {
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
    let file = backup::create_backup(&f.app, &added.dest.id, Some(PASS)).unwrap();
    (added.dest.id, file, secret)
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
    let diff = backup::create_backup(&f.app, &dest_id, Some(PASS)).unwrap();
    assert_ne!(diff.path, full.path);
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
    let r = backup::restore_backup(
        &g.app,
        &full.path,
        &backup::SecretInput::Passphrase { value: PASS.into() },
        Some(MergePolicy::Fresh),
    )
    .unwrap();
    fixture("restore_backup", &r);
    assert!(r.keys_imported);
    let r2 = backup::restore_backup(
        &g.app,
        &diff.path,
        &backup::SecretInput::Passphrase { value: PASS.into() },
        Some(MergePolicy::SameRoot),
    )
    .unwrap();
    assert!(r2.rows_rejected.is_empty(), "{:?}", r2.rows_rejected);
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
    )
    .unwrap_err();
    assert_eq!(e.category, core_common::error::Category::BAK);
    cleanup(g);
    // 違うルート（別の人）の記録がある端末に戻すと選択を求める
    let h = fx();
    Startup::run(&h.app).unwrap();
    create_identity(&h);
    let e = backup::restore_backup(
        &h.app,
        &full.path,
        &backup::SecretInput::Passphrase { value: PASS.into() },
        None,
    )
    .unwrap_err();
    assert_eq!(e.category, core_common::error::Category::BAK);
    cleanup(h);
    // 引き継ぎとして開く（回復の鍵。読み取り専用）
    let s = fx();
    Startup::run(&s.app).unwrap();
    let rep = backup::open_as_successor(&s.app, &full.path, &secret).unwrap();
    fixture("open_as_successor", &rep);
    assert_eq!(s.app.state(), AppState::Successor);
    assert!(app_client::guard::Guard::check_state("start_export", AppState::Successor).is_err());
    cleanup(s);
    assert_clean(&f);
    cleanup(f);
}
