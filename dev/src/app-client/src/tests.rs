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
use crate::updater::{ApplyTrigger, Staged, Updater};
use crate::wipe::Wipe;
use crate::AppState;

use crate::testing::*;

// ---------------------------------------------------------------------------

/// 識別番号の出どころ（段1設計 決め132）：同じ種は同じ並び、乱数は毎回違う、並びに重なりが無い。
#[test]
fn seeded_work_ids_repeat_and_random_ones_differ() {
    let (a, b) = (
        crate::WorkIdSource::seeded(0x5EED),
        crate::WorkIdSource::seeded(0x5EED),
    );
    let xs: Vec<_> = (0..1000).map(|_| a.next()).collect();
    let ys: Vec<_> = (0..1000).map(|_| b.next()).collect();
    assert_eq!(xs, ys);
    let mut seen = std::collections::HashSet::new();
    assert!(xs.iter().all(|w| seen.insert(*w)), "種の並びに重なりが無い");
    assert_ne!(
        xs[0],
        crate::WorkIdSource::seeded(0x5EEE).next(),
        "違う種は違う番号"
    );
    let r = crate::WorkIdSource::Random;
    assert_ne!(r.next(), r.next(), "乱数は毎回違う");
}

/// portal で守る鍵のファイルは、導いた字で合言葉を求めずに開き、組み直しても同じ字で鍵を読む。違う字（portal の秘密が
/// 変わった）では解けず、OS の鍵保管に替わる（core-identity の段1設計 決め43）。OS の鍵保管に替わった app を組むと試験の
/// 組み立てが端末の番号を本物の鍵保管に聞くので、組み直しと替わりは app を組まずに `portal_keystore_in` で見る（鍵保管は
/// 作るだけで触らない）。
#[test]
fn portal_file_keystore_unlocks_without_a_passphrase() {
    use core_identity::keystore::KeystoreStatus;
    const TEST_ID: &str = "jp.nrsd.c2pa4cosplayer.test-portal";
    let f = build_with(BuildOpts {
        keystore: Some(crate::KeystoreKind::PortalFile),
        portal_passphrase: Some("derived-1".into()),
        ..Default::default()
    });
    assert_eq!(f.app.keystore.status(), KeystoreStatus::FileUnlocked);
    let data = f.app.paths.data_dir().to_path_buf();
    assert!(core_identity::keystore::portal_marker(&data).exists());
    f.app.keystore.set_secret("tsa-test", b"v").unwrap();
    drop(f);
    let again = crate::portal_keystore_in(TEST_ID, &data, Some("derived-1"));
    assert_eq!(again.status(), KeystoreStatus::FileUnlocked);
    assert_eq!(
        again
            .get_secret("tsa-test")
            .unwrap()
            .as_deref()
            .map(|v| v.as_slice()),
        Some(&b"v"[..])
    );
    let other = crate::portal_keystore_in(TEST_ID, &data, Some("derived-2"));
    assert_eq!(
        other.status(),
        KeystoreStatus::Os,
        "解けない時は OS の鍵保管"
    );
}

/// Flatpak の版の通知は通知の portal の `AddNotification` に id・題・本文を渡す（段1設計 決め142）。本物の portal は机に
/// 知らせを出すので、p2p の繋ぎの偽の portal に届いた物を見る。
#[cfg(target_os = "linux")]
#[test]
fn flatpak_notify_goes_to_the_portal() {
    use std::collections::HashMap;
    use std::os::unix::net::UnixStream;
    use std::sync::{Arc, Mutex};
    type Got = Arc<Mutex<Option<(String, HashMap<String, String>)>>>;
    struct FakeNotification {
        got: Got,
    }
    #[zbus::interface(name = "org.freedesktop.portal.Notification")]
    impl FakeNotification {
        fn add_notification(
            &self,
            id: String,
            notification: HashMap<String, zbus::zvariant::OwnedValue>,
        ) {
            let fields = notification
                .into_iter()
                .filter_map(|(k, v)| String::try_from(v).ok().map(|s| (k, s)))
                .collect();
            *self.got.lock().unwrap() = Some((id, fields));
        }
    }
    let got: Got = Arc::new(Mutex::new(None));
    let (a, b) = UnixStream::pair().unwrap();
    let fake = FakeNotification { got: got.clone() };
    let guid = zbus::Guid::generate();
    let server = std::thread::spawn(move || {
        zbus::blocking::connection::Builder::async_io_unix_stream(b)
            .server(guid)
            .unwrap()
            .p2p()
            .serve_at("/org/freedesktop/portal/desktop", fake)
            .unwrap()
            .build()
            .unwrap()
    });
    let client = zbus::blocking::connection::Builder::async_io_unix_stream(a)
        .p2p()
        .build()
        .unwrap();
    let _server = server.join().unwrap();
    OsBridgeOps::portal_notify(&client, "backup_done-1", "控えが終わりました", "本文").unwrap();
    let (id, fields) = got.lock().unwrap().clone().expect("portal に届く");
    assert_eq!(id, "backup_done-1");
    assert_eq!(
        fields.get("title").map(String::as_str),
        Some("控えが終わりました")
    );
    assert_eq!(fields.get("body").map(String::as_str), Some("本文"));
}

/// T-L2-01（命令の群 × 8状態。段1設計 決め165）：全部の命令 × 8状態で、命令の門が通す状態のそれぞれに、その命令の
/// 画面（群の画面。確かめる画面の命令は G-13・G-24 も）のどれかが開ける。起動の群（画面の前）と OS の群（どの画面からも
/// 呼ぶ）は除く。命令が通るのに画面が開かない組は、利用者がその機能に届かない（同意しない初回が G-03 で止まった）。
#[test]
fn every_allowed_command_has_a_screen_open_in_that_state() {
    use crate::guard::{group_of, Group, SCREEN_STATES, VERIFY_SCREEN};
    use AppState::*;
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generated/commands.json");
    let doc: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let names: Vec<String> = doc["commands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap().to_string())
        .collect();
    assert!(names.len() > 100, "{}", names.len());
    let opens = |screen: &str, state: AppState| {
        SCREEN_STATES
            .iter()
            .any(|(s, states)| *s == screen && states.contains(&state))
    };
    let mut misses = Vec::new();
    for name in &names {
        let g = group_of(name).unwrap();
        if matches!(g, Group::B280Startup | Group::B293Os) {
            continue;
        }
        let mut screens: Vec<&str> = g.screens().to_vec();
        if VERIFY_SCREEN.contains(&name.as_str()) {
            screens.extend(["G-13", "G-24"]);
        }
        for state in [
            BeforeFirstRun,
            VerifyOnly,
            NoConsent,
            Normal,
            Over20Years,
            BelowMinimumVersion,
            MigrationFailed,
            Successor,
        ] {
            if Guard::check_state(name, state).is_ok() && !screens.iter().any(|s| opens(s, state)) {
                misses.push(format!("{name} {state:?} {screens:?}"));
            }
        }
    }
    assert!(
        misses.is_empty(),
        "命令は通るのに画面が開かない：\n{}",
        misses.join("\n")
    );
}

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
    // 20年超は控えの作成・置き場・戻しを止めない（第2章 3.4。段1設計 決め165）
    assert!(Guard::check_state("create_backup", Over20Years).is_ok());
    assert!(Guard::check_state("add_destination", Over20Years).is_ok());
    assert!(Guard::check_state("restore_backup", Over20Years).is_ok());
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

/// P-14 の段1設計 決め14・16（2026-12-11）：監視は選んだ所とその下の `c2pa4cosplayer/`（拡張の置き場）を見る。届いた
/// 記録は帯の知らせと G-21 の行になり、受け渡しで同じ記録がもう一度届いても取り込み直さず1行のまま（段2設計 RY6）。
/// 既読で行は消える。受け口が断った時は番号つきの知らせ（第6章 2.2.2「利用者にファイルを選ばせる」）。
#[test]
fn captures_arrive_once_from_watch_and_deep_link() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    let dl = f.root.join("dl");
    let sub = dl.join(crate::osbridge::CAPTURE_DIR);
    std::fs::create_dir_all(&sub).unwrap();
    let wacz = sub.join("capture-20261010T010203-site.test.wacz");
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let st = std::process::Command::new("node")
        .arg(repo.join("extension/tests/make_fixture.mjs"))
        .arg(&wacz)
        .status()
        .expect("node（22 以上）が要る");
    assert!(st.success(), "make_fixture.mjs");
    f.app
        .settings
        .set(WATCH_FOLDER_KEY, json!(dl.to_string_lossy()))
        .unwrap();
    f.sink.take();
    // 選んだ所の1つ下（拡張の置き場）を拾う
    assert_eq!(OsBridgeOps::scan_watch_folder(&f.app), vec![wacz.clone()]);
    let ev = f.sink.take();
    assert!(
        ev.iter()
            .any(|e| matches!(e, Ev::Notice { key, .. } if key == "notice.capture_arrived")),
        "{ev:?}"
    );
    let caps = |f: &Fx| -> Vec<crate::notices::NoticeItem> {
        notices::notices(&f.app)
            .into_iter()
            .filter(|n| n.kind == "capture")
            .collect()
    };
    let got = caps(&f);
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0].detail["url"], "https://site.test/p?x=1");
    assert_eq!(got[0].detail["path"], json!(wacz.to_string_lossy()));
    // 同じ記録が受け渡しでも届く：取り込み直さず1行のまま
    let url = format!("c2pa4cosplayer://import?path={}", wacz.display());
    OsBridgeOps::deep_link(&f.app, &url).unwrap();
    assert_eq!(caps(&f).len(), 1);
    // 既読で行が消える
    notices::mark_read(&f.app, &got[0].id).unwrap();
    assert!(caps(&f).is_empty());
    // 受け口が断った時は番号つきの知らせ
    f.sink.take();
    let bad = format!(
        "c2pa4cosplayer://import?path={}",
        f.root.join("x.wacz").display()
    );
    assert_eq!(
        OsBridgeOps::deep_link(&f.app, &bad)
            .unwrap_err()
            .number_text(),
        "INP-020"
    );
    assert!(f.sink.take().iter().any(|e| matches!(
        e,
        Ev::Notice { key, number: Some(n), .. } if key == "notice.capture_failed" && n == "INP-020"
    )));
    cleanup(f);
}

/// P-14 の段1設計 決め22：Flatpak は `xdg-download/…` の許しを見せる時、砂箱の `user-dirs.dirs` にホストの道を
/// 絶対の道で書く（flatpak-context.c の `"%s=\"%s\"\n"`）。xdg-user-dirs の `$HOME` の形も、注の行も読める。
#[test]
fn user_dirs_reads_the_flatpak_line() {
    use crate::osbridge::user_dirs_download;
    let home = Path::new("/home/u");
    assert_eq!(
        user_dirs_download(home, "XDG_DOWNLOAD_DIR=\"/home/u/ダウンロード\"\n"),
        Some(PathBuf::from("/home/u/ダウンロード"))
    );
    assert_eq!(
        user_dirs_download(
            home,
            "# This file is written by xdg-user-dirs-update\nXDG_DESKTOP_DIR=\"$HOME/Desktop\"\nXDG_DOWNLOAD_DIR=\"$HOME/Downloads\"\n"
        ),
        Some(PathBuf::from("/home/u/Downloads"))
    );
    assert_eq!(
        user_dirs_download(home, "XDG_MUSIC_DIR=\"$HOME/Music\"\n"),
        None
    );
}

/// P-14 の段1設計 決め14・18：監視の場所の決め方と、起動の引数から deep link を分ける口。
#[test]
fn watch_dirs_and_deep_links_in_args() {
    use crate::osbridge::{watch_dirs, CAPTURE_DIR};
    let d = PathBuf::from("/w");
    let dl = PathBuf::from("/home/u/Downloads");
    assert_eq!(
        watch_dirs(Some(d.clone()), Some(dl.clone())),
        vec![d.clone(), d.join(CAPTURE_DIR)]
    );
    assert_eq!(
        watch_dirs(None, Some(dl.clone())),
        vec![dl.join(CAPTURE_DIR)]
    );
    assert!(watch_dirs(None, None).is_empty());
    let args = vec![
        "--flag".to_string(),
        "c2pa4cosplayer://import?path=%2Fa.wacz".into(),
        "/tmp/a.jpg".into(),
        "C2PA4COSPLAYER://link?x=1".into(),
    ];
    assert_eq!(
        Startup::deep_links_in(&args),
        vec![
            "c2pa4cosplayer://import?path=%2Fa.wacz".to_string(),
            "C2PA4COSPLAYER://link?x=1".to_string()
        ]
    );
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
    // 注記は運営者ツールの形（app-operator の release.rs の trusted_comment。版の照合は段1設計 決め137 (1)）
    let sig = minisign::sign(
        &f.update_key,
        KEY_ID,
        &content,
        "timestamp:1\tfile:app.AppImage\tversion:0.2.0",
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
    // 決め48（pending_update_marker_is_kept_until_cleared）：印は入れ替えの後まで残す
    assert!(u.pending());
    assert!(u.pending_marker().exists());
    u.clear_pending_marker();
    assert!(!u.pending_marker().exists());
    assert!(!u.pending());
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

/// 置いた物（確かめ済み）を作る手伝い：版 `version`、注記 `comment` の電子署名。
fn staged_update(f: &Fx, version: &str, comment: &str) -> Staged {
    let dir = f.app.paths.cache_dir().join("update");
    std::fs::create_dir_all(&dir).unwrap();
    let content = format!("bytes of {version}").into_bytes();
    let path = dir.join(format!("{version}-app.AppImage"));
    std::fs::write(&path, &content).unwrap();
    Staged {
        version: version.into(),
        path,
        sha256: core_common::hash::hex(&core_common::hash::sha256(&content)),
        signature: minisign::sign(&f.update_key, KEY_ID, &content, comment),
        verified: false,
    }
}

/// 決め137 (1)：版の照合（第9章 4.3）。電子署名の信頼された注記の `version:` が置いた物の版と違う・無い物は通さない。
#[test]
fn update_verify_requires_the_signed_version() {
    let f = fx();
    let u = Updater::new(&f.app);
    for bad in [
        "timestamp:1\tfile:app.AppImage\tversion:0.3.0",
        "timestamp:1\tfile:app.AppImage",
    ] {
        let s = staged_update(&f, "0.2.0", bad);
        assert_eq!(u.verify(&s).unwrap_err().number_text(), "UPD-003", "{bad}");
    }
    let s = staged_update(&f, "0.2.0", "timestamp:1\tfile:app.AppImage\tversion:0.2.0");
    assert!(u.verify(&s).unwrap().verified);
    cleanup(f);
}

/// 決め137 (6)：今の版と同じ版の置いた物（Windows の入れ替えの後に残る）は返さず、知らせも出さず、起動で片付ける。
#[test]
fn staged_ignores_a_not_newer_update() {
    let f = fx();
    let u = Updater::new(&f.app);
    let mut s = staged_update(&f, &f.app.app_version, "timestamp:1\tfile:app.AppImage");
    s.verified = true;
    f.app
        .settings
        .set(
            crate::keys::UPDATE_STAGED,
            serde_json::to_value(&s).unwrap(),
        )
        .unwrap();
    assert!(u.staged().is_none());
    assert!(!notices::notices(&f.app).iter().any(|n| n.kind == "update"));
    u.drop_stale_staged();
    assert!(!s.path.exists(), "古い配布物を消す");
    assert!(f
        .app
        .settings
        .get(crate::keys::UPDATE_STAGED)
        .is_none_or(|v| v.is_null()));
    cleanup(f);
}

/// 決め137 (2)：置いた物を読み直して SHA-256 を照らす。置いた後に変わった配布物は入れない。
#[test]
fn read_staged_rejects_a_changed_file() {
    let f = fx();
    let u = Updater::new(&f.app);
    let s = staged_update(&f, "0.2.0", "timestamp:1\tfile:app.AppImage\tversion:0.2.0");
    assert_eq!(u.read_staged(&s).unwrap(), b"bytes of 0.2.0".to_vec());
    std::fs::write(&s.path, b"changed").unwrap();
    assert_eq!(u.read_staged(&s).unwrap_err().number_text(), "UPD-003");
    cleanup(f);
}

/// 決め138：プレビュー版のアプリだけがプレビュー版の案内も見る（第9章 5.1）。
#[test]
fn manifest_paths_follow_the_preview_mark() {
    use crate::updater::{manifest_paths, MANIFEST_PATH, PREVIEW_MANIFEST_PATH};
    assert_eq!(manifest_paths("2026.12.1"), [MANIFEST_PATH]);
    assert_eq!(
        manifest_paths("2026.12.1-preview.3"),
        [PREVIEW_MANIFEST_PATH, MANIFEST_PATH]
    );
    assert_eq!(manifest_paths("2026.12.1-beta.1"), [MANIFEST_PATH]);
    assert_eq!(manifest_paths("not a version"), [MANIFEST_PATH]);
}

/// 決め138：検証に通った案内から版の最も高い物を取る（正式の版は同じ年.月.連番のプレビュー版より高い。SemVer）。
#[test]
fn newest_picks_the_highest_version() {
    use crate::updater::newest;
    let v = |s: &str| core_ref::update::Verified {
        url: url::Url::parse("https://example.invalid/a").unwrap(),
        signature: String::new(),
        version: semver::Version::parse(s).unwrap(),
        sha256: String::new(),
        length: 0,
        minimum_version: None,
        notes: String::new(),
    };
    let pick =
        |xs: &[&str]| newest(xs.iter().map(|s| v(s)).collect()).map(|x| x.version.to_string());
    assert_eq!(
        pick(&["2026.12.1-preview.4", "2026.12.1"]).as_deref(),
        Some("2026.12.1")
    );
    assert_eq!(
        pick(&["2026.12.1-preview.3", "2026.12.1-preview.4"]).as_deref(),
        Some("2026.12.1-preview.4")
    );
    assert_eq!(pick(&[]), None);
}

/// 決め137 (2)：入れ替えの案内を 127.0.0.1 で1度だけ渡す（版・URL・電子署名。tauri-plugin-updater の `Dynamic` の形）。
#[test]
fn install_manifest_answers_once() {
    let s = Staged {
        version: "0.2.0".into(),
        path: PathBuf::from("unused"),
        sha256: "00".repeat(32),
        signature: "c2ln".into(),
        verified: true,
    };
    let m = crate::updater::serve_install_manifest(&s).unwrap();
    assert_eq!(m.url.host_str(), Some("127.0.0.1"));
    let get = |url: &url::Url| -> std::io::Result<String> {
        use std::io::{Read, Write};
        let mut c = std::net::TcpStream::connect(("127.0.0.1", url.port().unwrap()))?;
        c.set_read_timeout(Some(std::time::Duration::from_secs(5)))?;
        write!(
            c,
            "GET {} HTTP/1.1\r\nHost: 127.0.0.1\r\nAccept: application/json\r\n\r\n",
            url.path()
        )?;
        let mut out = String::new();
        c.read_to_string(&mut out)?;
        Ok(out)
    };
    let r = get(&m.url).unwrap();
    assert!(r.starts_with("HTTP/1.1 200"), "{r}");
    let body = r.split("\r\n\r\n").nth(1).unwrap();
    let v: serde_json::Value = serde_json::from_str(body).unwrap();
    assert_eq!(v["version"], "0.2.0");
    assert_eq!(v["signature"], "c2ln");
    assert!(v["url"].as_str().unwrap().starts_with("http://127.0.0.1:"));
    // 2度目は答えない（答えた後は口を閉じる）
    assert!(get(&m.url).map(|r| r.is_empty()).unwrap_or(true));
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
    cleanup(f);
}

/// 決め139：持ち出しキットの往復（第9章 5）。送る側の更新の確かめと照らしで `kits/` に写し・案内・組が残り、
/// 手元の TUF の置き場に版 0.2.0 の更新（Linux の配布物と更新の案内）を置き、そこを取得先にする組み立ての選択を返す
/// （持ち出しキットの往復と、更新を入れ替えられない場所の試験）。
fn update_site() -> impl Fn() -> BuildOpts {
    let bytes = b"new version bytes".to_vec();
    let tuf_key = core_ref::testing::gen_key();
    let dir = core_ref::testing::tempdir();
    let mut o = core_ref::testing::Opts::v(2);
    o.files = fixture_files();
    o.release = vec![("app.AppImage".into(), bytes.clone(), "0.2.0".into(), None)];
    let repo = core_ref::testing::build_repo(&dir, &tuf_key, o);
    let base = core_ref::testing::serve(repo.dir.clone());
    let update_key = signing_key();
    let sig = minisign::sign(
        &update_key,
        KEY_ID,
        &bytes,
        "timestamp:1\tfile:app.AppImage\tversion:0.2.0",
    );
    std::fs::create_dir_all(repo.dir.join("dist")).unwrap();
    std::fs::write(repo.dir.join("dist").join("app.AppImage"), &bytes).unwrap();
    std::fs::create_dir_all(repo.dir.join("update")).unwrap();
    let manifest = json!({"version":"0.2.0","notes":"n","pub_date":"2026-12-14T00:00:00Z",
        "platforms":{"linux-x86_64":{"signature": sig, "url": format!("{base}dist/app.AppImage")}}});
    std::fs::write(
        repo.dir.join("update").join("latest.json"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
    let root = repo.root.clone();
    move || BuildOpts {
        online: true,
        sources: Some(vec![base.clone()]),
        trusted_root: Some(root.clone()),
        update_key: Some(update_key.clone()),
        ..Default::default()
    }
}

/// `portable_kit` の `dist/latest.json`・`dist/tuf/` で、受ける側がキットから更新を取り込める。コード署名の確かめは
/// 既定の検証器のまま：試験の実行物は署名が無いので、TUF の案内と更新の電子署名だけで確かめて通る（第9章 4.5。段1設計
/// 決め178）。
#[test]
fn portable_kit_round_trip_updates_from_the_kit() {
    let opts = update_site();
    // 送る側：更新を確かめて取り、照らしに通った写しでキットを書く
    let f = build_with(opts());
    Startup::run(&f.app).unwrap();
    let u = Updater::new(&f.app);
    let av = u.check_now().unwrap().expect("新しい版の案内");
    u.attempt(&av).unwrap();
    let kit = crate::kit::PortableKit::portable_kit(&f.app, &f.root.join("usb")).unwrap();
    let art = kit
        .root
        .join("dist")
        .join("0.2.0")
        .join("linux-x86_64")
        .join("app.AppImage");
    assert!(art.is_file(), "{:?}", kit.dist_files);
    // 受ける側：同じ倉庫から参照情報を取って同じ root を手元に持ち、キットの配布物を取り込む
    let g = build_with(opts());
    Startup::run(&g.app).unwrap();
    cmd_startup::record_consent(&g.app, "1", true).unwrap();
    assert!(matches!(
        g.app.fetcher.read().unwrap().refresh(),
        core_ref::Outcome::Updated(2)
    ));
    let staged = Updater::new(&g.app).import_update_file(&art).unwrap();
    assert_eq!(staged.version, "0.2.0");
    cleanup(g);
    cleanup(f);
}

/// macOS の読むだけの場所（ディスクイメージの中、App Translocation の場所）から起動した時は、更新を入れ替えられないので
/// 裏の更新の確かめをせず、移すよう示す（第9章 2.1。段1設計 決め144、台帳 UPD-011）。書ける場所の組み立てと比べる。
#[test]
fn read_only_install_turns_updates_off_and_tells_to_move() {
    let opts = update_site();
    let on = build_with(BuildOpts {
        self_update: true,
        ..opts()
    });
    Startup::run(&on.app).unwrap();
    crate::jobs::BackgroundJobs::ref_and_update(&on.app).ok();
    assert!(
        on.sink
            .take()
            .iter()
            .any(|e| matches!(e, Ev::UpdateReady { .. })),
        "書ける場所では裏で取る"
    );
    cleanup(on);
    let f = build_with(BuildOpts {
        self_update: true,
        install_read_only: true,
        ..opts()
    });
    Startup::run(&f.app).unwrap();
    assert!(f
        .sink
        .take()
        .iter()
        .any(|e| matches!(e, Ev::Notice { key, .. } if key == "notice.update_location")));
    crate::jobs::BackgroundJobs::ref_and_update(&f.app).ok();
    assert!(
        !f.sink
            .take()
            .iter()
            .any(|e| matches!(e, Ev::UpdateReady { .. })),
        "裏の更新の確かめをしない"
    );
    let u = Updater::new(&f.app);
    let file = f.root.join("app.AppImage");
    std::fs::write(&file, b"x").unwrap();
    assert_eq!(
        u.import_update_file(&file).unwrap_err().number_text(),
        "UPD-011"
    );
    // 置いた物（持ち出しキットを作る時の取得等）があっても、入れ替えに渡さず、起動の入れ替えもしない（印は残す）
    let av = u.check_now().unwrap().expect("新しい版の案内");
    u.attempt(&av).unwrap();
    assert!(u.staged().is_some());
    assert!(u.apply_on(ApplyTrigger::Close).unwrap().is_none());
    u.mark_pending().unwrap();
    assert!(!u.pending());
    assert!(u.pending_marker().exists());
    let items = notices::notices(&f.app);
    assert!(items.iter().any(|n| n.key == "notice.update_location"));
    assert!(!items.iter().any(|n| n.key == "notice.update_ready"));
    cleanup(f);
}

/// 決め144 (a)：実行物の道から .app を引く（`<名>.app/Contents/MacOS/<実行物>` の形だけ）。macOS でない OS は当てない。
#[test]
fn app_bundle_is_read_from_the_executable_path() {
    use crate::updater::{app_bundle, read_only_install};
    let p = Path::new("/Volumes/c2pa4cosplayer/c2pa4cosplayer.app/Contents/MacOS/c2pa4cosplayer");
    assert_eq!(
        app_bundle(p),
        Some(Path::new("/Volumes/c2pa4cosplayer/c2pa4cosplayer.app"))
    );
    assert_eq!(app_bundle(Path::new("/usr/bin/c2pa4cosplayer")), None);
    assert_eq!(
        app_bundle(Path::new("/a/x.app/Contents/Resources/c2pa4cosplayer")),
        None
    );
    assert_eq!(
        app_bundle(Path::new("/a/x/Contents/MacOS/c2pa4cosplayer")),
        None
    );
    if !cfg!(target_os = "macos") {
        assert!(!read_only_install(p));
    }
}

/// 決め141：アプリの鍵は更新の案内の形の platforms の名（macOS は Tauri の形の `darwin`。第9章 4.3 の表）。
#[test]
fn platform_key_matches_the_update_manifest_shape() {
    let shape: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schemas/nrsd.update_manifest.1.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let names = shape["properties"]["platforms"]["properties"]
        .as_object()
        .unwrap();
    for (os, arch) in [
        ("windows", "x86_64"),
        ("macos", "aarch64"),
        ("linux", "x86_64"),
    ] {
        let k = crate::platform_key(os, arch);
        assert!(names.contains_key(&k), "{k} が案内の形に無い");
    }
    // 読み替えない字（直す前の殻の作り方）は案内に無い
    assert!(!names.contains_key("macos-aarch64"));
}

/// 決め140 (2)：CHANGELOG.md の版の節から、利用者の言語の見出しと行（第9章 6.4）。
#[test]
fn changelog_changes_pick_the_version_and_language() {
    use crate::changelog::changes;
    let text = "# Changelog\n\n## [Unreleased]\n\n### Added / 追加 / 新增\n\n- 日本語：未\n\n\
## [2026.12.2] - 2026-12-20\n\n### Added / 追加 / 新增\n\n- 日本語：書き出しを速く\n- 中文：加快导出\n- English: Faster export\n\n\
### Changed / 変更 / 变更\n\n### Fixed / 修正 / 修复\n\n- 日本語：保存の誤り\n- English: Save error\n\n\
## [2026.12.1] - 2026-12-01\n\n### Added / 追加 / 新增\n\n- 日本語：前の版\n";
    let ja = changes(text, "2026.12.2", "ja");
    assert_eq!(ja.len(), 2, "行の無い見出しは出さない：{ja:?}");
    assert_eq!(ja[0].heading, "追加");
    assert_eq!(ja[0].items, ["書き出しを速く"]);
    assert_eq!(ja[1].heading, "修正");
    assert_eq!(ja[1].items, ["保存の誤り"]);
    let en = changes(text, "2026.12.2", "en");
    assert_eq!(en[0].heading, "Added");
    assert_eq!(en[0].items, ["Faster export"]);
    let zh = changes(text, "2026.12.2", "zh");
    assert_eq!(zh.len(), 1, "中文の行は追加だけ：{zh:?}");
    assert_eq!(zh[0].heading, "新增");
    assert!(changes(text, "2026.12.9", "ja").is_empty(), "節が無い版");
}

/// 決め140：前に起動した版より新しい版の初回の起動で、G-21 に変更点の行（第9章 4.1 の段6、第10章 3.7）。
#[test]
fn app_updated_notice_after_a_version_change() {
    let f = fx();
    std::fs::create_dir_all(f.app.paths.state_dir()).unwrap();
    std::fs::write(f.app.paths.state_dir().join("last-version"), "0.0.9").unwrap();
    Startup::run(&f.app).unwrap();
    let ns = notices::notices(&f.app);
    let row = ns
        .iter()
        .find(|n| n.id == "app-updated:0.1.0")
        .unwrap_or_else(|| panic!("{ns:?}"));
    assert_eq!(row.key, "notice.app_updated");
    assert_eq!(row.detail["from"], "0.0.9");
    assert_eq!(row.detail["version"], "0.1.0");
    cleanup(f);
    // 初めての起動（前の版の記録が無い）では出さない
    let g = fx();
    Startup::run(&g.app).unwrap();
    assert!(!notices::notices(&g.app)
        .iter()
        .any(|n| n.key == "notice.app_updated"));
    cleanup(g);
}

/// macOS の WebKit の置き場（段1設計 決め147）：WebKit は .app の bundle の id の置き場を使う。本人のアプリは
/// `~/Library/WebKit/<identifier>` を消し、引き継ぎの窓（同じ .app の別の工程。同じ置き場）は消さない。
#[test]
fn macos_webkit_dir_is_the_bundles_and_the_successor_leaves_it() {
    let home = std::path::Path::new("/Users/u");
    assert_eq!(
        crate::wipe::macos_webkit_dir(home, "jp.nrsd.c2pa4cosplayer", false),
        Some(
            home.join("Library")
                .join("WebKit")
                .join("jp.nrsd.c2pa4cosplayer")
        )
    );
    assert_eq!(
        crate::wipe::macos_webkit_dir(home, "jp.nrsd.c2pa4cosplayer.successor.a", true),
        None
    );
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

/// 段1設計 決め127：消した後は、窓を閉じる時の保存・OS の終了・命令が消した場所に書き戻さない。確認の語の誤りでは
/// 印を立てない（何も消していない）。開いた作業がある（閉じる時と OS の終了の自動の保存が書く）状態で消す。
#[test]
fn wipe_marks_the_app_and_stops_write_back() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    f.app
        .settings
        .set("device.identity.os_auth", json!(false))
        .unwrap();
    // 届く取り込みの物（見回りと受け渡しが取り込めば記録を書く）
    let dl = f.root.join("dl");
    let wacz = dl
        .join(crate::osbridge::CAPTURE_DIR)
        .join("capture-20261010T010203-site.test.wacz");
    std::fs::create_dir_all(wacz.parent().unwrap()).unwrap();
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let st = std::process::Command::new("node")
        .arg(repo.join("extension/tests/make_fixture.mjs"))
        .arg(&wacz)
        .status()
        .expect("node（22 以上）が要る");
    assert!(st.success(), "make_fixture.mjs");
    f.app
        .settings
        .set(WATCH_FOLDER_KEY, json!(dl.to_string_lossy()))
        .unwrap();
    let p = photo_jpeg(&f.root.join("photos"), "a.jpg", 64, 48);
    let t = editor::templates_create(&f.app).unwrap();
    exporting::create_session(
        &f.app,
        &exporting::CreateSessionInput {
            name: "撮影".into(),
            photos: vec![p],
            template_id: t.id,
            purpose: exporting::Purpose::Sns,
            shoot: None,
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
    assert!(settings::wipe_device(&f.app, "delete").is_err());
    assert!(!f.app.is_wiped(), "確認の語の誤りでは印を立てない");
    let r = settings::wipe_device(&f.app, "消す").unwrap();
    assert!(r.failed.is_empty(), "{:?}", r.failed);
    assert!(f.app.is_wiped());
    // 窓の×で閉じても、OS が終わっても書き戻さない
    assert!(!Startup::on_close(&f.app).unwrap());
    assert!(!f.app.paths.data_dir().exists(), "閉じる時に書き戻した");
    Startup::on_os_exit(&f.app).unwrap();
    assert!(!f.app.paths.data_dir().exists(), "OS の終了で書き戻した");
    // 見回り（拾う物が無くても見た物の名を設定に書く）・受け渡し（deep link）・同期の受け取りも書かない
    assert!(OsBridgeOps::scan_watch_folder(&f.app).is_empty());
    assert!(!f.app.paths.data_dir().exists(), "見回りで書き戻した");
    let url = format!("c2pa4cosplayer://import?path={}", wacz.display());
    assert_eq!(
        OsBridgeOps::deep_link(&f.app, &url)
            .unwrap_err()
            .number_text(),
        "INP-019"
    );
    crate::commands::grants::drain_inbound(&f.app);
    assert!(
        !f.app.paths.data_dir().exists(),
        "受け渡しか受け取りで書き戻した"
    );
    // 命令は終える命令のほかを断る
    assert_eq!(
        crate::commands::guarded(&f.app, "get_settings", || Ok(()))
            .unwrap_err()
            .number_text(),
        "INP-019"
    );
    assert!(crate::commands::guarded(&f.app, "exit_app", || Ok(())).is_ok());
    let _ = std::fs::remove_dir_all(&f.root);
}

/// 段1設計 決め127：消せない物があっても他の物は全部消し、消せなかった物を1つずつ返す（Unix の書けないフォルダー。
/// root は書けないフォルダーの中も消せるので、その時は確かめられず何もしない）。
#[cfg(unix)]
#[test]
fn wipe_keeps_going_past_what_it_cannot_delete() {
    use std::os::unix::fs::PermissionsExt;
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    f.app
        .settings
        .set("device.identity.os_auth", json!(false))
        .unwrap();
    let locked = f.app.paths.data_dir().join("zz-locked");
    std::fs::create_dir_all(&locked).unwrap();
    std::fs::write(locked.join("f"), b"x").unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).unwrap();
    if std::fs::write(locked.join("probe"), b"").is_ok() {
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).unwrap();
        let _ = std::fs::remove_dir_all(&f.root);
        return;
    }
    let r = settings::wipe_device(&f.app, "消す").unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(r.failed.len(), 1, "{:?}", r.failed);
    assert_eq!(r.failed[0].0, locked.join("f"));
    assert!(r.failed[0].1.contains("os error 13"), "{:?}", r.failed);
    // 消せない物のほかは消えた（身元・設定・記録等）
    let left: Vec<_> = std::fs::read_dir(f.app.paths.data_dir())
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(left, vec![std::ffi::OsString::from("zz-locked")]);
    let _ = std::fs::remove_dir_all(&f.root);
}

/// 段1設計 決め127：「この端末を外した」が届かなかった端末は、消せなかった物の一覧に `device/<名>` と番号で入る。
#[test]
fn split_announced_lists_devices_the_notice_did_not_reach() {
    use core_common::ids::DeviceId;
    let a = DeviceId::from_pubkey(&[1u8; 32]);
    let b = DeviceId::from_pubkey(&[2u8; 32]);
    let (reached, undelivered) = crate::wipe::split_announced(vec![
        (a, Ok(())),
        (
            b,
            Err(core_common::error::Event::new(
                core_common::error::Category::SYN,
                1,
            )),
        ),
    ]);
    assert_eq!(reached, vec![a.display()]);
    assert_eq!(
        undelivered,
        vec![(
            PathBuf::from(format!("device/{}", b.display())),
            "SYN-001".to_string()
        )]
    );
}

#[test]
fn portable_kit_layout_from_cache_and_reference() {
    let f = fx();
    // 検証済みの配布物の写し（キャッシュ）
    let art = f.root.join("app.AppImage");
    std::fs::write(&art, b"binary").unwrap();
    crate::kit::PortableKit::keep_distributable(&f.app, "0.2.0", &art, "SIG", None).unwrap();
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
    // 段1設計 決め71（AU22 で改めた）：形 `nrsd.ref.vex/1` は勧告を1つ以上求めるので、VEX の知らせには動いている版の
    // 区分の行が必ず入る（試験の包みは版 0.1.0 の葉が当たらない勧告1件。core-ref の `vex_doc`。段2設計 項19 の後の行）
    let vex = all.iter().find(|n| n.id == "vex:1").expect("VEX の知らせ");
    let rows = vex.detail["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0]["status"], "not_affected");
    assert_eq!(rows[0]["reason"], "vulnerable_code_not_in_execute_path");
    assert_eq!(crate::commands::notices::vex_report(&f.app).len(), 1);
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
    // 本文は文言から（鍵のままでない。段1設計 決め40 (d)。os_notify_uses_text）
    let body = core_common::text::text(
        "core.client.notify.backup.body",
        &Default::default(),
        f.app.lang(),
    );
    assert_ne!(body, "core.client.notify.backup.body");
    assert!(f
        .os
        .take()
        .iter()
        .any(|c| *c == format!("notify:backup:{body}")));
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
    // 置き場ごとの最後に検証が通った日時（第10章 3.5 の G-07、第8章 5.5。段1設計 決め97）
    let dest_id = backup::backup_destinations(&f.app).configured[0]
        .dest
        .id
        .clone();
    let mut m = serde_json::Map::new();
    m.insert(
        dest_id.clone(),
        serde_json::Value::String("2026-12-01T00:00:00Z".into()),
    );
    f.app
        .settings
        .set(
            core_backup::keys::LAST_VERIFIED,
            serde_json::Value::Object(m),
        )
        .unwrap();
    let v = home::home_summary(&f.app).backup_verified;
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].dest.id, dest_id);
    assert_eq!(v[0].last_verified.as_deref(), Some("2026-12-01T00:00:00Z"));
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
    s.app.os.notify("export", "題", "本文");
    assert!(s.os.take().is_empty());
    let f = fx();
    f.app.os.notify("export", "題", "本文");
    assert_eq!(f.os.take(), vec!["notify:export:本文".to_string()]);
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
        "INP-024",
        "命令の引数の誤りは INP-024（段1設計 決め44）"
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
        "INP-024"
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
        .join(format!("grant-{}.nrsdgrant", doc.id))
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
    let file = editor::templates_export(&f.app, &dup.id, &out, false).unwrap();
    assert!(file.extension().is_some_and(|e| e == "nrsdtpl"));
    editor::templates_delete(&f.app, &dup.id).unwrap();
    assert!(matches!(
        editor::templates_import(&f.app, &file),
        core_work::templates::ImportTplResult::Imported(_)
    ));
    // 字の有無（同梱のフォント）
    // 書式のフォントが空なら既定の並びだけで見る（決め91）
    assert!(editor::missing_glyphs(&f.app, "あいう abc", Vec::new(), false).is_empty());
    // 写す前にフォントとして読むので、無いファイルは INP-012（読めない。台帳。段2設計 項8 で STO-006 から変わった）
    assert_eq!(
        editor::import_font(&f.app, &f.root.join("no.ttf"))
            .unwrap_err()
            .number_text(),
        "INP-012"
    );
    cleanup(f);
}

#[test]
fn export_session_flow_with_models() {
    let f = build("0.1.0", true);
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    assert!(f.app.watermark().is_ok(), "同梱のモデルと ONNX ランタイム");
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
            editing: false,
            role: None,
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
    // 決め89：型は境界の型で渡す（Debug の字でなく。名は画面が付ける）
    assert!(r
        .exported
        .iter()
        .all(|(_, p, _)| *p == core_work::presets::PresetId::X));
    assert_eq!(
        works::list_works(&f.app, &core_sign::works::Query::default()).len(),
        2
    );
    // 作品の縮小の画像は中心がキャッシュに作る（画面は利用者のファイルを直に読まない。段1設計 決め56）
    let w0 = works::list_works(&f.app, &core_sign::works::Query::default())[0]
        .id
        .clone();
    let thumb = works::work_thumbnail(&f.app, &w0);
    assert!(thumb
        .as_ref()
        .is_some_and(|p| p.starts_with(f.app.paths.cache_dir()) && p.is_file()));
    fixture("work_thumbnail", &thumb);
    let body = core_common::text::text(
        "core.client.notify.export.body",
        &Default::default(),
        f.app.lang(),
    );
    assert!(f
        .os
        .take()
        .iter()
        .any(|c| *c == format!("notify:export:{body}")));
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
    // ホームの最近の作品は一覧と同じ要約の新しい順（段1設計 決め77。全部の作品を読まない）
    let recent: Vec<String> = home::home_summary(&f.app)
        .recent_works
        .iter()
        .map(|w| w.id.clone())
        .collect();
    let listed: Vec<String> = works::list_works(&f.app, &core_sign::works::Query::default())
        .iter()
        .take(2)
        .map(|s| s.id.clone())
        .collect();
    assert_eq!(recent, listed);
    assert_eq!(
        home::home_summary(&f.app).pending_timestamps,
        2,
        "オフラインは時刻証明の待ち"
    );
    cleanup(f);
}

/// 段1設計 決め94：第10章 4 の行が示す物を画面に出す答え（R-3-2-2 の C2PA の版、R-5-3-1 の作業の同封文書の版、R-8-2-1 の
/// データの場所）。
#[test]
fn req_table_answers_versions_and_data_location() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    let a = notices::about(&f.app);
    assert_eq!(a.c2pa_version, core_sign::C2PA_VERSION);
    assert_eq!(a.claim_version, core_sign::CLAIM_VERSION);
    let photo = photo_jpeg(&f.root.join("photos"), "a.jpg", 64, 48);
    let s = sns_session(&f, vec![photo], None, "夏");
    assert_eq!(
        s.reference_version, a.reference_version,
        "作った時に固定した版（版が上がった後は seq_07 の s07c）"
    );
    f.os.take();
    settings::open_data_dir(&f.app).unwrap();
    let data = f.app.paths.data_dir().to_string_lossy().to_string();
    assert_eq!(f.os.take(), vec![format!("open_url:file://{data}")]);
    fixture("open_data_dir", &());
}

/// 段1設計 決め98：設定の取り消しの段数（`edit.undo_steps`）を履歴の上限に当てる（第4章 10.4、第10章 10）。画面から
/// 変えた時と、次に起動した時。
#[test]
fn undo_steps_setting_sets_the_history_limit() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    assert_eq!(f.app.history.limit(), crate::HISTORY_LIMIT);
    settings::set_setting(&f.app, "edit.undo_steps", settings::JsonValue(json!(60))).unwrap();
    assert_eq!(f.app.history.limit(), 60, "画面から変えた時");
    let g = build_with(BuildOpts {
        root: Some(f.root.clone()),
        ..Default::default()
    });
    assert_eq!(g.app.history.limit(), 60, "次に起動した時");
    drop(g);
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

/// 書き出しの結果は走りの印を先に読む（段1設計 決め176。CI の e2e（windows）の流れ3 で、記録を読んだ後に書き出しが
/// 終わり、古い記録と下ろした印が1つの答えになって、G-11 が問い合わせを止めて 10 のうち 8 を出し続けた）。印が偽の
/// 答えは全部の済みの印を持つ。
#[test]
fn export_result_reads_the_running_mark_before_the_records() {
    use std::sync::atomic::Ordering;
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    let outside = tempdir();
    let photos: Vec<PathBuf> = (0..2)
        .map(|i| photo_jpeg(&outside.join("shoot"), &format!("p{i}.jpg"), 64, 48))
        .collect();
    for p in &photos {
        pick(&f.app, p);
    }
    let t = editor::templates_create(&f.app).unwrap();
    let s = exporting::create_session(
        &f.app,
        &exporting::CreateSessionInput {
            name: "撮影".into(),
            photos,
            template_id: t.id,
            purpose: exporting::Purpose::Sns,
            shoot: None,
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
    // 書き出しが走っている（済みの印はまだ無い）
    f.app.export_running.store(true, Ordering::Release);
    // 読みの間に書き出しが終わる：2枚に済みの印を書いてから印を下ろす（書き出しの糸と同じ順）
    let finish = || {
        let mut done = f.app.sessions().load(&s.id).unwrap();
        for p in &mut done.photos {
            p.exports.push(core_work::model::ExportRecord {
                preset: core_work::presets::PresetId::X,
                work_id: format!("W{}", p.index),
                output_sha256: "0".repeat(64),
                at: "2026-12-18T00:00:00Z".into(),
            });
        }
        f.app.sessions().save(&mut done).unwrap();
        f.app.export_running.store(false, Ordering::Release);
    };
    let r = exporting::export_result_after(&f.app, &s.id, &finish).unwrap();
    assert!(
        r.running || r.exported.len() == 2,
        "印が偽の答えは全部の済みの印を持つ（running={}、済み={}）",
        r.running,
        r.exported.len()
    );
    // 次の問い合わせは終わった形
    let r = exporting::export_result(&f.app, &s.id).unwrap();
    assert!(!r.running);
    assert_eq!(r.exported.len(), 2);
    let _ = std::fs::remove_dir_all(&outside);
    cleanup(f);
}

/// 書き出しと自動配置は同じ作業の写真の記録を書くので、互いに動いている間は始めない（第4章 7.2 の「時間」の3、第1章
/// 10.5、INP-022。段1設計 決め170。CI の e2e の流れ3 で、配置の後の束が書き出しの済みの印を上書きした）。
/// 断るのは同じ作業の時だけで、別の作業の書き出しと配置は並べて動かせる（第1章 10.5。段1設計 決め170 の改め）。
#[test]
fn export_and_auto_place_refuse_each_other() {
    use std::sync::atomic::Ordering;
    let f = fx();
    create_identity(&f);
    let (x, y) = (uuid::Uuid::now_v7(), uuid::Uuid::now_v7());
    let out = f.root.join("out");
    // 作業 X の配置が動いている間：X の書き出しは断り、Y の書き出しは断らない（Y は無い作業なので先の確かめで落ちる）
    f.app
        .session_ops
        .lock()
        .unwrap()
        .insert(x, crate::LongOp::AutoPlace);
    let e = exporting::start_export(&f.app, &x, &out).err().unwrap();
    assert_eq!(e.number_text(), "INP-022");
    assert!(
        !f.app.export_running.load(Ordering::Acquire),
        "断った書き出しは印を下ろす"
    );
    let e = exporting::start_export(&f.app, &y, &out).err().unwrap();
    assert_ne!(e.number_text(), "INP-022", "別の作業の書き出しは断らない");
    assert!(!f.app.export_running.load(Ordering::Acquire));
    assert!(
        !f.app.session_ops.lock().unwrap().contains_key(&y),
        "落ちた書き出しは表から消える"
    );
    // 作業 X の書き出しが動いている間：X の配置（最初の自動配置と「自動で置き直す」）は断り、Y の配置は断らない
    f.app
        .session_ops
        .lock()
        .unwrap()
        .insert(x, crate::LongOp::Export);
    for e in [
        exporting::place_pending(&f.app, &x).err().unwrap(),
        exporting::auto_place_all(&f.app, &x).err().unwrap(),
    ] {
        assert_eq!(e.number_text(), "INP-022");
    }
    let e = exporting::place_pending(&f.app, &y).err().unwrap();
    assert_ne!(e.number_text(), "INP-022", "別の作業の配置は断らない");
    assert!(
        !f.app.auto_place_running.load(Ordering::Acquire),
        "断った配置は印を下ろす"
    );
    let ops = f.app.session_ops.lock().unwrap().clone();
    assert_eq!(ops.len(), 1, "表には X の書き出しだけが残る: {ops:?}");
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

// ---- 通しの17番目（段1設計 決め36〜53、段2設計 項1〜18）----

/// 決め36：起動の後、時計の番号は連鎖の自分の最後の行より上（床を上げる配線。core-store の段1設計 決め21）。時計の記録が
/// 消えた場面は、試験の記憶の鍵保管が App ごとに端末の番号を変えるので作れない（実装の敵対的監査に書いた）。
#[test]
fn startup_raises_clock_floor_from_own_tip() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    // 連鎖に自分の行を置く（承認書の取り込みは `approvals/<端末>` に追記する）
    let (g, _) = grant_from_other(&f, vec![], None);
    cleanup(g);
    let device = f.app.keystore.device_id().unwrap();
    let tip = f.app.chain.own_tip(&device).unwrap().expect("自分の行");
    Startup::run(&f.app).unwrap();
    assert!(
        f.app.clock.monotonic_seq().unwrap() > tip.mono,
        "床は連鎖の自分の最後の行より上"
    );
    cleanup(f);
}

/// 決め36・段2設計 DA1：移行に失敗した時は既定のテンプレート等を書かない（読むだけの状態で書かない）。
#[test]
fn startup_writes_settings_only_after_migration() {
    let f = fx();
    let tdir = f.app.paths.data_dir().join("templates");
    std::fs::create_dir_all(&tdir).unwrap();
    // 移行の登録の無い古い版の記録（core-store の migrate_all の②で STO-013）
    std::fs::write(tdir.join("old.json"), br#"{"schema":"nrsd.template/1"}"#).unwrap();
    let r = Startup::run(&f.app).unwrap();
    assert_eq!(r.state, AppState::MigrationFailed);
    assert!(
        editor::templates_list(&f.app).is_empty(),
        "既定のテンプレートを置かない"
    );
    cleanup(f);
}

/// 決め36・AT1：知らない新しい版の clock.json は起動の報告と知らせに出す（第1章 8.3）。
#[test]
fn startup_reports_newer_clock_file() {
    let f = fx();
    let root = f.root.clone();
    drop(f);
    let state = root.join("data").join("state");
    std::fs::create_dir_all(&state).unwrap();
    std::fs::write(state.join("clock.json"), br#"{"schema":"nrsd.clock/99"}"#).unwrap();
    let g = build_with(BuildOpts {
        root: Some(root),
        ..Default::default()
    });
    let r = Startup::run(&g.app).unwrap();
    assert!(r.clock_newer);
    assert!(g
        .sink
        .take()
        .iter()
        .any(|e| matches!(e, Ev::Notice { key, .. } if key == "notice.clock_newer")));
    cleanup(g);
}

/// 決め36・(17)：起動と同じ登録で、最新に届かない移行が無い（core-store の段1設計 決め28）。
#[test]
fn startup_registers_all_migrations() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    assert!(
        f.app.schema.missing_migrations().is_empty(),
        "{:?}",
        f.app.schema.missing_migrations()
    );
    cleanup(f);
}

/// 決め37：命令は受けたパスの範囲を確かめるだけで、選んでいない場所は INP-020（第1章 6.2）。
#[test]
fn commands_refuse_paths_not_picked() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    let outside = tempdir();
    let img = photo_jpeg(&outside, "x.jpg", 64, 48);
    let n = |e: core_common::error::Event| e.number_text();
    assert_eq!(
        n(works::inspect_image(&f.app, &img).unwrap_err()),
        "INP-020"
    );
    assert_eq!(
        n(grants::import_grant(&f.app, &img).unwrap_err()),
        "INP-020"
    );
    let t = editor::templates_create(&f.app).unwrap();
    assert_eq!(
        n(editor::templates_export(&f.app, &t.id, &outside, false).unwrap_err()),
        "INP-020"
    );
    assert_eq!(
        n(exporting::open_output_folder(&f.app, &outside).unwrap_err()),
        "INP-020"
    );
    let _ = std::fs::remove_dir_all(&outside);
    cleanup(f);
}

/// 決め37・段2設計 項2：書き出し先を選ばなければ既定（最初の写真のフォルダーの親）を範囲に足す。
#[test]
fn default_dest_needs_no_pick() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    let outside = tempdir();
    let p = photo_jpeg(&outside.join("shoot"), "a.jpg", 64, 48);
    pick(&f.app, &p);
    let t = editor::templates_create(&f.app).unwrap();
    exporting::create_session(
        &f.app,
        &exporting::CreateSessionInput {
            name: "撮影".into(),
            photos: vec![p.clone()],
            template_id: t.id,
            purpose: exporting::Purpose::Sns,
            shoot: None,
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
    assert!(Guard::scope(&f.app, &outside).is_ok(), "既定の書き出し先");
    let _ = std::fs::remove_dir_all(&outside);
    cleanup(f);
}

/// 決め38：登録・自動配置は種類ごとに1つ（INP-022）。取り消しの命令は動いている処理の印を立てる。
#[test]
fn long_jobs_are_one_per_kind_and_cancellable() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    // register_second_run_is_inp22
    f.app
        .registering
        .store(true, std::sync::atomic::Ordering::Release);
    let input = core_case::model::CaseInput {
        url: "https://x.com/a/status/1".into(),
        image: None,
        screenshots: vec![],
        wacz: None,
        capture_page: false,
        notes: Default::default(),
        tsa: core_case::model::TsaChoice::Free,
        screen_opened_at: "2026-10-11T00:00:00Z".into(),
    };
    assert_eq!(
        commands::cases::register_case(&f.app, &input)
            .unwrap_err()
            .number_text(),
        "INP-022"
    );
    // cancel_register_requests_the_running_token
    let token = f.app.register_cancel.lock().unwrap().clone();
    commands::cases::cancel_register(&f.app);
    assert!(token.is_requested());
    fixture("cancel_register", &());
    fixture("cancel_auto_place", &());
    // auto_place_second_run_is_inp22・cancel_auto_place_requests_the_running_token
    f.app
        .auto_place_running
        .store(true, std::sync::atomic::Ordering::Release);
    assert_eq!(
        exporting::auto_place_all(&f.app, &uuid::Uuid::now_v7())
            .unwrap_err()
            .number_text(),
        "INP-022"
    );
    let token = f.app.auto_place_cancel.lock().unwrap().clone();
    exporting::cancel_auto_place(&f.app);
    assert!(token.is_requested());
    cleanup(f);
}

fn sns_session(
    f: &Fx,
    photos: Vec<PathBuf>,
    grant: Option<uuid::Uuid>,
    shoot: &str,
) -> exporting::SessionView {
    let t = editor::templates_create(&f.app).unwrap();
    exporting::create_session(
        &f.app,
        &exporting::CreateSessionInput {
            name: "撮影".into(),
            photos,
            template_id: t.id,
            purpose: exporting::Purpose::Sns,
            shoot: Some(shoot.into()),
            id_in_filename: false,
            presets: vec![],
            coholder: None,
            grant_id: grant,
            dest: None,
            editing: false,
            role: None,
        },
    )
    .unwrap()
}

/// 決め92：作業の役割は作る入力の役割で、無ければ署名の情報の役割（第2章 2.3「書き出しの作業ごとに G-08 で変えられ」）。
#[test]
fn session_role_comes_from_the_input_or_the_identity() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    let p = photo_jpeg(&f.root.join("photos"), "a.jpg", 64, 48);
    let role =
        |id: &uuid::Uuid| exporting::with_session(&f.app, id, |s| Ok(s.inserts.role)).unwrap();
    let default = sns_session(&f, vec![p.clone()], None, "夏");
    assert_eq!(
        role(&default.id),
        core_work::Role::Cosplayer,
        "署名の情報の役割"
    );
    let t = editor::templates_create(&f.app).unwrap();
    let chosen = exporting::create_session(
        &f.app,
        &exporting::CreateSessionInput {
            name: "撮影".into(),
            photos: vec![p],
            template_id: t.id,
            purpose: exporting::Purpose::Sns,
            shoot: Some("夏".into()),
            id_in_filename: false,
            presets: vec![],
            coholder: None,
            grant_id: None,
            dest: None,
            editing: false,
            role: Some(core_identity::validator::Role::Photographer),
        },
    )
    .unwrap();
    assert_eq!(
        role(&chosen.id),
        core_work::Role::Photographer,
        "作業の役割"
    );
    cleanup(f);
}

/// 主たる権利者 g が f へ作った承認書を f が取り込む（決め46・49・39 の試験の組み立て）。
fn grant_from_other(
    f: &Fx,
    shoots: Vec<String>,
    term: Option<core_identity::grants::Term>,
) -> (Fx, core_identity::grants::Document) {
    let g = fx();
    Startup::run(&g.app).unwrap();
    create_identity(&g);
    let to = core_identity::grants::Counterparty {
        handle: "あや".into(),
        notice_code: f.app.identity.current().unwrap().notice_code.display(),
    };
    let inbox = f.root.join("inbox");
    pick(&g.app, &f.root);
    let d = grants::create_grant(
        &g.app,
        &grants::GrantInput {
            to,
            scope: core_identity::grants::Scope {
                all: shoots.is_empty(),
                shoots,
                period: None,
            },
            term,
            text: "使ってよい".into(),
            renews: None,
        },
        Some(&inbox),
    )
    .unwrap();
    grants::import_grant(&f.app, &inbox.join(core_identity::grants::file_name(&d))).unwrap();
    (g, d)
}

/// 決め39 (c)・AT10・53・88：前の確かめは承認書に合わない写真を番号で示し、全部が合わなければ SIG-008 で始めない。原本と
/// 同じフォルダーは INP-027（台帳の INP-027 の試験はこの関数）。要手直しの写真は止めずに種類と番号で知らせる（決め88）。
#[test]
fn precheck_lists_photos_outside_the_grant_and_refuses_with_reason() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    let (g, doc) = grant_from_other(&f, vec!["秋".into()], None);
    let dir = f.root.join("photos");
    let p = photo_jpeg(&dir, "a.jpg", 64, 48);
    let gid = uuid::Uuid::parse_str(&doc.id).unwrap();
    let s = sns_session(&f, vec![p.clone()], Some(gid), "夏");
    let out = f.root.join("out");
    std::fs::create_dir_all(&out).unwrap();
    let pre = exporting::precheck(&f.app, &s.id, Some(&out)).unwrap();
    assert_eq!(pre.grant_mismatch.len(), 1, "撮影の名前の合わない写真");
    assert!(!pre.can_start);
    assert_eq!(pre.refuse.as_deref(), Some("SIG-008"));
    assert_eq!(
        exporting::start_export(&f.app, &s.id, &out)
            .unwrap_err()
            .number_text(),
        "SIG-008"
    );
    // 承認書の無い作業で、書き出し先が原本と同じフォルダー
    let s2 = sns_session(&f, vec![p], None, "夏");
    let pre2 = exporting::precheck(&f.app, &s2.id, Some(&dir)).unwrap();
    assert_eq!(pre2.refuse.as_deref(), Some("INP-027"));
    assert_eq!(
        exporting::start_export(&f.app, &s2.id, &dir)
            .unwrap_err()
            .number_text(),
        "INP-027"
    );
    // 要手直しの写真が残っても書き出しは止めない（第4章 12.2「書き出しは止めない。利用者が選ぶ」。決め88 で決め53 を
    // 改め、INP-026 は退役）。知らせは種類と写真の番号
    exporting::with_session(&f.app, &s2.id, |s| {
        s.photos[0].status = core_work::model::PhotoStatus::NeedsFix;
        Ok(())
    })
    .unwrap();
    let pre3 = exporting::precheck(&f.app, &s2.id, Some(&out)).unwrap();
    assert!(pre3.can_start, "{pre3:?}");
    assert!(pre3.refuse.is_none());
    let fix = pre3
        .issues
        .iter()
        .find(|i| i.kind == "NeedsFix")
        .expect("要手直しの知らせ");
    assert_eq!(fix.photos, vec![0]);
    // 字の無い写真は種類 MissingGlyph と番号で知らせ、止めない（第4章 3.4。決め90）
    exporting::with_session(&f.app, &s2.id, |s| {
        let core_render::snapshot::LayerKind::Text { text } =
            &mut s.template.template.blocks[0].layers[0].kind
        else {
            panic!("文字の層")
        };
        text.content = "\u{13000}".into();
        Ok(())
    })
    .unwrap();
    let pre4 = exporting::precheck(&f.app, &s2.id, Some(&out)).unwrap();
    assert!(pre4.can_start, "{pre4:?}");
    let glyph = pre4
        .issues
        .iter()
        .find(|i| i.kind == "MissingGlyph")
        .expect("字の無い写真の知らせ");
    assert_eq!(glyph.photos, vec![0]);
    cleanup(g);
    cleanup(f);
}

/// 決め49：G-08 の承認書は、自分の発行でなく取り消されていない物のうち、撮影の名前と写真の撮影日に1枚でも合う物。
#[test]
fn usable_grants_filters_by_issuer_shoot_and_dates() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    let (g, doc) = grant_from_other(&f, vec!["夏".into()], None);
    // 自分が作った承認書は出ない
    grants::create_grant(&f.app, &grant_input(), Some(&f.root.join("out"))).unwrap();
    let u = grants::usable_grants(
        &f.app,
        Some("夏".into()),
        vec![None, Some("2026:05:01 10:00:00".into())],
    );
    assert_eq!(u.len(), 1);
    assert_eq!(u[0].doc.id, doc.id);
    assert_eq!(u[0].fits, 1, "撮影日の無い1枚だけが今日の期限に合う");
    fixture("usable_grants", &u);
    assert!(grants::usable_grants(&f.app, Some("冬".into()), vec![None]).is_empty());
    cleanup(g);
    cleanup(f);
}

/// 決め46・50：更新は期限の30日前の自分の承認書だけを作り直し、書類の名は `<kind>-<id>.nrsdgrant`。2度目は AUT-017
/// （renew_grant_creates_and_writes_with_kind_name・renew_grant_twice_is_aut17）。
#[test]
fn renew_grant_creates_and_writes_with_kind_name_once() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    let today = core_common::clock::local_today();
    let mut input = grant_input();
    input.term = Some(core_identity::grants::Term {
        start: (today - time::Duration::days(80)).to_string(),
        end: (today + time::Duration::days(10)).to_string(),
    });
    let d = grants::create_grant(&f.app, &input, None).unwrap();
    let out = f.root.join("renewed");
    let r = grants::renew_grant(&f.app, &d.id, Some(&out)).unwrap();
    assert_eq!(r.renews.as_deref(), Some(d.id.as_str()));
    fixture("renew_grant", &r);
    assert!(out.join(format!("grant-{}.nrsdgrant", r.id)).exists());
    assert_eq!(
        grants::renew_grant(&f.app, &d.id, None)
            .unwrap_err()
            .number_text(),
        "AUT-017"
    );
    cleanup(f);
}

/// 決め44：命令の引数の誤りは INP-024、署名の無い画像からの過去のルートは INP-025（台帳の両方の試験はこの関数）。
#[test]
fn argument_errors_use_their_own_numbers() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    assert_eq!(
        cmd_startup::set_language(&f.app, "xx")
            .unwrap_err()
            .number_text(),
        "INP-024"
    );
    let img = photo_jpeg(&f.root.join("photos"), "plain.jpg", 64, 48);
    assert_eq!(
        commands::identity_status::add_past_root_from_image(&f.app, &img)
            .unwrap_err()
            .number_text(),
        "INP-025"
    );
    cleanup(f);
}

/// 決め43：消去は有料の TSA の資格（OS の鍵保管の `tsa-<番号>`）を消す（wipe_removes_tsa_secrets）。
#[test]
fn wipe_removes_tsa_secrets() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    settings::set_tsa_account(&f.app, "t1", "有料", "https://tsa.example/", "u", "p").unwrap();
    assert!(f.app.keystore.get_secret("tsa-t1").unwrap().is_some());
    Wipe::wipe_device(&f.app, crate::wipe::confirm_word(f.app.lang())).unwrap();
    assert!(f.app.keystore.get_secret("tsa-t1").unwrap().is_none());
    cleanup(f);
}

/// 決め52：フォルダーは直下の写真だけを名前の順に広げ、`.` で始まる物と下のフォルダーは入れない。
#[test]
fn probe_photos_expands_folder_non_recursively() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    let dir = f.root.join("shoot");
    // 大きさを変える（同じ中身は SHA-256 で1度だけになる）
    photo_jpeg(&dir, "b.jpg", 64, 48);
    photo_jpeg(&dir, "a.JPG", 48, 64);
    std::fs::write(dir.join("._a.jpg"), b"x").unwrap();
    std::fs::write(dir.join("note.txt"), b"x").unwrap();
    photo_jpeg(&dir.join("sub"), "c.jpg", 64, 48);
    fixture("photo_extensions", &exporting::photo_extensions());
    fixture("pick_folder_from", &os::pick_folder_from(&f.app, &dir));
    let probes = exporting::probe_photos(&f.app, std::slice::from_ref(&dir));
    let names: Vec<String> = probes.iter().map(|p| crate::file_name(&p.path)).collect();
    assert_eq!(names, vec!["a.JPG".to_string(), "b.jpg".to_string()]);
    assert!(probes.iter().all(|p| p.ok));
    cleanup(f);
}

/// 工程の記録に `needle` の行が届くまで待つ（記録は裏の糸で書く。最長5秒）。
fn wait_for_log(needle: &str) -> bool {
    for _ in 0..50 {
        if !core_common::logging::find_in_logs(test_log_dir(), &[needle]).is_empty() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    false
}

/// 段1設計 決め133（(98)。第1章 10.4 の処理の種類と所要時間）：起動の流れの終わりを、所要時間つきで記録に書く。
#[test]
fn startup_logs_its_end_and_duration() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    assert!(
        wait_for_log("startup finished"),
        "起動の終わりの行が記録に届かない"
    );
    let hits = core_common::logging::find_in_logs(test_log_dir(), &["startup finished"]);
    let h = hits.last().unwrap();
    let text = std::fs::read_to_string(&h.file).unwrap();
    let line = text.lines().nth(h.line - 1).unwrap();
    assert!(line.contains("\"elapsed_ms\""), "{line}");
    // 殻が窓を作る前と後に呼ぶ口
    let begun = std::time::Instant::now();
    Startup::log_main_window(begun, false);
    Startup::log_main_window(begun, true);
    assert!(
        wait_for_log("creating main window"),
        "窓を作る前の行が届かない"
    );
    assert!(
        wait_for_log("main window created"),
        "窓を作った後の行が届かない"
    );
    // 画面の読み終わり（殻の on_page_load の Finished。決め146）
    Startup::log_page_loaded(begun);
    assert!(
        wait_for_log("main page loaded"),
        "画面の読み終わりの行が届かない"
    );
    cleanup(f);
}

/// 段1設計 決め134（(107)）：殻が API でブラウザの引数を渡すと WebView2 は環境変数の引数を足さないので、殻が足して渡す。
#[test]
fn webview2_args_add_the_environment_to_the_defaults() {
    let port = "--remote-debugging-port=9222";
    assert_eq!(Startup::webview2_browser_args(None, None), None);
    assert_eq!(Startup::webview2_browser_args(None, Some("  ")), None);
    assert_eq!(
        Startup::webview2_browser_args(Some("--x"), None).as_deref(),
        Some("--x")
    );
    assert_eq!(
        Startup::webview2_browser_args(None, Some(port)),
        Some(format!("{} {port}", crate::startup::WEBVIEW2_DEFAULT_ARGS))
    );
    assert_eq!(
        Startup::webview2_browser_args(Some("--x"), Some(port)).as_deref(),
        Some("--x --remote-debugging-port=9222")
    );
}

/// 段1設計 決め109（(31)。第1章 10.4「指摘の文面に添える『直近のエラーの番号』は、記録の新しい方から10件」）。
#[test]
fn feedback_attaches_ten_recent_errors() {
    let f = fx();
    for i in 0..12 {
        tracing::warn!(error_number = %format!("TST-{}", 100 + i), "test error for feedback");
    }
    assert!(wait_for_log("TST-111"), "記録に届かない");
    let fb = notices::compose_feedback(&f.app, "bug", "本文", true);
    let line = fb
        .body
        .lines()
        .find(|l| l.starts_with("errors: "))
        .expect("errors の行");
    assert_eq!(
        line.trim_start_matches("errors: ").split(", ").count(),
        core_common::logging::RECENT_ERRORS,
        "{line}"
    );
    cleanup(f);
}

/// 段1設計 決め110 (c)（(31)。第1章 10.4「写真の場所の全体（ファイル名のみ）」、core-sign の決め59）：書き出しの道が260字
/// を超える時の記録（INP-017）に、書き出し先のフォルダー名（写真の目印）が出ない。
#[test]
fn long_output_path_logs_only_the_file_name() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    let p = photo_jpeg(&f.root.join(PHOTOS), "a.jpg", 64, 48);
    let s = sns_session(&f, vec![p], None, "夏");
    exporting::auto_place_all(&f.app, &s.id).unwrap();
    // 道の全体が260字を超える書き出し先（フォルダー名に写真の目印）
    let out = f.root.join(format!("out-{}-{}", MARKS[0], "x".repeat(220)));
    std::fs::create_dir_all(&out).unwrap();
    exporting::start_export(&f.app, &s.id, &out).unwrap();
    for _ in 0..600 {
        if !exporting::export_result(&f.app, &s.id).unwrap().running {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    let r = exporting::export_result(&f.app, &s.id).unwrap();
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    assert!(
        wait_for_log("path longer than 260"),
        "INP-017 の記録が届かない"
    );
    let hits = core_common::logging::find_in_logs(test_log_dir(), &[MARKS[0]]);
    assert!(
        hits.is_empty(),
        "記録に書き出し先のフォルダー名が出ている {hits:?}"
    );
    cleanup(f);
}

/// 段1設計 決め107（(29b)。第3章 2、第10章 G-08 の「読めない写真の数」と R-3-1-1）：原本の指紋だけの写真（RAW・HEIC・
/// 形式の分からない物、CMYK の TIFF）は書き出せない写真として返し、案内の種類を添える。
#[test]
fn probe_marks_fingerprint_only_inputs() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    let dir = f.root.join("raw");
    std::fs::create_dir_all(&dir).unwrap();
    let raw = dir.join("x.cr2");
    std::fs::write(&raw, b"not an image the app can decode").unwrap();
    let probes = exporting::probe_photos(&f.app, std::slice::from_ref(&raw));
    assert_eq!(probes.len(), 1);
    assert!(!probes[0].ok, "{:?}", probes[0]);
    assert_eq!(probes[0].unusable.as_deref(), Some("format"));
    assert_eq!(probes[0].error.as_deref(), Some("IMG-006"));
    // CMYK の TIFF（見出しの色の型）
    let h = core_image::header::Header {
        kind: core_image::header::InputKind::FingerprintOnly,
        format: Some(core_image::header::Format::Tiff),
        width: 10,
        height: 10,
        bytes: 100,
        bit_depth: 8,
        color_model: core_image::header::ColorModel::Cmyk,
        has_alpha: false,
        taken_at: None,
        exif: None,
    };
    assert_eq!(exporting::unusable_of(&h), Some("cmyk"));
    cleanup(f);
}

/// 段1設計 決め106 (a)（(29a)。第2章 7.5）：Linux の起動の鍵保管は鍵のある所に従う。portal（Flatpak の版）は、鍵が
/// 無ければ portal で守る鍵のファイル、印の無い鍵のファイルは合言葉の道、印のある鍵は portal でだけ解き、取れなければ
/// OS の鍵保管（読めない鍵保管）（core-identity の段1設計 決め43）。
#[test]
fn keystore_choice_follows_the_key_file() {
    use crate::KeystoreKind as K;
    let data = core_common::testing::tempdir("client-keystore-choice");
    assert_eq!(K::choose(&data, true, true, false), K::Os);
    assert_eq!(K::choose(&data, true, false, false), K::File);
    assert_eq!(K::choose(&data, false, false, false), K::Os);
    assert_eq!(
        K::choose(&data, true, true, true),
        K::PortalFile,
        "鍵が無く portal が取れた"
    );
    assert_eq!(K::choose(&data, false, false, true), K::Os, "Linux の外");
    std::fs::create_dir_all(data.join("keystore")).unwrap();
    std::fs::write(data.join("keystore/key.age"), b"age").unwrap();
    assert_eq!(
        K::choose(&data, true, true, false),
        K::File,
        "鍵のファイルがあれば Secret Service があってもファイル"
    );
    assert_eq!(K::choose(&data, false, true, false), K::Os);
    assert_eq!(
        K::choose(&data, true, true, true),
        K::File,
        "印の無い鍵のファイルは合言葉の道"
    );
    std::fs::write(core_identity::keystore::portal_marker(&data), b"").unwrap();
    assert_eq!(
        K::choose(&data, true, false, true),
        K::PortalFile,
        "印のある鍵は portal で"
    );
    assert_eq!(
        K::choose(&data, true, true, false),
        K::Os,
        "portal が取れなければ読めない鍵保管"
    );
}

/// 段1設計 決め106 (b)（(29a)。第2章 8 の1行目）：合言葉で守る保管へ替えるのは OS の鍵保管の時だけ（試験の記憶の鍵保管は断る）。
#[test]
fn passphrase_keystore_needs_the_os_store() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    let can = commands::identity::keystore_can_use_file(&f.app);
    fixture("keystore_can_use_file", &can);
    assert!(!can);
    let r = commands::identity::use_passphrase_keystore(&f.app);
    fixture("use_passphrase_keystore", &r.as_ref().ok());
    assert_eq!(r.unwrap_err().number_text(), "AUT-018");
    cleanup(f);
}

/// Flatpak の版で portal が取れずに OS の鍵保管に落ちた所から合言葉の保管を選ぶと（`use_passphrase_keystore`）、鍵の無い
/// portal の印を消す（次の起動で合言葉の鍵のファイルを portal の字で解こうとしない。core-identity の段1設計 決め43）。
/// OS の鍵保管の app を組むと試験の組み立てが本物の鍵保管に聞くので、印を消す口を直に見る。
#[test]
fn passphrase_keystore_drops_the_portal_marker() {
    use core_identity::keystore::portal_marker;
    let data = core_common::testing::tempdir("client-portal-marker");
    let marker = portal_marker(&data);
    std::fs::create_dir_all(marker.parent().unwrap()).unwrap();
    std::fs::write(&marker, b"").unwrap();
    commands::identity::drop_portal_marker(&data).unwrap();
    assert!(!marker.exists(), "合言葉の保管を選んだら印は消える");
    commands::identity::drop_portal_marker(&data).unwrap();
    assert_eq!(
        crate::KeystoreKind::choose(&data, true, false, true),
        crate::KeystoreKind::PortalFile,
        "鍵がまだ無ければ次の起動は portal の道に戻れる"
    );
}

/// 決め45：作業の命令（relink_and_remove_photo_commands・open_session_reports_missing_and_read_only・
/// grid_thumbnail_returns_jpeg・save_from_session_command）。
#[test]
fn session_commands_relink_remove_lock_grid_and_save() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    let dir = f.root.join("photos");
    let a = photo_jpeg(&dir, "a.jpg", 64, 48);
    let b = photo_jpeg(&dir, "b.jpg", 64, 48);
    let s = sns_session(&f, vec![a.clone(), b.clone()], None, "夏");
    // 格子の縮小の画像は JPEG のファイル
    let thumb = editor::grid_thumbnail(&f.app, &s.id, 0).unwrap();
    assert!(std::fs::read(&thumb.path)
        .unwrap()
        .starts_with(&[0xFF, 0xD8]));
    fixture("grid_thumbnail", &thumb);
    // 作業の写しを元のテンプレートの新しい版として確定する（第4章 13.1）
    let saved = editor::save_from_session(&f.app, &s.id).unwrap();
    assert_eq!(saved.id, s.template_id);
    assert!(saved.version > s.template_version);
    fixture("save_from_session", &saved);
    // 2つ目の App（同じ根）は印に当たって読むだけで開き、書く命令は断られる
    let g = build_with(BuildOpts {
        root: Some(f.root.clone()),
        ..Default::default()
    });
    let v = exporting::open_session(&g.app, &s.id).unwrap();
    assert!(v.read_only);
    assert!(exporting::remove_photo(&g.app, &s.id, 1).is_err());
    drop(g);
    // 写真を動かして開き直すと無い写真に出て、選び直せる。もう1枚は除ける
    f.app.open_sessions.lock().unwrap().clear();
    f.app.open_locks.lock().unwrap().clear();
    let moved = f.root.join("moved");
    std::fs::create_dir_all(&moved).unwrap();
    std::fs::rename(&a, moved.join("a.jpg")).unwrap();
    let v = exporting::open_session(&f.app, &s.id).unwrap();
    assert_eq!(v.missing.len(), 1);
    exporting::relink_photo(&f.app, &s.id, v.missing[0], &moved.join("a.jpg")).unwrap();
    fixture("relink_photo", &());
    // 選び直した後は無い写真が残らないので、フォルダーで探しても選び直す物は無い
    let again = exporting::relink_folder(&f.app, &s.id, &moved).unwrap();
    assert!(again.is_empty());
    fixture("relink_folder", &again);
    let other = if v.missing[0] == 0 { 1 } else { 0 };
    exporting::remove_photo(&f.app, &s.id, other).unwrap();
    fixture("remove_photo", &());
    assert_eq!(exporting::session_grid(&f.app, &s.id).photos.len(), 1);
    cleanup(f);
}

/// 決め45：複数の編集は履歴の1段（第4章 9.1 の揃えのため。apply_edits_is_one_history_step）。
#[test]
fn apply_edits_is_one_history_step() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    let t = editor::templates_create(&f.app).unwrap();
    let block = t.blocks[0].id.clone();
    let rot0 = t.blocks[0].rotation;
    let target = editor::EditTarget::Template { id: t.id };
    let n0 = editor::history(&f.app, &target).len();
    editor::apply_edits(
        &f.app,
        &target,
        vec![
            core_work::EditOp::SetBlockRotation {
                block: block.clone(),
                rotation: 10.0,
            },
            core_work::EditOp::SetBlockRotation {
                block: block.clone(),
                rotation: 20.0,
            },
        ],
    )
    .unwrap();
    assert_eq!(editor::history(&f.app, &target).len(), n0 + 1);
    fixture("apply_edits", &());
    editor::undo(&f.app, &target).unwrap();
    let after = editor::templates_list(&f.app)
        .into_iter()
        .find(|x| x.id == t.id)
        .unwrap();
    assert_eq!(after.blocks[0].rotation, rot0, "1回の取り消しで2つとも戻る");
    cleanup(f);
}

/// 決め40 (c)：案内の戻りに委任の期限から30日を過ぎた印（新しい包みでは偽。guidance_reports_reference_overdue）。
#[test]
fn guidance_reports_reference_overdue() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    let o = guidance::guidance_options(&f.app, None, None).unwrap();
    assert!(!o.reference_overdue);
    cleanup(f);
}

/// 決め41：App は透かしを持ち続けない（使う時に取り、手放せば core-mark の持つ分だけ。watermark_is_not_held_by_app）。
#[test]
fn watermark_is_not_held_by_app() {
    let f = build("0.1.0", true);
    Startup::run(&f.app).unwrap();
    let w = f.app.watermark().unwrap();
    let held = std::sync::Arc::strong_count(&w);
    drop(w);
    let w2 = f.app.watermark().unwrap();
    assert_eq!(
        std::sync::Arc::strong_count(&w2),
        held,
        "取るたびに増えない"
    );
    cleanup(f);
}

/// CB10：fixture の形の比べは一覧の並びと、組の中の一覧が空か空でないかで変わらない。鍵や型が変われば違う。
#[test]
fn fixture_shape_ignores_order_and_empty_lists() {
    use serde_json::json;
    let revoke = json!({"kind": "revoke", "target_id": "a"});
    let grant = json!({"kind": "grant", "scope": {"all": true}});
    assert!(same_shape(
        &json!([revoke.clone(), grant.clone()]),
        &json!([grant.clone(), revoke.clone()])
    ));
    assert!(same_shape(
        &json!(["/p", []]),
        &json!(["/p", ["00_RIGHTS.json"]])
    ));
    assert!(
        !same_shape(&json!({"a": 1}), &json!({"a": 1, "b": 2})),
        "鍵が増えた"
    );
    assert!(
        !same_shape(&json!({"a": 1}), &json!({"a": "x"})),
        "型が変わった"
    );
    assert!(
        !same_shape(&json!([revoke.clone()]), &json!([grant])),
        "要素の形が違う"
    );
}

fn work_json_save_seq(f: &Fx, id: &uuid::Uuid) -> u64 {
    let v: serde_json::Value = serde_json::from_slice(
        &std::fs::read(f.app.sessions().dir_of(id).join("work.json")).unwrap(),
    )
    .unwrap();
    v["save_seq"].as_u64().unwrap()
}

/// 段1設計 決め55（ui の UF18）：開いている作業の名前の確定は開いている写しで保存し、次の自動の保存で `save_seq` が
/// 下がらない（第4章 8.2 の揃えは単調な番号）。
#[test]
fn session_rename_keeps_save_seq_monotonic() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    let a = photo_jpeg(&f.root.join("photos"), "a.jpg", 64, 48);
    let s = sns_session(&f, vec![a], None, "夏");
    let target = editor::EditTarget::Session {
        id: s.id,
        photo: None,
    };
    let block = editor::edit_document(&f.app, &target)
        .unwrap()
        .template
        .blocks[0]
        .id
        .clone();
    let rot = |r: f32| core_work::EditOp::SetBlockRotation {
        block: block.clone(),
        rotation: r,
    };
    editor::apply_edit(&f.app, &target, &rot(5.0)).unwrap();
    home::session_rename(&f.app, &s.id, " 夏の撮影 ").unwrap();
    let after_rename = work_json_save_seq(&f, &s.id);
    editor::apply_edit(&f.app, &target, &rot(6.0)).unwrap();
    assert!(
        work_json_save_seq(&f, &s.id) >= after_rename,
        "名前の確定の後の自動の保存で save_seq が下がらない"
    );
    assert_eq!(
        exporting::open_session(&f.app, &s.id).unwrap().name,
        "夏の撮影"
    );
    cleanup(f);
}

/// 書き出しが動いている作業は読むだけで開き、手直し・名の確定は STO-016 で断る。終われば書ける（第4章 11.7。
/// 段1設計 決め171。書き出しは自分の写しで済みの印を書くので、重なると手直しが済みの印を上書きする）。
#[test]
fn session_is_read_only_while_its_export_runs() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    let a = photo_jpeg(&f.root.join("photos"), "a.jpg", 64, 48);
    let s = sns_session(&f, vec![a], None, "夏");
    let target = editor::EditTarget::Session {
        id: s.id,
        photo: None,
    };
    let block = editor::edit_document(&f.app, &target)
        .unwrap()
        .template
        .blocks[0]
        .id
        .clone();
    let rot = |r: f32| core_work::EditOp::SetBlockRotation {
        block: block.clone(),
        rotation: r,
    };
    // 書き出しが動いている間（時機に頼らず、作業ごとの長い処理の表に書き出しを書く）
    f.app
        .session_ops
        .lock()
        .unwrap()
        .insert(s.id, crate::LongOp::Export);
    assert!(exporting::open_session(&f.app, &s.id).unwrap().read_only);
    let e = editor::apply_edit(&f.app, &target, &rot(5.0)).unwrap_err();
    assert_eq!(e.number_text(), "STO-016");
    let e = home::session_rename(&f.app, &s.id, "秋").unwrap_err();
    assert_eq!(e.number_text(), "STO-016");
    // 消すのも書きなので断る（開いている作業は表の印を使うので、印では止まらない）
    let e = home::session_delete(&f.app, &s.id).unwrap_err();
    assert_eq!(e.number_text(), "STO-016");
    assert!(
        f.app.sessions().dir_of(&s.id).exists(),
        "書き出しの間は消えない"
    );
    // 終われば書ける（表の写しに読むだけの印は残らない）
    f.app.session_ops.lock().unwrap().remove(&s.id);
    assert!(!exporting::open_session(&f.app, &s.id).unwrap().read_only);
    editor::apply_edit(&f.app, &target, &rot(5.0)).unwrap();
    home::session_rename(&f.app, &s.id, "秋").unwrap();
    cleanup(f);
}

/// 表に無い作業を書き出しの間に開いても、読めるようになった写真を置いて書かない（書き出しが写真の記録を書くため）。
/// 書き出しが終わった後に開き直すと置く（段1設計 決め171、段2設計 IB5。seq_04 の
/// `s04_readable_again_is_placed_without_history` と同じ道）。
#[test]
fn readable_again_is_not_placed_while_exporting() {
    use core_work::model::PhotoStatus;
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    let a = photo_jpeg(&f.root.join("photos"), "a.jpg", 64, 48);
    let good = std::fs::read(&a).unwrap();
    let s = sns_session(&f, vec![a.clone()], None, "夏");
    exporting::place_pending(&f.app, &s.id).unwrap();
    let status = |f: &Fx| f.app.sessions().photos_of(&s.id)[0].status;
    let reopen = |f: &Fx| {
        f.app.open_sessions.lock().unwrap().remove(&s.id);
        exporting::open_session(&f.app, &s.id).unwrap()
    };
    std::fs::write(&a, b"broken").unwrap();
    reopen(&f);
    assert_eq!(status(&f), PhotoStatus::Unreadable);
    std::fs::write(&a, &good).unwrap();
    f.app
        .session_ops
        .lock()
        .unwrap()
        .insert(s.id, crate::LongOp::Export);
    assert!(reopen(&f).read_only);
    assert_eq!(
        status(&f),
        PhotoStatus::Unreadable,
        "書き出しの間は置いて書かない"
    );
    f.app.session_ops.lock().unwrap().remove(&s.id);
    reopen(&f);
    assert_ne!(status(&f), PhotoStatus::Unreadable, "終われば置く");
    cleanup(f);
}

/// G-11 が書き出しの間に呼び続ける書き出しの結果は、作業を読むだけで書かない（書き出しが同じ写真の記録に済みの印を
/// 書くので、読んだ古い記録で上書きしない。段1設計 決め171、段2設計 IB6）。
#[test]
fn export_result_does_not_write_the_session() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    let a = photo_jpeg(&f.root.join("photos"), "a.jpg", 64, 48);
    let s = sns_session(&f, vec![a.clone()], None, "夏");
    let record = f.app.sessions().dir_of(&s.id).join("photos").join("0.json");
    let before = std::fs::read(&record).unwrap();
    // 中身は同じまま時刻だけを変える（`Sessions::open` は「触れた」写真の記録を書き直す）
    std::fs::File::options()
        .write(true)
        .open(&a)
        .unwrap()
        .set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(120))
        .unwrap();
    exporting::export_result(&f.app, &s.id).unwrap();
    // 大きなバイト列を誤りの文に並べない（`assert!` で見る）
    let after = std::fs::read(&record).unwrap();
    assert!(after == before, "書き出しの結果は写真の記録を書かない");
    cleanup(f);
}

/// 段1設計 決め172 (C)（第4章 11.7）：閉じる時の保存は、書き出しが動いている作業の表の写し（書き出しが記録に書いた
/// 済みの印の無い写し）を書かない。
#[test]
fn close_does_not_write_a_session_whose_export_runs() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    let a = photo_jpeg(&f.root.join("photos"), "a.jpg", 64, 48);
    let s = sns_session(&f, vec![a], None, "夏");
    exporting::open_session(&f.app, &s.id).unwrap();
    assert!(f.app.open_sessions.lock().unwrap().contains_key(&s.id));
    f.app
        .session_ops
        .lock()
        .unwrap()
        .insert(s.id, crate::LongOp::Export);
    // 書き出しが区切りで記録に書いた済みの印（表の写しには無い）
    let sessions = f.app.sessions();
    let mut disk = sessions.load(&s.id).unwrap();
    let preset = disk.export_presets[0].id.clone();
    disk.photos[0].exports.push(core_work::model::ExportRecord {
        preset,
        work_id: "W".into(),
        output_sha256: "00".repeat(32),
        at: "2026-12-17T00:00:00Z".into(),
    });
    sessions.autosave(&mut disk, &[0]).unwrap();
    let dir = sessions.dir_of(&s.id);
    let read = || {
        (
            std::fs::read(dir.join("work.json")).unwrap(),
            std::fs::read(dir.join("snapshot.json")).unwrap(),
        )
    };
    let before = read();
    Startup::on_close(&f.app).unwrap();
    // 大きなバイト列を誤りの文に並べない（`assert!` で見る）
    assert!(
        read() == before,
        "閉じる時に書き出しの間の作業の写しを書いた"
    );
    f.app.session_ops.lock().unwrap().clear();
    cleanup(f);
}

/// 段1設計 決め172 (B)（第9章 DD-9-5）：書き出し・自動配置・登録・控え（利用者・裏）の途中は、閉じる時に入れ替えない。
/// 入れ替える時は先に次の起動の印を書く（(A) の GA1。入れ替えの途中で止まっても次の起動で入れ替える）。
#[test]
fn close_swaps_the_update_only_when_no_long_process_runs() {
    use std::sync::atomic::Ordering;
    let f = fx();
    let u = Updater::new(&f.app);
    // 置いた物（`updater_offline_check_and_staged_flow` と同じ手順）
    let dir = f.app.paths.cache_dir().join("update");
    std::fs::create_dir_all(&dir).unwrap();
    let content = b"new version bytes".to_vec();
    let path = dir.join("0.2.0-app.AppImage");
    std::fs::write(&path, &content).unwrap();
    let staged = Staged {
        version: "0.2.0".into(),
        path,
        sha256: core_common::hash::hex(&core_common::hash::sha256(&content)),
        signature: minisign::sign(
            &f.update_key,
            KEY_ID,
            &content,
            "timestamp:1\tfile:app.AppImage\tversion:0.2.0",
        ),
        verified: false,
    };
    u.verify(&staged).unwrap();
    assert!(u.staged().is_some());
    let flags = [
        &f.app.export_running,
        &f.app.auto_place_running,
        &f.app.registering,
        &f.app.backup_user_active,
        &f.app.backup_bg_running,
    ];
    // 閉じる時の流れは長い処理を止めて待つ（決め173 (D)）ので、待ちが切れて処理が残った形を待ちの後の口で見る
    for (i, flag) in flags.iter().enumerate() {
        flag.store(true, Ordering::SeqCst);
        let swap = Startup::close_after_wait(&f.app).unwrap();
        flag.store(false, Ordering::SeqCst);
        assert!(!swap, "長い処理（{i} 番目の印）の途中は入れ替えない");
        assert!(!u.pending_marker().exists());
    }
    assert!(Startup::on_close(&f.app).unwrap());
    assert!(
        u.pending_marker().exists(),
        "入れ替えの前に次の起動の印を書く"
    );
    cleanup(f);
}

/// 偽の長い処理：印を立て、取り消しを頼まれたら区切り（200ms）の後に下ろす（10秒で諦める）。
fn fake_long_process(
    flag: &'static str,
    app: &std::sync::Arc<crate::App>,
) -> std::thread::JoinHandle<()> {
    use std::sync::atomic::Ordering;
    let cancel = core_common::progress::Cancel::new();
    let (raised, slot) = match flag {
        "export" => (&app.export_running, &app.cancel),
        _ => (&app.auto_place_running, &app.auto_place_cancel),
    };
    raised.store(true, Ordering::SeqCst);
    *slot.lock().unwrap() = cancel.clone();
    let app = app.clone();
    std::thread::spawn(move || {
        for _ in 0..1000 {
            if cancel.is_requested() {
                std::thread::sleep(std::time::Duration::from_millis(200));
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let raised = match flag {
            "export" => &app.export_running,
            _ => &app.auto_place_running,
        };
        raised.store(false, Ordering::SeqCst);
    })
}

/// 段1設計 決め173 (D)（第1章 10.5）：閉じる時の流れは、長い処理に取り消しを頼み、区切りで止まるまで待ってから
/// 保存する（工程の終わりで写真の途中で止めて、書き出し先に書きかけを残さない）。
#[test]
fn close_stops_long_processes_before_saving() {
    use std::sync::atomic::Ordering;
    let f = fx();
    Startup::run(&f.app).unwrap();
    let worker = fake_long_process("export", &f.app);
    Startup::on_close(&f.app).unwrap();
    let still = f.app.export_running.load(Ordering::SeqCst);
    worker.join().unwrap();
    assert!(!still, "閉じる時の流れが長い処理の止まりを待たなかった");
    cleanup(f);
}

/// 段1設計 決め173 (D)：利用者の長い処理（書き出し・自動配置・登録・利用者の控え・原本を探す）の途中の閉じるは、画面に
/// 確かめを頼む（`close_blocked`）。「止めて閉じる」（`confirm_close`）の後と、裏の控えだけの時は頼まない。
#[test]
fn close_asks_while_a_user_process_runs() {
    use std::sync::atomic::Ordering;
    let f = fx();
    assert!(
        !Startup::close_requested(&f.app),
        "処理の無い閉じるは確かめない"
    );
    f.app.backup_bg_running.store(true, Ordering::SeqCst);
    assert!(
        !Startup::close_requested(&f.app),
        "裏の控えだけなら確かめない"
    );
    f.app.backup_bg_running.store(false, Ordering::SeqCst);
    f.sink.take();
    for flag in [
        &f.app.export_running,
        &f.app.auto_place_running,
        &f.app.registering,
        &f.app.backup_user_active,
        &f.app.finding_originals,
    ] {
        flag.store(true, Ordering::SeqCst);
        let asked = Startup::close_requested(&f.app);
        flag.store(false, Ordering::SeqCst);
        assert!(asked, "利用者の長い処理の途中は確かめる");
    }
    let blocked = f
        .sink
        .take()
        .iter()
        .filter(|e| matches!(e, Ev::CloseBlocked {}))
        .count();
    assert_eq!(blocked, 5);
    f.app.export_running.store(true, Ordering::SeqCst);
    settings::confirm_close(&f.app);
    fixture("confirm_close", &());
    let asked = Startup::close_requested(&f.app);
    f.app.export_running.store(false, Ordering::SeqCst);
    assert!(!asked, "止めて閉じるを選んだ後は確かめない");
    cleanup(f);
}

/// 段1設計 決め173 (F)：OS の終了の流れも、長い処理に取り消しを頼み、区切りで止まるのを短く待ってから保存する。
#[test]
fn os_exit_stops_long_processes() {
    use std::sync::atomic::Ordering;
    let f = fx();
    Startup::run(&f.app).unwrap();
    let worker = fake_long_process("autoplace", &f.app);
    Startup::on_os_exit(&f.app).unwrap();
    let still = f.app.auto_place_running.load(Ordering::SeqCst);
    worker.join().unwrap();
    assert!(!still, "OS の終了の流れが長い処理の止まりを待たなかった");
    cleanup(f);
}

/// 段1設計 決め57（ui の UF21）：表にある作業でも、開くたびに欠けた写真を返す。
#[test]
fn open_session_reports_missing_photos_every_time() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    let dir = f.root.join("photos");
    let a = photo_jpeg(&dir, "a.jpg", 64, 48);
    let b = photo_jpeg(&dir, "b.jpg", 64, 48);
    let s = sns_session(&f, vec![a.clone(), b], None, "夏");
    std::fs::remove_file(&a).unwrap();
    assert_eq!(
        exporting::open_session(&f.app, &s.id).unwrap().missing,
        vec![0]
    );
    assert_eq!(
        exporting::open_session(&f.app, &s.id).unwrap().missing,
        vec![0],
        "2度目も"
    );
    cleanup(f);
}

/// 段1設計 決め54：別名で保存は開いている写しを新しいテンプレートにし、表と履歴の対象を移す。名前の空は INP-024。
#[test]
fn save_template_as_moves_the_open_copy_and_history() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    let t = editor::templates_create(&f.app).unwrap();
    let target = editor::EditTarget::Template { id: t.id };
    editor::open_edit(&f.app, &target).unwrap();
    editor::apply_edit(
        &f.app,
        &target,
        &core_work::EditOp::SetBlockRotation {
            block: t.blocks[0].id.clone(),
            rotation: 10.0,
        },
    )
    .unwrap();
    let e = editor::save_template_as(&f.app, &t.id, "  ").unwrap_err();
    assert_eq!(e.number, 24);
    let n = editor::save_template_as(&f.app, &t.id, "別名").unwrap();
    fixture("save_template_as", &n);
    assert_ne!(n.id, t.id);
    assert_eq!(n.blocks[0].rotation, 10.0);
    let orig = editor::templates_list(&f.app)
        .into_iter()
        .find(|x| x.id == t.id)
        .unwrap();
    assert_eq!(
        orig.blocks[0].rotation, t.blocks[0].rotation,
        "元は確定した版"
    );
    let nt = editor::EditTarget::Template { id: n.id };
    assert_eq!(editor::history(&f.app, &nt).len(), 1, "履歴は新しい方へ");
    assert!(editor::history(&f.app, &target).is_empty());
    cleanup(f);
}

/// 段1設計 決め59：開いている文書はテンプレートの下書き（確定した一覧とは別）と、写真の範囲のその写真だけの層。
#[test]
fn edit_document_returns_the_open_draft_and_photo_layers() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    let t = editor::templates_create(&f.app).unwrap();
    let target = editor::EditTarget::Template { id: t.id };
    editor::open_edit(&f.app, &target).unwrap();
    editor::apply_edit(
        &f.app,
        &target,
        &core_work::EditOp::SetBlockRotation {
            block: t.blocks[0].id.clone(),
            rotation: 12.0,
        },
    )
    .unwrap();
    let d = editor::edit_document(&f.app, &target).unwrap();
    fixture("edit_document", &d);
    assert_eq!(d.template.blocks[0].rotation, 12.0, "下書き");
    assert!(d
        .inserts
        .iter()
        .any(|i| i.name == "handle" && i.value.is_some()));
    let a = photo_jpeg(&f.root.join("photos"), "a.jpg", 64, 48);
    let s = sns_session(&f, vec![a], None, "夏");
    let pt = editor::EditTarget::Session {
        id: s.id,
        photo: Some(0),
    };
    let doc = editor::edit_document(&f.app, &pt).unwrap();
    let mut layer = doc.template.blocks[0].layers[0].clone();
    layer.id = "only-here".into();
    editor::apply_edit(
        &f.app,
        &pt,
        &core_work::EditOp::AddLayer {
            block: doc.template.blocks[0].id.clone(),
            layer,
        },
    )
    .unwrap();
    let doc2 = editor::edit_document(&f.app, &pt).unwrap();
    assert_eq!(doc2.photo_only, vec!["only-here".to_string()]);
    cleanup(f);
}

/// 段1設計 決め61：持ち込みのフォントは素材の置き場に置き、開き直しても読む。書式の SHA-256 は読み込んだ同梱でない
/// フォントの物だけ（INP-024）。使えばテンプレートに種類フォントの行が入る。
#[test]
fn imported_fonts_survive_restart_and_are_checked() {
    use core_render::style::FontRefSpec;
    let f = fx();
    Startup::run(&f.app).unwrap();
    // 試験の素材のパスは `..` を含み範囲の外（INP-020）なので、試験の根に写して選ぶ
    let src = f.root.join("ZenMaruGothic-Regular.ttf");
    std::fs::copy(
        assets().join("fonts/zen-maru-gothic/ZenMaruGothic-Regular.ttf"),
        &src,
    )
    .unwrap();
    pick(&f.app, &src);
    let fam = editor::import_font(&f.app, &src).unwrap();
    let list = editor::fonts_list(&f.app);
    fixture("fonts_list", &list);
    let imp = list.iter().find(|x| x.family == fam).unwrap().clone();
    assert!(!imp.bundled);
    let g = build_with(BuildOpts {
        root: Some(f.root.clone()),
        ..Default::default()
    });
    assert!(
        editor::fonts_list(&g.app)
            .iter()
            .any(|x| x.sha256 == imp.sha256),
        "開き直しても読む"
    );
    drop(g);
    let t = editor::templates_create(&f.app).unwrap();
    let target = editor::EditTarget::Template { id: t.id };
    editor::open_edit(&f.app, &target).unwrap();
    let layer = t.blocks[0].layers[0].id.clone();
    let core_render::snapshot::LayerKind::Text { text } = &t.blocks[0].layers[0].kind else {
        panic!("文字の層")
    };
    let mut style = text.style.clone();
    style.fonts = vec![FontRefSpec {
        name: "誰か".into(),
        sha256: Some("00".repeat(32)),
    }];
    let e = editor::apply_edit(
        &f.app,
        &target,
        &core_work::EditOp::SetStyle {
            layer: layer.clone(),
            style: style.clone(),
        },
    )
    .unwrap_err();
    assert_eq!(e.number, 24);
    style.fonts = vec![FontRefSpec {
        name: fam,
        sha256: Some(imp.sha256.clone()),
    }];
    editor::apply_edit(
        &f.app,
        &target,
        &core_work::EditOp::SetStyle { layer, style },
    )
    .unwrap();
    let d = editor::edit_document(&f.app, &target).unwrap();
    assert!(d.template.assets.iter().any(|a| a.sha256 == imp.sha256));
    cleanup(f);
}

/// 段1設計 決め62：写真から拾う色は元の写真の点のまわりの平均（sRGB）。写真の外は INP-024。
#[test]
fn pick_color_reads_the_photo() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    let a = photo_jpeg(&f.root.join("photos"), "a.jpg", 64, 48);
    let s = sns_session(&f, vec![a], None, "夏");
    let target = editor::EditTarget::Session {
        id: s.id,
        photo: Some(0),
    };
    let v = core_work::editor::Viewport {
        width: 64,
        height: 48,
        scale: 1.0,
        origin: (0, 0),
    };
    let dark = editor::pick_color(&f.app, &target, &v, None, 4.0, 4.0).unwrap();
    let bright = editor::pick_color(&f.app, &target, &v, None, 60.0, 40.0).unwrap();
    fixture("pick_color", &dark);
    let lum = |c: &str| -> u32 {
        (1..7)
            .step_by(2)
            .map(|i| u32::from_str_radix(&c[i..i + 2], 16).unwrap())
            .sum()
    };
    assert!(dark.starts_with('#') && dark.len() == 7);
    assert!(lum(&dark) < lum(&bright), "{dark} {bright}");
    let e = editor::pick_color(&f.app, &target, &v, None, 99.0, 1.0).unwrap_err();
    assert_eq!(e.number, 24);
    cleanup(f);
}

/// 段1設計 決め63・64：1枚の書き出しは G-08 の選びを作業に入れる。型を選ばなければ設定の既定の型。既定の
/// テンプレートは初回は「名前だけ」。
#[test]
fn configure_session_and_defaults_follow_the_settings() {
    use core_work::presets::PresetId;
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    let id = exporting::default_template_id(&f.app).unwrap();
    fixture("default_template_id", &id);
    let names: Vec<(uuid::Uuid, String)> = editor::templates_list(&f.app)
        .into_iter()
        .map(|t| (t.id, t.name))
        .collect();
    assert_eq!(names.iter().find(|(i, _)| *i == id).unwrap().1, "名前だけ");
    f.app
        .settings
        .set("export.default_preset", json!("instagram"))
        .unwrap();
    let dir = f.root.join("photos");
    let a = photo_jpeg(&dir, "a.jpg", 64, 48);
    let s = sns_session(&f, vec![a], None, "夏");
    assert_eq!(
        s.presets,
        vec![PresetId::Instagram],
        "型を選ばなければ設定の既定"
    );
    let out = f.root.join("out");
    std::fs::create_dir_all(&out).unwrap();
    pick(&f.app, &out);
    let v = exporting::configure_session(
        &f.app,
        &s.id,
        &exporting::CreateSessionInput {
            name: "撮影".into(),
            photos: vec![],
            template_id: s.template_id,
            purpose: exporting::Purpose::Sns,
            shoot: Some("秋".into()),
            id_in_filename: true,
            presets: vec![PresetId::Pixiv],
            coholder: None,
            grant_id: None,
            dest: Some(out),
            editing: false,
            role: None,
        },
    )
    .unwrap();
    fixture("configure_session", &v);
    assert_eq!(v.presets, vec![PresetId::Pixiv]);
    cleanup(f);
}

/// 段1設計 決め70（ui の決め71）：作る口が段を決め（G-08 は一括適用、G-25 の「写真を開く」は写真の選択、その1枚の
/// 書き出しの設定で一括適用）、確かめた書き出し先を作業に記録する（段2設計 項18）。
#[test]
fn sessions_record_stage_and_dest() {
    use core_work::model::Stage;
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    let dir = f.root.join("photos");
    let a = photo_jpeg(&dir, "a.jpg", 64, 48);
    let abs = |p: &Path| std::path::absolute(p).unwrap();
    // G-08 の「次へ」：書き出し先を渡さなければ写真の既定（写真のフォルダーの親）
    let s = sns_session(&f, vec![a.clone()], None, "夏");
    assert_eq!(s.stage, Stage::Apply);
    assert_eq!(s.dest, Some(abs(&f.root)));
    let t = editor::templates_create(&f.app).unwrap();
    let input = |editing: bool, dest: Option<PathBuf>| exporting::CreateSessionInput {
        name: "a.jpg".into(),
        photos: vec![a.clone()],
        template_id: t.id,
        purpose: exporting::Purpose::Sns,
        shoot: None,
        id_in_filename: true,
        presets: vec![],
        coholder: None,
        grant_id: None,
        dest,
        editing,
        role: None,
    };
    let e = exporting::create_session(&f.app, &input(true, None)).unwrap();
    assert_eq!(e.stage, Stage::Photos, "G-25 の「写真を開く」は写真の選択");
    let out = f.root.join("out");
    std::fs::create_dir_all(&out).unwrap();
    let v = exporting::configure_session(&f.app, &e.id, &input(false, Some(out.clone()))).unwrap();
    assert_eq!(v.stage, Stage::Apply, "1枚の書き出しの設定で一括適用");
    assert_eq!(v.dest, Some(abs(&out)), "G-08 の選びに替わる（DC16）");
    let reopened = exporting::open_session(&f.app, &e.id).unwrap();
    assert_eq!(
        (reopened.stage, reopened.dest),
        (Stage::Apply, Some(abs(&out)))
    );
    cleanup(f);
}

/// 段2設計 項18・AU16：再起動の後は選んだ書き出し先が範囲に無い。作業を開くと記録の書き出し先を範囲に足す。
#[test]
fn reopened_session_allows_its_dest() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    let a = photo_jpeg(&f.root.join("photos"), "a.jpg", 64, 48);
    let outside = tempdir();
    pick(&f.app, &outside);
    let t = editor::templates_create(&f.app).unwrap();
    let s = exporting::create_session(
        &f.app,
        &exporting::CreateSessionInput {
            name: "撮影".into(),
            photos: vec![a],
            template_id: t.id,
            purpose: exporting::Purpose::Sns,
            shoot: None,
            id_in_filename: true,
            presets: vec![],
            coholder: None,
            grant_id: None,
            dest: Some(outside.clone()),
            editing: false,
            role: None,
        },
    )
    .unwrap();
    let root = f.root.clone();
    drop(f);
    let g = build_with(BuildOpts {
        root: Some(root),
        ..Default::default()
    });
    Startup::run(&g.app).unwrap();
    assert_eq!(
        Guard::scope(&g.app, &outside).unwrap_err().number_text(),
        "INP-020",
        "開く前は範囲に無い"
    );
    let v = exporting::open_session(&g.app, &s.id).unwrap();
    assert!(!v.read_only);
    assert_eq!(v.dest, Some(std::path::absolute(&outside).unwrap()));
    assert!(Guard::scope(&g.app, &outside).is_ok(), "開く時に足す");
    let _ = std::fs::remove_dir_all(&outside);
    cleanup(g);
}

/// 段1設計 決め65：自分で決める型は名前（空・同梱の名・自前の名との重なり）、長辺、形式を確かめて足す。
#[test]
fn save_custom_preset_checks_the_name_and_size() {
    use core_work::presets::{ExportPreset, OutputFormat, PresetId};
    let f = fx();
    Startup::run(&f.app).unwrap();
    let p = |name: &str, edge: Option<u32>, format: Option<OutputFormat>| ExportPreset {
        id: PresetId::Custom(name.into()),
        long_edge: edge,
        width: None,
        format,
        max_bytes: None,
        aspect_range: None,
        quality_floor: 80,
    };
    let list =
        exporting::save_custom_preset(&f.app, &p("ブログ", Some(1600), Some(OutputFormat::Jpeg)))
            .unwrap();
    fixture("save_custom_preset", &list);
    assert!(list
        .iter()
        .any(|x| x.id == PresetId::Custom("ブログ".into())));
    for bad in [
        p(" ブログ ", Some(1600), Some(OutputFormat::Jpeg)),
        p("X", None, Some(OutputFormat::Png)),
        p("", None, Some(OutputFormat::Png)),
        p("原寸", Some(0), Some(OutputFormat::Png)),
        p("形式なし", Some(800), None),
    ] {
        let e = exporting::save_custom_preset(&f.app, &bad).unwrap_err();
        assert_eq!(e.number, 24, "{bad:?}");
    }
    cleanup(f);
}

/// 段1設計 決め66：QR の画像を読んでアプリの URL の字句を返す（種類は受ける命令が確かめる）。
#[test]
fn decode_qr_image_reads_an_app_url() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    let url = core_common::url::AppUrl::Link {
        device_pubkey: [7u8; 32],
        nonce: [9u8; 16],
    };
    let code = core_common::qr::encode(&url).unwrap();
    let (scale, quiet) = (4u32, 4u32);
    let side = (code.width + quiet * 2) * scale;
    let mut rgb = vec![255u8; (side * side * 3) as usize];
    for y in 0..code.width {
        for x in 0..code.width {
            if code.modules[(y * code.width + x) as usize] {
                for dy in 0..scale {
                    for dx in 0..scale {
                        let px = (x + quiet) * scale + dx;
                        let py = (y + quiet) * scale + dy;
                        let i = ((py * side + px) * 3) as usize;
                        rgb[i..i + 3].copy_from_slice(&[0, 0, 0]);
                    }
                }
            }
        }
    }
    let bytes = core_image::encode::Encoder::encode(
        &core_image::image::Image::new_rgb8(side, side, rgb),
        core_image::Format::Png,
        &core_image::encode::EncodeSettings::for_social(),
        None,
    )
    .unwrap();
    let path = f.root.join("qr.png");
    std::fs::write(&path, bytes).unwrap();
    pick(&f.app, &path);
    let text = os::decode_qr_image(&f.app, &path).unwrap();
    fixture("decode_qr_image", &text);
    assert_eq!(text, url.to_url());
    cleanup(f);
}

/// 段1設計 決め111（(32a)。第1章 10.10「読む画像は PNG・JPEG、20MB・縦横8,000画素まで（10.6）」）：QR の画像は画素を
/// 読む前に形式・大きさ・辺を確かめる。
#[test]
fn decode_qr_image_checks_format_size_and_side() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    let is = |e: &core_common::error::Event, n: u16| {
        e.category == core_common::error::Category::IMG && e.number == n
    };
    // 同じ形の QR を TIFF に描くと形式で断る（直す前は読めてしまう）
    let url = core_common::url::AppUrl::Link {
        device_pubkey: [7u8; 32],
        nonce: [9u8; 16],
    };
    let code = core_common::qr::encode(&url).unwrap();
    let (scale, quiet) = (4u32, 4u32);
    let side = (code.width + quiet * 2) * scale;
    let mut rgb = vec![255u8; (side * side * 3) as usize];
    for y in 0..code.width {
        for x in 0..code.width {
            if code.modules[(y * code.width + x) as usize] {
                for dy in 0..scale {
                    for dx in 0..scale {
                        let px = (x + quiet) * scale + dx;
                        let py = (y + quiet) * scale + dy;
                        let i = ((py * side + px) * 3) as usize;
                        rgb[i..i + 3].copy_from_slice(&[0, 0, 0]);
                    }
                }
            }
        }
    }
    let enc = |w: u32, h: u32, px: Vec<u8>, fmt: core_image::Format| {
        core_image::encode::Encoder::encode(
            &core_image::image::Image::new_rgb8(w, h, px),
            fmt,
            &core_image::encode::EncodeSettings::for_social(),
            None,
        )
        .unwrap()
    };
    let tif = f.root.join("qr.tif");
    std::fs::write(&tif, enc(side, side, rgb, core_image::Format::Tiff)).unwrap();
    pick(&f.app, &tif);
    let e = os::decode_qr_image(&f.app, &tif).unwrap_err();
    assert!(is(&e, 6), "{}", e.number_text());
    // 横 8,001 画素の PNG は辺で断る（直す前は QR が無い INP-008）
    let wide = f.root.join("wide.png");
    let white = vec![255u8; 8001 * 4 * 3];
    std::fs::write(&wide, enc(8001, 4, white, core_image::Format::Png)).unwrap();
    pick(&f.app, &wide);
    let e = os::decode_qr_image(&f.app, &wide).unwrap_err();
    assert!(is(&e, 4), "{}", e.number_text());
    // 回復の鍵の QR を読む口も同じ上限（読む口は1つ。段2設計 CL73）
    let e = backup::decode_recovery_qr(&f.app, &tif).unwrap_err();
    assert!(is(&e, 6), "{}", e.number_text());
    let e = backup::decode_recovery_qr(&f.app, &wide).unwrap_err();
    assert!(is(&e, 4), "{}", e.number_text());
    // 21MB の .png は大きさで断る
    let big = f.root.join("big.png");
    std::fs::write(&big, vec![0u8; 21 * 1024 * 1024]).unwrap();
    pick(&f.app, &big);
    let e = os::decode_qr_image(&f.app, &big).unwrap_err();
    assert!(is(&e, 3), "{}", e.number_text());
    cleanup(f);
}

/// 段1設計 決め67：作品の識別番号から、書き出した作業を写真の記録で引く。
#[test]
fn session_of_work_finds_the_session() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    let a = photo_jpeg(&f.root.join("photos"), "a.jpg", 64, 48);
    let s = sns_session(&f, vec![a], None, "夏");
    exporting::with_session(&f.app, &s.id, |x| {
        x.photos[0].exports.push(core_work::model::ExportRecord {
            preset: core_work::presets::PresetId::X,
            work_id: "W-0001".into(),
            output_sha256: "00".repeat(32),
            at: "2026-12-11T00:00:00Z".into(),
        });
        f.app.sessions().autosave(x, &[0])
    })
    .unwrap();
    let found = works::session_of_work(&f.app, "W-0001");
    fixture("session_of_work", &found);
    assert_eq!(found, Some(s.id));
    assert_eq!(works::session_of_work(&f.app, "W-9999"), None);
    assert!(works::work_thumbnail(&f.app, "W-9999").is_none());
    // ホームの行は索引で書き出した枚数を数え、縮小の画像はキャッシュに有る時だけ（段2設計 DC13）
    let row = |f: &Fx| {
        home::home_summary(&f.app)
            .sessions_in_progress
            .into_iter()
            .find(|b| b.id == s.id)
            .unwrap()
    };
    assert_eq!(row(&f).exported, 1);
    editor::grid_thumbnail(&f.app, &s.id, 0).unwrap();
    assert!(row(&f).thumb.is_some_and(|p| p.is_file()));
    cleanup(f);
}

/// 段1設計 決め60：VEX の行は動いている版の葉で区分を決め、理由と直した版を添える（第11章 5.3）。
#[test]
fn vex_rows_mark_the_running_version() {
    use crate::notices::{vex_rows, VexStatus};
    let doc = json!({
        "document": {"category": "csaf_vex", "csaf_version": "2.0", "title": "t", "publisher": {}, "tracking": {}},
        "product_tree": {"branches": [{"category": "vendor", "name": "NRSD", "branches": [
            {"category": "product_name", "name": "c2pa4cosplayer", "branches": [
                {"category": "product_version", "name": "2026.12.1", "product": {"name": "a", "product_id": "P1"}},
                {"category": "product_version", "name": "2026.11.1", "product": {"name": "b", "product_id": "P0"}}
            ]}
        ]}]},
        "vulnerabilities": [
            {"cve": "CVE-2026-0001", "title": "A",
             "product_status": {"known_not_affected": ["P1"], "known_affected": ["P0"]},
             "flags": [{"label": "vulnerable_code_not_present", "product_ids": ["P1"]}]},
            {"ids": [{"system_name": "GHSA", "text": "GHSA-xxxx"}], "title": "B",
             "product_status": {"fixed": ["P1"]},
             "remediations": [{"category": "vendor_fix", "details": "2026.12.1", "product_ids": ["P1"]}]},
            {"cve": "CVE-2026-0003", "title": "C", "product_status": {"known_affected": ["P0"]}}
        ]
    });
    let rows = vex_rows(&doc, "2026.12.1");
    fixture("vex_report", &rows);
    assert_eq!(rows[0].status, VexStatus::NotAffected);
    assert_eq!(
        rows[0].reason.as_deref(),
        Some("vulnerable_code_not_present")
    );
    assert_eq!(
        (rows[1].id.as_str(), rows[1].status),
        ("GHSA-xxxx", VexStatus::Fixed)
    );
    assert_eq!(rows[1].fixed_in.as_deref(), Some("2026.12.1"));
    assert_eq!(rows[2].status, VexStatus::Unlisted, "前の版にだけ当たる");
    assert!(vex_rows(&doc, "0.0.0")
        .iter()
        .all(|r| r.status == VexStatus::Unlisted));
}

/// 段2設計 項16b：テンプレートの動かすの組は続けて1段に畳む（core-work の段2設計 項21）。
#[test]
fn template_batch_moves_coalesce() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    let t = editor::templates_create(&f.app).unwrap();
    let target = editor::EditTarget::Template { id: t.id };
    editor::open_edit(&f.app, &target).unwrap();
    let mut b2 = t.blocks[0].clone();
    b2.id = "second".into();
    for (i, l) in b2.layers.iter_mut().enumerate() {
        l.id = format!("second-{i}");
    }
    editor::apply_edit(&f.app, &target, &core_work::EditOp::AddBlock { block: b2 }).unwrap();
    let moves = |d: f32| -> Vec<core_work::EditOp> {
        [t.blocks[0].id.clone(), "second".to_string()]
            .into_iter()
            .map(|b| core_work::EditOp::SetBlockPosition {
                block: b,
                anchor: core_render::style::Anchor::BottomRight,
                inset: (d, d),
            })
            .collect()
    };
    editor::apply_edits(&f.app, &target, moves(0.03)).unwrap();
    editor::apply_edits(&f.app, &target, moves(0.04)).unwrap();
    assert_eq!(
        editor::history(&f.app, &target).len(),
        2,
        "まとまりを足す段と、畳んだ動かすの段"
    );
    cleanup(f);
}

/// 段1設計 決め100（(27A)。台帳 INP-001〜006・011 の「欄の下に理由」「打ち間違いの可能性」「例を示す」）：欄の誤りは画面の
/// 欄の名で例つき、知らないホストの番号、打った識別番号を読む命令、承認書の相手の告知コードは OS の本人の確かめの前に読み
/// 正規の表記で書く。
#[test]
fn ledger_fields_reach_the_screen() {
    use core_identity::osauth::AuthOutcome;
    use core_identity::validator::{IdentityInput, Role};
    let f = fx();
    Startup::run(&f.app).unwrap();
    // (c)(d) 欄の名・例・知らないホスト
    let v = commands::identity::validate_identity_input(
        &f.app,
        &IdentityInput {
            handle: String::new(),
            role: Some(Role::Cosplayer),
            accounts: vec![
                "https://x.com/aya".into(),
                "https://x.com/aya/status/1".into(),
                "https://example.org/me/".into(),
            ],
        },
    );
    assert!(!v.ok);
    let fields: Vec<&str> = v.errors.iter().map(|e| e.field.as_str()).collect();
    assert_eq!(fields, vec!["handle", "accounts[1]"]);
    assert_eq!(v.errors[1].number, "INP-011");
    assert_eq!(v.errors[1].example.as_deref(), Some("https://x.com/…"));
    assert_eq!(v.unknown_hosts, vec![2]);
    // fixture は seq_02 の通る答えが書く（2つの試験で同じ fixture を書かない）
    // (b) 打った識別番号
    let id = core_common::ids::WorkId::from_bits(0x1604_F408_204C_92C5).display();
    let typed = id.replace('-', "").to_lowercase();
    assert_eq!(works::check_work_id(&f.app, &typed).unwrap(), id);
    fixture("check_work_id", &id);
    let first = if id.starts_with('0') { "1" } else { "0" };
    let wrong = format!("{first}{}", &typed[1..]);
    let num = |t: &str| works::check_work_id(&f.app, t).unwrap_err().number_text();
    assert_eq!(num(&wrong), "INP-002");
    assert_eq!(num(&typed[..12]), "INP-001");
    assert_eq!(num(&format!("u{}", &typed[1..])), "INP-005");
    // (a) 承認書の相手の告知コード
    create_identity(&f);
    let out = f.root.join("out");
    let mut input = grant_input();
    input.to.notice_code = "nrsd-00000-00000-00000-00000".into();
    let doc = grants::create_grant(&f.app, &input, Some(&out)).unwrap();
    assert_eq!(
        doc.counterparty.unwrap().notice_code,
        "NRSD-00000-00000-00000-00000"
    );
    f.app
        .settings
        .set("device.identity.os_auth", json!(true))
        .unwrap();
    *f.os.verify_result.lock().unwrap() = Some(AuthOutcome::Denied);
    f.os.take();
    input.to.notice_code = "NRSD-UUUUU-UUUUU-UUUUU-UUUUU".into();
    let e = grants::create_grant(&f.app, &input, Some(&out)).unwrap_err();
    assert_eq!(e.number_text(), "INP-005");
    assert!(f.os.take().is_empty(), "OS の本人の確かめの前に断る");
    cleanup(f);
}

/// 段1設計 決め105（(28)。第8章 3.4 の確かめの表の5「最終の確かめ：日付」と、届いた包みの「確かめの日付が古い」の印）。
/// 記録 `reference/latest.json` は core-ref の試験と同じく直に書く（期限を過去に、印の日付を置く）。
#[test]
fn reference_notices_carry_dates() {
    let f = fx();
    // 参照情報の取得は同意の後だけ（第12章 DD-12-3。core-ref の `refresh` の入口）
    create_identity(&f);
    cmd_startup::record_consent(&f.app, "1", true).unwrap();
    let dir = f.app.paths.data_dir().join("reference");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("latest.json"),
        serde_json::to_vec(&json!({
            "schema": "nrsd.ref_latest/1",
            "version": 1,
            "index_sha256": "0".repeat(64),
            "reference_expiry": "2000-01-01T00:00:00Z",
            "stale_check": "2026-12-01",
        }))
        .unwrap(),
    )
    .unwrap();
    let items = notices::notices(&f.app);
    let it = items
        .iter()
        .find(|i| i.key == "notice.reference_expired")
        .expect("参照情報の古さの行");
    assert_eq!(it.detail["date"], "—", "網でまだ確かめていない");
    let about = notices::about(&f.app);
    assert_eq!(about.reference_stale_check.as_deref(), Some("2026-12-01"));
    // G-17 の上端にも同じ日付（決め105 (c)）
    let o = guidance::guidance_options(&f.app, None, None).unwrap();
    assert_eq!(o.reference_last_check, "—");
    // 帯も同じ `{date}` を渡す（取得の元が無い試験の組み立ては `Stale` の道。段2設計 CL46）
    f.sink.take();
    crate::jobs::BackgroundJobs::ref_and_update(&f.app.arc()).unwrap();
    let ev = f
        .sink
        .take()
        .into_iter()
        .find(|e| matches!(e, Ev::Notice { key, .. } if key == "notice.reference_expired"))
        .expect("帯の知らせ");
    let v = serde_json::to_value(&ev).unwrap();
    assert_eq!(v["args"], json!({"date": {"Text": "—"}}));
    cleanup(f);
}

/// 段1設計 決め103（(27D)）：書き出しの失敗の行に誤りの引数の字（読み戻しのどの確かめか。core-sign の決め57）。
#[test]
fn export_failure_view_keeps_the_reason() {
    use core_common::error::{Arg, Category, Event};
    use core_sign::exporter::{ExportFailure, Stage};
    let mut ev = Event::new(Category::SIG, 6);
    ev.args.push(Arg::Text("watermark".into()));
    let id = uuid::Uuid::now_v7();
    let preset = core_work::presets::PresetId::X;
    let v = exporting::failure_view(
        id,
        0,
        &preset,
        &ExportFailure {
            stage: Stage::Readback,
            event: ev,
        },
    );
    assert_eq!(v.number, "SIG-006");
    assert_eq!(v.detail.as_deref(), Some("watermark"));
    let plain = exporting::failure_view(
        id,
        0,
        &preset,
        &ExportFailure {
            stage: Stage::Readback,
            event: Event::new(Category::SIG, 6),
        },
    );
    assert_eq!(plain.detail, None);
}

/// 段1設計 決め102（(27C)。第9章 4.1 の段2「ミラーでも3回続けて失敗したら」）：取得先ごとに3回で回し、全部の取得先が
/// 3回ずつ続いたら諦める。成功で数が消える。
#[test]
fn update_failure_counts_per_source() {
    use crate::updater::{Next, UpdateStatus};
    let mut s = UpdateStatus::default();
    let srcs = vec!["https://a/".to_string(), "https://b/".to_string()];
    assert_eq!(
        s.on_failure("https://a/", &srcs),
        Next::Retry { rotate: false }
    );
    assert_eq!(
        s.on_failure("https://a/", &srcs),
        Next::Retry { rotate: false }
    );
    assert_eq!(
        s.on_failure("https://a/", &srcs),
        Next::Retry { rotate: true }
    );
    assert_eq!(
        s.on_failure("https://b/", &srcs),
        Next::Retry { rotate: false }
    );
    assert_eq!(
        s.on_failure("https://b/", &srcs),
        Next::Retry { rotate: false }
    );
    assert_eq!(s.on_failure("https://b/", &srcs), Next::GiveUp);
    assert_eq!(s.failed.as_deref(), Some("UPD-002"));
    assert!(s.failures.is_empty());
    s.on_failure("https://a/", &srcs);
    s.on_success();
    assert!(s.failures.is_empty() && s.failed.is_none());
}

/// 段1設計 決め102（(27C)。台帳 UPD-001〜003・STO-002）：検証に通らない配布物は捨てて知らせ、取得の失敗は NET で
/// 取り直しに回し、状態は G-21 の行になる。退けた記録は帯と G-21 に出る。
#[test]
fn update_and_set_aside_notices() {
    use crate::updater::{Available, Updater};
    let bytes = b"distributable".to_vec();
    let base = serve_site(vec![Route {
        path: "/dist.bin".into(),
        status: 200,
        headers: vec![],
        body: bytes.clone(),
    }]);
    let f = build_with(BuildOpts {
        online: true,
        site_base: Some(base.clone()),
        ..Default::default()
    });
    let av = |path: &str| Available {
        version: semver::Version::new(9, 9, 9),
        url: format!("{base}{path}"),
        sha256: core_common::hash::hex(&core_common::hash::sha256(&bytes)),
        length: bytes.len() as u64,
        signature: "not a minisign signature".into(),
        notes: String::new(),
        source: url::Url::parse(&format!("{base}/")).unwrap(),
        manifest: Vec::new(),
        tuf: Default::default(),
    };
    let key_in = |evs: &[Ev], k: &str| {
        evs.iter()
            .any(|e| matches!(e, Ev::Notice { key, .. } if key == k))
    };
    let keys = |f: &Fx| -> Vec<String> {
        notices::notices(&f.app)
            .into_iter()
            .map(|i| i.key)
            .collect()
    };
    let u = Updater::new(&f.app);
    // 検証に通らない：取ったファイルを捨て、記録に残して知らせる（UPD-003）
    f.sink.take();
    u.attempt(&av("/dist.bin")).unwrap();
    assert_eq!(
        f.app.update_status.lock().unwrap().failed.as_deref(),
        Some("UPD-003")
    );
    assert!(key_in(&f.sink.take(), "notice.update_unverified"));
    assert!(!f
        .app
        .paths
        .cache_dir()
        .join("update")
        .join("9.9.9-dist.bin")
        .exists());
    assert!(keys(&f).contains(&"notice.update_unverified".to_string()));
    // 取得の失敗（404）は NET で返して取り直しに回す。数は取得先ごと
    let e = u.attempt(&av("/missing.bin")).unwrap_err();
    assert_eq!(e.category, core_common::error::Category::NET);
    assert_eq!(
        f.app
            .update_status
            .lock()
            .unwrap()
            .failures
            .values()
            .sum::<u32>(),
        1
    );
    assert!(f.app.update_status.lock().unwrap().preparing.is_none());
    // 準備中と待ちの理由は G-21 の行
    {
        let mut st = f.app.update_status.lock().unwrap();
        st.preparing = Some("9.9.9".into());
        st.waiting = Some("metered".into());
    }
    let k = keys(&f);
    assert!(k.contains(&"notice.update_preparing".to_string()));
    assert!(k.contains(&"notice.update_waiting_metered".to_string()));
    // 退けた記録（台帳 STO-002「知らせる」）
    let p = f.app.paths.data_dir().join("broken.json");
    std::fs::write(&p, b"{").unwrap();
    core_common::atomic::set_aside(&p).unwrap();
    f.sink.take();
    let items = notices::notices(&f.app);
    let it = items
        .iter()
        .find(|i| i.key == "notice.records_set_aside")
        .expect("退けた記録の行");
    assert_eq!(it.detail["n"], 1);
    assert!(key_in(&f.sink.take(), "notice.records_set_aside"));
    cleanup(f);
}

/// 段1設計 決め112（(33b-1)。第8章 5.5「一時の場所に控えの大きさの2倍の空きがある時だけ行い、無ければ知らせる」）：
/// 空きの不足（BAK-008）は確かめに通らない帯でなく、空きの帯。
#[test]
fn verify_notice_key_tells_space_from_failure() {
    use crate::jobs::verify_notice_key as key;
    assert_eq!(key(Some("BAK-008")), "notice.backup_verify_space");
    assert_eq!(key(Some("BAK-011")), "notice.backup_verify_failed");
    assert_eq!(key(None), "notice.backup_verify_failed");
}

/// 段1設計 決め113（(33b-2)。第4章 11.5：前回が正しく閉じられなければ、最後に保存した作業と、確定していないテンプレートの
/// 下書き（8.2）を並べて続きから開く）。
#[test]
fn template_drafts_lists_unconfirmed_drafts() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    let t = editor::templates_create(&f.app).unwrap();
    assert!(home::template_drafts(&f.app).is_empty());
    // 編集を1つ当てると下書きとして自動で保存される（第4章 8.2）
    let target = editor::EditTarget::Template { id: t.id };
    editor::open_edit(&f.app, &target).unwrap();
    editor::apply_edit(
        &f.app,
        &target,
        &core_work::EditOp::SetBlockRotation {
            block: t.blocks[0].id.clone(),
            rotation: 5.0,
        },
    )
    .unwrap();
    let drafts = home::template_drafts(&f.app);
    fixture("template_drafts", &drafts);
    assert_eq!(drafts.len(), 1);
    assert_eq!(drafts[0].id, t.id);
    assert_eq!(drafts[0].name, t.name);
    // 確定すると下書きは消える（core-work の templates.rs の `save`）
    editor::save_template(&f.app, &t.id).unwrap();
    assert!(home::template_drafts(&f.app).is_empty());
    cleanup(f);
}

/// 段1設計 決め114（(33b-3)。第10章 3.7「対応外の CPU」：対応する機械の条件（第11章 3.1）を示して終了する）。言語は OS の
/// 言語（第10章 5 の既定）。文言のファイルが無ければ3言語の1行。
#[test]
fn cpu_message_uses_the_os_language_and_the_condition() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../i18n");
    let ja = Startup::cpu_message(&dir, Some("ja-JP"));
    // 要件は x86-64-v2（決め145）：当たる世代の始まり（Intel の Nehalem）を示す
    assert!(
        ja.contains("対応していません") && ja.contains("x86-64-v2") && ja.contains("Nehalem"),
        "{ja}"
    );
    let zh = Startup::cpu_message(&dir, Some("zh_CN.UTF-8"));
    assert!(
        zh.contains("不受支持") && zh.contains("x86-64-v2") && zh.contains("Nehalem"),
        "{zh}"
    );
    let en = Startup::cpu_message(&dir, None);
    assert!(
        en.contains("not supported") && en.contains("x86-64-v2") && en.contains("Nehalem"),
        "{en}"
    );
    let none = Startup::cpu_message(&dir.join("none"), Some("ja-JP"));
    assert!(
        none.contains("対応していません")
            && none.contains("不受支持")
            && none.contains("not supported"),
        "{none}"
    );
}

/// 段2設計 決め114 の1：POSIX と GNU gettext の順（環境は表で渡す。環境変数は工程全体の値なので試験で置かない）。
#[test]
fn posix_lang_follows_the_posix_order() {
    use crate::os_lang::posix_lang;
    let env = |pairs: &'static [(&'static str, &'static str)]| {
        move |k: &str| {
            pairs
                .iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| v.to_string())
        }
    };
    assert_eq!(
        posix_lang(env(&[("LANG", "ja_JP.UTF-8")])).as_deref(),
        Some("ja_JP.UTF-8")
    );
    assert_eq!(
        posix_lang(env(&[("LC_ALL", "zh_CN.UTF-8"), ("LANG", "ja_JP.UTF-8")])).as_deref(),
        Some("zh_CN.UTF-8")
    );
    assert_eq!(
        posix_lang(env(&[
            ("LC_ALL", ""),
            ("LC_MESSAGES", "en_US.UTF-8"),
            ("LANG", "ja_JP.UTF-8")
        ]))
        .as_deref(),
        Some("en_US.UTF-8")
    );
    assert_eq!(
        posix_lang(env(&[("LANGUAGE", "zh_CN:en"), ("LANG", "ja_JP.UTF-8")])).as_deref(),
        Some("zh_CN")
    );
    // C のロケールでは LANGUAGE も見ない（GNU gettext）。何も無ければ無し
    assert_eq!(
        posix_lang(env(&[("LANGUAGE", "ja"), ("LANG", "C.UTF-8")])),
        None
    );
    assert_eq!(posix_lang(env(&[("LANG", "POSIX")])), None);
    assert_eq!(posix_lang(env(&[])), None);
}

/// 段1設計 決め115（(35a)。第4章 11.3「保存に失敗したら、上端を注意の色にし、理由を示す」、第10章 3.7 の「保存の失敗」の行
/// （作業・テンプレートの下書き））：保存の状態の事象は失敗の理由（誤りの番号）を持ち、テンプレートの下書きの保存も出す。
#[test]
fn save_failure_carries_the_reason() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    let t = editor::templates_create(&f.app).unwrap();
    let target = editor::EditTarget::Template { id: t.id };
    editor::open_edit(&f.app, &target).unwrap();
    let rot = |r: f32| core_work::EditOp::SetBlockRotation {
        block: t.blocks[0].id.clone(),
        rotation: r,
    };
    // 下書きの置き場に中身のあるフォルダーを置くと、書き切りの置き換えが失敗する（root でも）
    let draft = f.app.templates().dir_of(&t.id).join("draft.json");
    std::fs::create_dir_all(draft.join("x")).unwrap();
    f.sink.take();
    assert!(editor::apply_edit(&f.app, &target, &rot(5.0)).is_err());
    let failed: Vec<_> = f
        .sink
        .take()
        .into_iter()
        .filter_map(|e| match e {
            Ev::SaveState {
                session, ok, error, ..
            } => Some((session, ok, error)),
            _ => None,
        })
        .collect();
    assert_eq!(failed.len(), 1, "{failed:?}");
    assert_eq!(failed[0].0, t.id.to_string());
    assert!(!failed[0].1);
    assert!(
        failed[0].2.as_deref().is_some_and(|n| n.contains('-')),
        "{failed:?}"
    );
    // 置き場を戻すと次の編集は成功し、理由は無い
    std::fs::remove_dir_all(&draft).unwrap();
    editor::apply_edit(&f.app, &target, &rot(6.0)).unwrap();
    assert!(f.sink.take().iter().any(|e| matches!(
        e,
        Ev::SaveState {
            ok: true,
            error: None,
            ..
        }
    )));
    cleanup(f);
}

/// 段1設計 決め123：撮影日時・機種名を残すかは設定から読み、設定が無ければ残す（第3章 8.4、第10章 10）。
#[test]
fn keep_fields_follow_settings() {
    use crate::commands::exporting::keep_fields;
    let f = fx();
    Startup::run(&f.app).unwrap();
    let k = keep_fields(&f.app);
    assert!(k.date_time && k.camera_model);
    f.app
        .settings
        .set("export.keep_capture_date", json!(false))
        .unwrap();
    let k = keep_fields(&f.app);
    assert!(!k.date_time && k.camera_model);
    f.app
        .settings
        .set("export.keep_camera_model", json!(false))
        .unwrap();
    assert!(!keep_fields(&f.app).camera_model);
    cleanup(f);
}

/// 段1設計 決め125：確認済みの相手から届いたテンプレートは知らせの行になり、既読か取り込みで消える（第13章 H-50）。
#[test]
fn arrived_templates_become_notices_until_read_or_imported() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    let inbox = f.app.paths.data_dir().join("inbox").join("templates");
    std::fs::create_dir_all(&inbox).unwrap();
    let a = inbox.join("t-0000aaaa.nrsdtpl");
    let b = inbox.join("t-0000bbbb.nrsdtpl");
    std::fs::write(&a, b"not a zip").unwrap();
    std::fs::write(&b, b"not a zip").unwrap();
    f.sink.take();
    crate::commands::grants::arrive_template(&f.app, &a);
    crate::commands::grants::arrive_template(&f.app, &b);
    assert!(f
        .sink
        .take()
        .iter()
        .any(|e| matches!(e, Ev::Notice { key, .. } if key == "notice.template_arrived")));
    let tpls = |f: &Fx| -> Vec<crate::notices::NoticeItem> {
        notices::notices(&f.app)
            .into_iter()
            .filter(|n| n.kind == "template")
            .collect()
    };
    assert_eq!(tpls(&f).len(), 2);
    notices::mark_read(&f.app, "template:t-0000aaaa.nrsdtpl").unwrap();
    assert_eq!(tpls(&f).len(), 1);
    // 取り込み（中身が壊れていて断られても）で行が消える
    let _ = editor::templates_import(&f.app, &b);
    assert!(tpls(&f).is_empty());
    cleanup(f);
}

/// 段1設計 決め120：消せなかった物を示した後の「終了する」は OS の口で終える（第9章 2.3 の5）。
#[test]
fn exit_app_asks_the_os_to_exit() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    f.os.take();
    settings::exit_app(&f.app);
    assert_eq!(f.os.take(), vec!["exit".to_string()]);
    fixture("exit_app", &());
    cleanup(f);
}

/// B-341 の OS のコード署名の確かめ（段1設計 決め124。UPD-005・UPD-010）。
mod codesign {
    use super::*;
    use crate::codesign::*;
    use crate::updater::CodeSignVerifier;

    #[test]
    fn codesign_display_gives_authority_and_team() {
        let out = "Executable=/A.app/Contents/MacOS/a\nIdentifier=jp.nrsd.c2pa4cosplayer\n\
                   Authority=Developer ID Application: Example Co., Ltd. (ABCDE12345)\n\
                   Authority=Developer ID Certification Authority\nAuthority=Apple Root CA\n\
                   TeamIdentifier=ABCDE12345\n";
        assert_eq!(
            parse_codesign_display(out).as_deref(),
            Some("Developer ID Application: Example Co., Ltd. (ABCDE12345)")
        );
        assert_eq!(
            parse_codesign_display("Authority=x\nTeamIdentifier=not set\n"),
            None
        );
        assert_eq!(
            parse_codesign_display("code object is not signed at all\n"),
            None
        );
    }

    fn tar_gz(dir: &Path, entries: &[(&str, &[u8])]) -> PathBuf {
        let path = dir.join("a.app.tar.gz");
        let file = std::fs::File::create(&path).unwrap();
        let gz = flate2::write::GzEncoder::new(file, flate2::Compression::fast());
        let mut b = tar::Builder::new(gz);
        for (name, bytes) in entries {
            let mut h = tar::Header::new_gnu();
            h.set_size(bytes.len() as u64);
            h.set_mode(0o644);
            h.set_cksum();
            // 名を直に書く（`append_data` は `..` を断るので、外を指す名の包みは見出しに書いて作る）
            h.as_old_mut().name[..name.len()].copy_from_slice(name.as_bytes());
            h.set_cksum();
            b.append(&h, *bytes).unwrap();
        }
        b.into_inner().unwrap().finish().unwrap();
        path
    }

    #[test]
    fn unpack_app_tar_gz_returns_the_app_and_refuses_escapes() {
        let root = core_common::testing::tempdir("client-codesign");
        let good = tar_gz(&root, &[("X.app/Contents/Info.plist", b"<plist/>")]);
        let app = unpack_app_tar_gz(&good, &root.join("good")).unwrap();
        assert!(app.ends_with("X.app"));
        assert!(app.join("Contents/Info.plist").is_file());
        let evil_dir = root.join("evil");
        std::fs::create_dir_all(&evil_dir).unwrap();
        let evil = tar_gz(&evil_dir, &[("../evil.txt", b"x")]);
        let e = unpack_app_tar_gz(&evil, &root.join("out")).unwrap_err();
        assert_eq!(e.number_text(), "UPD-010");
        assert!(!root.join("evil.txt").exists());
    }

    /// 自身にコード署名が無い時は配布物の署名を見ずに通し、TUF の案内と更新の電子署名に任せる（第9章 4.5。段1設計 決め178）
    #[cfg(not(any(windows, target_os = "macos")))]
    #[test]
    fn os_verifier_passes_without_own_code_signature() {
        let root = core_common::testing::tempdir("client-codesign");
        let v = OsCodeSignVerifier {
            work: root.join("work"),
        };
        assert!(v.verify(&root.join("a.AppImage")).is_ok());
        assert_eq!(self_signature_info(), None);
    }

    /// 自身に署名がある時だけ、配布物の署名者が同じかを見る（段1設計 決め178、段2設計 (410) の項1）
    #[test]
    fn verify_signer_needs_the_same_signer_only_when_the_app_is_signed() {
        assert!(
            verify_signer(None, || -> Result<String, core_common::error::Event> {
                panic!("自身に署名が無い時は配布物の署名を読まない")
            })
            .is_ok()
        );
        assert!(verify_signer(Some("A".into()), || Ok("A".to_string())).is_ok());
        let e = verify_signer(Some("A".into()), || Ok("B".to_string())).unwrap_err();
        assert_eq!(e.number_text(), "UPD-010");
        let e = verify_signer(Some("A".into()), || Err(crate::upd(10))).unwrap_err();
        assert_eq!(e.number_text(), "UPD-010");
    }
}
