// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 手順9・10：台帳 BAK-002〜011 と、第8章 5.1・5.2・5.3・5.5・5.6・8 の確かめ。鍵保管は記憶、置き場は一時のフォルダー。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_common::algo::WhatwgNormalizer;
use core_common::clock::Clock;
use core_common::url::{HostPattern, PathKind, PathPattern, PlatformId, PlatformRule};
use core_identity::identity::IdentityStore;
use core_identity::keystore::Keystore;
use core_identity::validator::{IdentityInput as IdInput, Role, Validator};
use core_store::chain::{Chain, ClockSource};
use core_store::paths::Paths;
use core_store::schema::Schema;
use core_store::settings::Settings;
use core_store::work_index::WorkIndex;
use serde_json::{json, Value};

use crate::container::{self, Secret};
use crate::destinations::{
    cloud_folders, parse_backup_name, removable_sysfs, DestKind, Destinations,
};
use crate::kit::EmergencyKit;
use crate::manifest::{plan_data, BackupKind, Manifest};
use crate::passphrase::{PassphrasePolicy, Reason, StandardPolicy};
use crate::reader::{MergePolicy, Reader};
use crate::recovery::{set_passphrase, RecoveryKey};
use crate::scheduler::Scheduler;
use crate::writer::{dest_state, Writer};
use crate::{keys, BackupEnv, EXT};

// ---------------------------------------------------------------------------
// 足場

fn tempdir() -> PathBuf {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let d = std::env::temp_dir().join(format!("c2pa4cosplayer-backup-{}-{t}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn assets() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets")
}

fn rules() -> Vec<PlatformRule> {
    vec![PlatformRule {
        id: PlatformId("x".into()),
        hosts: vec![HostPattern("x.com".into())],
        paths: vec![PathPattern {
            kind: PathKind::Post,
            glob: "/*/status/*".into(),
        }],
    }]
}

/// 端末（記録なし、または初回の入力済み）。
fn env_in(root: &Path, with_identity: bool) -> BackupEnv {
    let paths = Paths::new(&root.join("data"), &root.join("cache"), &root.join("log"));
    paths.ensure_layout().unwrap();
    let keystore = Arc::new(Keystore::memory());
    let schema = Arc::new(Schema::new());
    let store = IdentityStore::open(
        paths.clone(),
        keystore.clone(),
        schema.clone(),
        ClockSource::Own(Clock::open_for_test(&paths.state_dir())),
    )
    .unwrap();
    if with_identity {
        let n = Validator::validate_input(
            &IdInput {
                handle: "あや".into(),
                role: Some(Role::Cosplayer),
                accounts: vec!["https://x.com/aya".into()],
            },
            &WhatwgNormalizer,
            &rules(),
        )
        .unwrap();
        store.create(&n).unwrap();
    }
    let store = Arc::new(store);
    let chain = Arc::new(Chain::with_clock(
        paths.clone(),
        store.signer(),
        schema.clone(),
        ClockSource::Own(Clock::open_for_test(&paths.state_dir())),
    ));
    let device = {
        use core_store::jws::RecordSigner as _;
        store.signer().device_id()
    };
    BackupEnv {
        settings: Arc::new(Settings::open(paths.clone(), device, schema.clone())),
        work_index: Arc::new(WorkIndex::open(paths.clone(), schema.clone())),
        paths,
        chain,
        schema,
        identity: store,
        keystore,
        app_version: "0.1.0".into(),
        assets_dir: assets(),
    }
}

fn add_dest(
    env: &BackupEnv,
    root: &Path,
    name: &str,
) -> (
    crate::destinations::Dest,
    Option<zeroize::Zeroizing<String>>,
) {
    let p = root.join(name);
    std::fs::create_dir_all(&p).unwrap();
    Destinations::new(env)
        .add(DestKind::Removable { label: name.into() }, &p)
        .unwrap()
}

fn append_status(env: &BackupEnv, n: u32) {
    // 事件の状況の追記の形で連鎖の行を増やす（nrsd.status/1）
    let device = env.chain.signer().device_id().display();
    let case_id = format!("C0192f3a0-0000-7000-8000-00000000000{n}");
    env.chain
        .append(
            &format!("cases/{case_id}/status/{device}"),
            json!({"schema": "nrsd.status/1", "kind": "registered", "at": "2026-10-03T00:00:00Z"}),
        )
        .unwrap();
    std::fs::create_dir_all(
        env.paths
            .data_dir()
            .join("cases")
            .join(&case_id)
            .join("evidence"),
    )
    .unwrap();
    std::fs::write(
        env.paths
            .data_dir()
            .join("cases")
            .join(&case_id)
            .join("evidence")
            .join(format!("{}.bin", "a".repeat(64))),
        vec![n as u8; 100],
    )
    .unwrap();
}

const PASS: &str = "correct horse battery staple 2026";

// ---------------------------------------------------------------------------

#[test]
fn passphrase_policy_length_common_and_zxcvbn() {
    let p = StandardPolicy::with_list(&["Password12345678", "qwerty"]);
    let s = p.check("short", false);
    assert!(!s.accepted);
    assert!(s.reasons.contains(&Reason::TooShort));
    assert!(s.reasons.contains(&Reason::Weak));
    let s = p.check("password12345678", false);
    assert!(s.reasons.contains(&Reason::Common));
    let s = p.check("abcdefgh", true);
    assert!(!s.reasons.contains(&Reason::TooShort));
    let s = p.check(PASS, false);
    assert!(s.accepted, "{s:?}");
    assert!(s.score >= 3);
    assert!(s.crack_time_secs > 3600);
    // 同梱の一覧が無くても動く
    let p2 = StandardPolicy::load(&tempdir());
    assert!(p2.check(PASS, false).accepted);
}

/// BAK-003・BAK-004
#[test]
fn recovery_wrap_unwrap_wrong_passphrase_and_excessive_work() {
    let (key, secret) = RecoveryKey::generate();
    assert!(key.public.starts_with("age1"));
    assert!(secret.starts_with("AGE-SECRET-KEY-1"));
    let blob = container::wrap_recovery(&secret, PASS).unwrap();
    assert_eq!(&*container::unwrap_recovery(&blob, PASS).unwrap(), &*secret);
    assert_eq!(
        container::unwrap_recovery(&blob, "wrong passphrase")
            .unwrap_err()
            .number_text(),
        "BAK-003"
    );
    assert_eq!(
        container::unwrap_recovery(b"garbage", PASS)
            .unwrap_err()
            .number_text(),
        "BAK-003"
    );
    // 2^23 の scrypt は受け付けない（5.3 の2）
    use age::secrecy::SecretString;
    use std::io::Write as _;
    let mut r = age::scrypt::Recipient::new(SecretString::from(PASS.to_string()));
    r.set_work_factor(23);
    let enc = age::Encryptor::with_recipients(std::iter::once(&r as &dyn age::Recipient)).unwrap();
    let mut out = Vec::new();
    let mut w = enc.wrap_output(&mut out).unwrap();
    w.write_all(secret.as_bytes()).unwrap();
    w.finish().unwrap();
    assert_eq!(
        container::unwrap_recovery(&out, PASS)
            .unwrap_err()
            .number_text(),
        "BAK-004"
    );
}

#[test]
fn manifest_plan_follows_chapter8_2_1() {
    let root = tempdir();
    let data = root.join("data");
    for f in [
        "identity/profile.json",
        "identity/history/DEV.jsonl",
        "works/2026/b.jsonl",
        "works/index.json",
        "cases/C1/case.jsonl",
        "cases/C1/evidence/x.wacz",
        "approvals/DEV.jsonl",
        "templates/t1/template.json",
        "assets/aa",
        "sessions/s1/work.json",
        "sessions/s1/lock",
        "reference/3/index.json",
        "reference/4/index.json",
        "settings.json",
        "consent.json",
        "peers.json",
        "chain-heads.json",
        "state/seq",
        "migration-backup/1/x",
    ] {
        let p = data.join(f);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, b"x").unwrap();
    }
    let planned: Vec<String> = plan_data(&data, &[3])
        .into_iter()
        .map(|p| p.zip_path)
        .collect();
    assert!(planned.contains(&"data/identity/history/DEV.jsonl".to_string()));
    assert!(planned.contains(&"data/cases/C1/evidence/x.wacz".to_string()));
    assert!(planned.contains(&"data/reference/3/index.json".to_string()));
    assert!(planned.contains(&"data/chain-heads.json".to_string()));
    assert!(!planned.contains(&"data/reference/4/index.json".to_string()));
    assert!(!planned.contains(&"data/works/index.json".to_string()));
    assert!(!planned.contains(&"data/sessions/s1/lock".to_string()));
    assert!(!planned
        .iter()
        .any(|p| p.starts_with("data/state/") || p.starts_with("data/migration-backup/")));
    assert_eq!(
        plan_data(&data, &[])
            .iter()
            .filter(|p| p.zip_path.starts_with("data/reference/"))
            .count(),
        2
    );
    assert_eq!(
        parse_backup_name("backup-20261003-120000-3.nrsdbak"),
        Some(("20261003-120000".into(), 3))
    );
    assert_eq!(parse_backup_name("other.nrsdbak"), None);
}

#[test]
fn writer_creates_full_then_diff_and_reads_back() {
    let root = tempdir();
    let env = env_in(&root, true);
    let (dest, secret) = add_dest(&env, &root, "usb");
    assert!(secret.is_some(), "最初の add で回復の鍵");
    assert!(RecoveryKey::from_settings(&env).is_some());
    // 合言葉が未設定なら BAK-002
    assert_eq!(
        Writer::new(&env)
            .create(&dest, BackupKind::Full)
            .unwrap_err()
            .number_text(),
        "BAK-002"
    );
    set_passphrase(&env, PASS).unwrap();
    append_status(&env, 1);
    let f1 = Writer::new(&env).create(&dest, BackupKind::Diff).unwrap();
    assert_eq!(
        f1.manifest.kind,
        BackupKind::Full,
        "最後の目録が無ければ full"
    );
    assert_eq!(f1.manifest.seq, 1);
    assert!(f1
        .path
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .ends_with(&format!("-1.{EXT}")));
    let paths: Vec<&str> = f1.manifest.files.iter().map(|f| f.path.as_str()).collect();
    assert!(paths.contains(&"keys/root.pkcs8"));
    assert!(paths.contains(&"keys/signing.pkcs8"));
    assert!(paths.contains(&"data/identity/profile.json"));
    assert!(paths
        .iter()
        .any(|p| p.starts_with("data/cases/") && p.ends_with(".jsonl")));
    assert!(paths.iter().any(|p| p.ends_with(".sig")));
    assert!(paths.contains(&"data/settings.json"));
    assert!(!paths.iter().any(|p| p.starts_with("data/state/")));
    assert!(env.settings.get(keys::LAST_BACKUP_AT).is_some());
    assert!(!env.progress_path().exists());
    // 読み直し（合言葉と回復の鍵の両方で開ける）
    let sk = RecoveryKey::secret(&env).unwrap();
    let m = Writer::new(&env).verify_readback(&f1.path, &sk).unwrap();
    assert_eq!(m, f1.manifest);
    let o = Reader::new(&env)
        .open(&f1.path, &Secret::Passphrase(PASS))
        .unwrap();
    assert_eq!(o.manifest, f1.manifest);
    drop(o);
    // 差分：変化が無ければ空、足せば新しい物だけ
    let f2 = Writer::new(&env).create(&dest, BackupKind::Diff).unwrap();
    assert_eq!(f2.manifest.kind, BackupKind::Diff);
    assert_eq!(f2.manifest.seq, 2);
    assert_eq!(f2.manifest.chain_id, f1.manifest.chain_id);
    assert!(f2.manifest.parent_sha256.is_some());
    // 変化が無くても settings.json（最後の控えの日時）だけは入る
    assert!(
        f2.manifest
            .files
            .iter()
            .all(|f| f.path == "data/settings.json"),
        "{:?}",
        f2.manifest.files
    );
    append_status(&env, 2);
    let f3 = Writer::new(&env).create(&dest, BackupKind::Diff).unwrap();
    assert_eq!(f3.manifest.seq, 3);
    assert!(f3
        .manifest
        .files
        .iter()
        .any(|f| f.path.contains("C0192f3a0-0000-7000-8000-000000000002")));
    assert!(!f3
        .manifest
        .files
        .iter()
        .any(|f| f.path.contains("000000000001/evidence")));
    let st = dest_state(&env, &dest.id);
    assert_eq!(st.written.len(), 3);
    // 外側の形
    let digest = container::read_recovery_blob(&f1.path).unwrap();
    assert!(digest.starts_with(b"age-encryption.org/v1"));
}

/// BAK-005・BAK-006
#[test]
fn reader_rejects_newer_app_and_tampered_content() {
    let root = tempdir();
    let env = env_in(&root, true);
    let (key, secret) = RecoveryKey::generate();
    let wrapped = container::wrap_recovery(&secret, PASS).unwrap();
    let build = |m: &Manifest, bad: bool| -> PathBuf {
        let d = tempdir();
        let src = d.join("file.txt");
        std::fs::write(&src, b"hello").unwrap();
        let mut m = m.clone();
        let sha = if bad {
            "0".repeat(64)
        } else {
            crate::sha256_file_hex(&src).unwrap()
        };
        m.files = vec![crate::manifest::FileEntry {
            path: "data/file.txt".into(),
            size: 5,
            sha256: sha,
        }];
        let inner = d.join("inner.zip");
        container::build_inner_zip(
            &inner,
            &serde_json::to_vec(&m).unwrap(),
            &[crate::manifest::Planned {
                zip_path: "data/file.txt".into(),
                source: src,
            }],
        )
        .unwrap();
        let out = d.join(format!("backup-20261003-000000-1.{EXT}"));
        container::encrypt_to_container(&out, &inner, &key.public, &wrapped).unwrap();
        out
    };
    let base = Manifest::new(
        "2026-10-03T00:00:00Z".into(),
        "0.1.0".into(),
        "NRSD-X".into(),
        "DEV".into(),
        BackupKind::Full,
        "c".into(),
        1,
        None,
        false,
    );
    let ok = build(&base, false);
    let o = Reader::new(&env)
        .open(&ok, &Secret::RecoveryKey(&secret))
        .unwrap();
    assert_eq!(o.manifest.files.len(), 1);
    drop(o);
    let mut newer = base.clone();
    newer.app_version = "9.9.9".into();
    assert_eq!(
        Reader::new(&env)
            .open(&build(&newer, false), &Secret::Passphrase(PASS))
            .unwrap_err()
            .number_text(),
        "BAK-005"
    );
    let mut newer2 = base.clone();
    newer2.record_versions.insert("nrsd.case".into(), 99);
    assert_eq!(
        Reader::new(&env)
            .open(&build(&newer2, false), &Secret::Passphrase(PASS))
            .unwrap_err()
            .number_text(),
        "BAK-005"
    );
    let bad = build(&base, true);
    let e = Reader::new(&env)
        .restore(&bad, &Secret::Passphrase(PASS), Some(MergePolicy::Fresh))
        .unwrap_err();
    assert_eq!(e.number_text(), "BAK-006");
    assert_eq!(
        Reader::new(&env)
            .open(&ok, &Secret::Passphrase("nope"))
            .unwrap_err()
            .number_text(),
        "BAK-003"
    );
}

/// 5.3 の表：記録なし・同じルート・違うルート（BAK-007）
#[test]
fn reader_restores_fresh_merges_same_root_and_refuses_other_root() {
    let root = tempdir();
    let env = env_in(&root, true);
    let (dest, _) = add_dest(&env, &root, "usb");
    set_passphrase(&env, PASS).unwrap();
    append_status(&env, 1);
    let f1 = Writer::new(&env).create(&dest, BackupKind::Full).unwrap();
    let code = env.identity.current().unwrap().notice_code.display();
    // 新しい端末
    let root2 = tempdir();
    let env2 = env_in(&root2, false);
    assert!(env2.identity.current().is_none());
    let r = Reader::new(&env2)
        .restore(&f1.path, &Secret::Passphrase(PASS), None)
        .unwrap();
    assert_eq!(r.policy, Some(MergePolicy::Fresh));
    assert!(r.keys_imported);
    assert!(r.rows_added >= 1, "{r:?}");
    assert!(r.rows_rejected.is_empty());
    assert!(r.files_copied >= 2);
    assert!(env2.keystore.has_keys().unwrap());
    assert!(env2
        .paths
        .data_dir()
        .join("identity/profile.json")
        .is_file());
    assert!(
        env2.paths
            .data_dir()
            .join("cases")
            .join("C0192f3a0-0000-7000-8000-000000000001")
            .join("evidence")
            .read_dir()
            .unwrap()
            .count()
            == 1
    );
    assert!(!env2.progress_path().exists());
    // 同じ端末に再び（同じルート）：行は増えず、拒否も無い
    let r2 = Reader::new(&env)
        .restore(&f1.path, &Secret::Passphrase(PASS), None)
        .unwrap();
    assert_eq!(r2.policy, Some(MergePolicy::SameRoot));
    assert_eq!(r2.rows_added, 0);
    assert!(r2.rows_rejected.is_empty());
    // 違うルート
    let root3 = tempdir();
    let env3 = env_in(&root3, true);
    assert_ne!(env3.identity.current().unwrap().notice_code.display(), code);
    assert_eq!(
        Reader::new(&env3)
            .restore(&f1.path, &Secret::Passphrase(PASS), None)
            .unwrap_err()
            .number_text(),
        "BAK-007"
    );
    assert_eq!(
        Reader::new(&env3)
            .restore(
                &f1.path,
                &Secret::Passphrase(PASS),
                Some(MergePolicy::Cancel)
            )
            .unwrap_err()
            .number_text(),
        "BAK-007"
    );
    let r3 = Reader::new(&env3)
        .restore(
            &f1.path,
            &Secret::Passphrase(PASS),
            Some(MergePolicy::ReplaceAfterBackup),
        )
        .unwrap();
    assert!(r3.applied.contains(&"replaced".into()));
    assert!(r3.rows_added >= 1);
}

/// BAK-010
#[test]
fn restore_chain_requires_full_first_and_detects_gaps() {
    let root = tempdir();
    let env = env_in(&root, true);
    let (dest, _) = add_dest(&env, &root, "usb");
    set_passphrase(&env, PASS).unwrap();
    append_status(&env, 1);
    let f1 = Writer::new(&env).create(&dest, BackupKind::Full).unwrap();
    append_status(&env, 2);
    let f2 = Writer::new(&env).create(&dest, BackupKind::Diff).unwrap();
    append_status(&env, 3);
    let f3 = Writer::new(&env).create(&dest, BackupKind::Diff).unwrap();
    let root2 = tempdir();
    let env2 = env_in(&root2, false);
    let reports = Reader::new(&env2)
        .restore_chain(
            &[f3.path.clone(), f1.path.clone(), f2.path.clone()],
            &Secret::Passphrase(PASS),
            None,
            false,
        )
        .unwrap();
    assert_eq!(reports.len(), 3);
    assert_eq!(reports[0].policy, Some(MergePolicy::Fresh));
    let cases = env2
        .paths
        .data_dir()
        .join("cases")
        .read_dir()
        .unwrap()
        .count();
    assert_eq!(cases, 3);
    // 欠け
    let root3 = tempdir();
    let env3 = env_in(&root3, false);
    assert_eq!(
        Reader::new(&env3)
            .restore_chain(
                &[f1.path.clone(), f3.path.clone()],
                &Secret::Passphrase(PASS),
                None,
                false
            )
            .unwrap_err()
            .number_text(),
        "BAK-010"
    );
    let reports = Reader::new(&env3)
        .restore_chain(
            &[f1.path.clone(), f3.path.clone()],
            &Secret::Passphrase(PASS),
            None,
            true,
        )
        .unwrap();
    assert_eq!(reports.len(), 1);
    assert!(reports[0].applied.contains(&"BAK-010".into()));
    // 差分だけ
    assert_eq!(
        Reader::new(&env3)
            .restore_chain(
                std::slice::from_ref(&f2.path),
                &Secret::Passphrase(PASS),
                None,
                false
            )
            .unwrap_err()
            .number_text(),
        "BAK-010"
    );
}

#[test]
fn successor_opens_read_only_without_keys() {
    let root = tempdir();
    let env = env_in(&root, true);
    let (dest, secret) = add_dest(&env, &root, "usb");
    let secret = secret.unwrap();
    set_passphrase(&env, PASS).unwrap();
    let f1 = Writer::new(&env).create(&dest, BackupKind::Full).unwrap();
    let root2 = tempdir();
    let env2 = env_in(&root2, false);
    let r = Reader::new(&env2)
        .open_as_successor(&f1.path, &secret)
        .unwrap();
    assert!(!r.keys_imported);
    assert!(!env2.keystore.has_keys().unwrap());
    assert!(Reader::is_successor(&env2));
    assert!(r.applied.contains(&"successor".into()));
    // 記録のある端末では引き継ぎとして開けない
    assert_eq!(
        Reader::new(&env)
            .open_as_successor(&f1.path, &secret)
            .unwrap_err()
            .number_text(),
        "BAK-007"
    );
}

#[test]
fn destinations_detect_sysfs_and_cloud_folders() {
    let root = tempdir();
    let sys = root.join("sys_block");
    std::fs::create_dir_all(sys.join("sda")).unwrap();
    std::fs::create_dir_all(sys.join("sdb")).unwrap();
    std::fs::write(sys.join("sda/removable"), "0\n").unwrap();
    std::fs::write(sys.join("sdb/removable"), "1\n").unwrap();
    let mounts = root.join("mounts");
    std::fs::write(
        &mounts,
        "/dev/sda1 / ext4 rw 0 0\n/dev/sdb1 /media/user/USB\\040DISK vfat rw 0 0\nproc /proc proc rw 0 0\n",
    )
    .unwrap();
    let d = removable_sysfs(&sys, &mounts);
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].path, PathBuf::from("/media/user/USB DISK"));
    assert!(matches!(&d[0].kind, DestKind::Removable { label } if label == "USB DISK"));
    let home = root.join("home");
    std::fs::create_dir_all(home.join(".dropbox")).unwrap();
    std::fs::create_dir_all(home.join("Dropbox")).unwrap();
    std::fs::create_dir_all(home.join("Google Drive")).unwrap();
    std::fs::write(
        home.join(".dropbox/info.json"),
        json!({"personal": {"path": home.join("Dropbox").to_string_lossy()}}).to_string(),
    )
    .unwrap();
    let onedrive = root.join("OneDrive");
    std::fs::create_dir_all(&onedrive).unwrap();
    let c = cloud_folders(&home, Some(onedrive.to_str().unwrap()));
    let providers: Vec<String> = c
        .iter()
        .map(|d| match &d.kind {
            DestKind::CloudFolder { provider } => provider.clone(),
            _ => "?".into(),
        })
        .collect();
    assert_eq!(providers, vec!["dropbox", "onedrive", "google_drive"]);
    // 一覧（届く・届かない）
    let env = env_in(&root, true);
    let (d1, _) = add_dest(&env, &root, "usb");
    let gone = root.join("gone");
    std::fs::create_dir_all(&gone).unwrap();
    let (d2, none) = Destinations::new(&env)
        .add(
            DestKind::CloudFolder {
                provider: "dropbox".into(),
            },
            &gone,
        )
        .unwrap();
    assert!(none.is_none(), "2つ目は鍵を作らない");
    std::fs::remove_dir_all(&gone).unwrap();
    let list = Destinations::new(&env).list();
    assert_eq!(list.len(), 2);
    assert!(list.iter().find(|s| s.dest.id == d1.id).unwrap().reachable);
    assert!(!list.iter().find(|s| s.dest.id == d2.id).unwrap().reachable);
    Destinations::new(&env).remove(&d2.id).unwrap();
    assert_eq!(Destinations::new(&env).all().len(), 1);
    // 同じ場所の再追加は増えない
    let (d1b, _) = add_dest(&env, &root, "usb");
    assert_eq!(d1b.id, d1.id);
}

/// BAK-009、5.5 の7日、5.6 のまとめ直し
#[test]
fn scheduler_run_due_unreachable_days_and_consolidate() {
    let root = tempdir();
    let env = env_in(&root, true);
    let (dest, _) = add_dest(&env, &root, "usb");
    set_passphrase(&env, PASS).unwrap();
    let sch = Scheduler::new(&env);
    assert!(sch.schedule(false), "自動の控えは切れない");
    let now = time::OffsetDateTime::now_utc();
    assert!(
        sch.run_due(now, false).unwrap().is_empty(),
        "変化が無ければ作らない"
    );
    let made = sch.run_due(now, true).unwrap();
    assert_eq!(made.len(), 1);
    assert!(!sch.is_due(now), "1時間は空ける");
    assert!(sch.run_due(now, true).unwrap().is_empty());
    assert_eq!(sch.unreachable_days(now), 0);
    // 届かない置き場
    std::fs::remove_dir_all(&dest.path).unwrap();
    assert_eq!(
        Writer::new(&env)
            .create(&dest, BackupKind::Diff)
            .unwrap_err()
            .number_text(),
        "BAK-009"
    );
    let later = now + time::Duration::hours(2);
    assert!(sch.run_due(later, true).unwrap().is_empty());
    env.settings
        .set(
            keys::LAST_REACHABLE_AT,
            Value::String(crate::rfc3339(now - time::Duration::days(8))),
        )
        .unwrap();
    assert_eq!(sch.unreachable_days(now), 8);
    std::fs::create_dir_all(&dest.path).unwrap();
    assert_eq!(sch.unreachable_days(now), 0);
    // まとめ直し：差分を消して full を残す（置き場を作り直したので full から）
    let f0 = Writer::new(&env).create(&dest, BackupKind::Full).unwrap();
    append_status(&env, 1);
    let d1 = Writer::new(&env).create(&dest, BackupKind::Diff).unwrap();
    assert_eq!(d1.manifest.kind, BackupKind::Diff);
    assert!(f0.path.exists());
    let before = crate::destinations::list_backups(&dest.path).len();
    assert_eq!(before, 2);
    let full = sch.consolidate(&[]).unwrap();
    assert_eq!(full.len(), 1);
    assert_eq!(full[0].manifest.kind, BackupKind::Full);
    let after = crate::destinations::list_backups(&dest.path);
    assert_eq!(after.len(), 2, "古い full は残し、差分は消す");
    assert!(after.iter().all(|b| b.seq == 1));
    assert!(!d1.path.exists());
    assert!(!sch.consolidate_due(now));
}

/// 5.5 の月1の確かめ（通る・BAK-011）
#[test]
fn verify_monthly_restores_in_temp_and_reports() {
    let root = tempdir();
    let env = env_in(&root, true);
    let (dest, _) = add_dest(&env, &root, "usb");
    set_passphrase(&env, PASS).unwrap();
    append_status(&env, 1);
    let f1 = Writer::new(&env).create(&dest, BackupKind::Full).unwrap();
    append_status(&env, 2);
    let _f2 = Writer::new(&env).create(&dest, BackupKind::Diff).unwrap();
    let now = time::OffsetDateTime::now_utc();
    let r = Scheduler::new(&env).verify_monthly(now);
    assert_eq!(r.len(), 1);
    assert!(r[0].ok, "{r:?}");
    assert!(r[0].rows_checked >= 2);
    assert_eq!(r[0].files.len(), 2);
    let verified = env.settings.get(keys::LAST_VERIFIED).unwrap();
    assert!(verified.get(&dest.id).is_some());
    // 壊す → BAK-011
    let mut bytes = std::fs::read(&f1.path).unwrap();
    let n = bytes.len();
    bytes[n / 2] ^= 0xff;
    std::fs::write(&f1.path, bytes).unwrap();
    let r = Scheduler::new(&env).verify_monthly(now);
    assert!(!r[0].ok);
    assert_eq!(r[0].error.as_deref(), Some("BAK-011"));
}

#[test]
fn emergency_kit_is_pdf_with_qr() {
    let root = tempdir();
    let env = env_in(&root, true);
    let (dest, secret) = add_dest(&env, &root, "usb");
    let secret = secret.unwrap();
    let mut fonts = core_render::Fonts::new();
    fonts.load_bundled(&assets()).unwrap();
    let pdf = EmergencyKit::emergency_kit(&secret, &[dest], &fonts, "0.1.0").unwrap();
    assert!(pdf.starts_with(b"%PDF"));
    assert!(pdf.len() > 10_000);
    let png = crate::kit::qr_png(&secret).unwrap();
    assert!(png.starts_with(b"\x89PNG"));
    let img = core_image::Decoder::decode(&{
        let p = root.join("qr.png");
        std::fs::write(&p, &png).unwrap();
        p
    })
    .unwrap();
    let back = core_common::qr::decode(&img.to_pixels8()).unwrap();
    match back {
        core_common::url::AppUrl::Recovery { age_secret_key } => {
            assert_eq!(&*age_secret_key, &*secret)
        }
        _ => panic!("recovery"),
    }
}

#[test]
fn cleanup_after_crash_removes_temp_files() {
    let root = tempdir();
    let env = env_in(&root, true);
    let tmp = root.join("dest").join(".backup-x.tmp");
    std::fs::create_dir_all(tmp.parent().unwrap()).unwrap();
    std::fs::write(&tmp, b"partial").unwrap();
    let work = env.work_dir().join("w1");
    std::fs::create_dir_all(&work).unwrap();
    crate::writer::write_progress(
        &env,
        &crate::writer::Progress {
            schema: crate::SCHEMA_PROGRESS.into(),
            started_at: "2026-10-03T00:00:00Z".into(),
            creating: Some(crate::writer::Creating {
                temp_path: tmp.to_string_lossy().into_owned(),
                dest_id: "d".into(),
                work_dir: Some(work.to_string_lossy().into_owned()),
            }),
            restoring: None,
        },
    )
    .unwrap();
    let removed = Writer::cleanup_after_crash(&env);
    assert!(removed.contains(&tmp));
    assert!(!tmp.exists());
    assert!(!work.exists());
    assert!(!env.progress_path().exists());
}
