// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 台帳 BAK-002〜014 と、第8章 5.1・5.2・5.3・5.5・5.6・8、第1章 13 の確かめ（段1設計 決め18〜42、段2設計 17）。
//! 鍵保管は記憶、置き場は一時のフォルダー。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_common::algo::WhatwgNormalizer;
use core_common::clock::Clock;
use core_common::error::Arg;
use core_common::progress::{Cancel, Progress};
use core_common::text::Lang;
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
    cloud_folders, list_backups, parse_backup_name, removable_sysfs, DestKind, Destinations,
};
use crate::job::Job;
use crate::kit::{EmergencyKit, KIT_KEYS};
use crate::manifest::{selects, walk_selected, BackupKind, Manifest, PlannedOriginal};
use crate::passphrase::{PassphrasePolicy, Reason, StandardPolicy};
use crate::reader::{MergePolicy, Reader};
use crate::recovery::{set_passphrase, RecoveryKey};
use crate::scheduler::{Scheduler, StaleReason};
use crate::writer::{
    dest_state, pick_originals, stamp_at, BackupFile, BackupOutcome, DestState, Known,
    OriginalsEstimate, Phase, Writer,
};
use crate::{keys, migrate_settings, BackupEnv, EXT};

// ---------------------------------------------------------------------------
// 足場

fn tempdir() -> PathBuf {
    core_common::testing::tempdir("backup")
}

fn assets() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets")
}

fn i18n_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../i18n")
}

/// 参照情報の platforms.yaml の x と同じ道（アカウント `/*`、投稿 `/*/status/*`）。告知先アカウントはアカウントの形を
/// 確かめる（core-identity の段1設計 決め39）。
fn rules() -> Vec<PlatformRule> {
    vec![PlatformRule {
        id: PlatformId("x".into()),
        hosts: vec![HostPattern("x.com".into())],
        paths: vec![
            PathPattern {
                kind: PathKind::Profile,
                glob: "/*".into(),
            },
            PathPattern {
                kind: PathKind::Post,
                glob: "/*/status/*".into(),
            },
        ],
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
        // 本番（app-client の `App::build`）と同じ畳み方で開く（core-store の決め59）
        work_index: Arc::new(WorkIndex::open_with(
            chain.clone(),
            Arc::new(core_sign::works::WorkSummaryFold),
        )),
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

/// 段1設計 決め50：置き場ごとの最後に検証が通った日時を、控えのフォルダーを読まずに返す（第10章 3.5 の G-07、
/// 第8章 5.5）。足した順に並び、日時は検証が通った置き場だけ。
#[test]
fn verified_dates_without_listing() {
    let root = tempdir();
    let env = env_in(&root, true);
    let (a, _) = add_dest(&env, &root, "a");
    let (b, _) = add_dest(&env, &root, "b");
    let mut m = serde_json::Map::new();
    m.insert(
        b.id.clone(),
        serde_json::Value::String("2026-12-01T00:00:00Z".into()),
    );
    env.settings
        .set(keys::LAST_VERIFIED, serde_json::Value::Object(m))
        .unwrap();
    // 置き場のフォルダーを消しても答えは同じ（届くかも控えの一覧も見ない）
    std::fs::remove_dir_all(root.join("a")).unwrap();
    let v = Destinations::new(&env).verified();
    assert_eq!(
        v.iter().map(|x| x.dest.id.clone()).collect::<Vec<_>>(),
        vec![a.id.clone(), b.id.clone()]
    );
    assert_eq!(v[0].last_verified, None);
    assert_eq!(v[1].last_verified.as_deref(), Some("2026-12-01T00:00:00Z"));
}

/// 置き場を足し、合言葉を決める（最初の置き場で回復の鍵ができる）。
fn ready_dest(env: &BackupEnv, root: &Path, name: &str) -> crate::destinations::Dest {
    let (d, _) = add_dest(env, root, name);
    set_passphrase(env, PASS).unwrap();
    d
}

fn case_id(n: u32) -> String {
    format!("C0192f3a0-0000-7000-8000-00000000000{n}")
}

fn append_status(env: &BackupEnv, n: u32) {
    // 事件の状況の追記の形で連鎖の行を増やす（nrsd.status/1）
    let device = env.chain.signer().device_id().display();
    let case_id = case_id(n);
    env.chain
        .append(
            &format!("cases/{case_id}/status/{device}"),
            json!({"schema": "nrsd.status/1", "kind": "registered", "at": "2026-10-03T00:00:00Z"}),
        )
        .unwrap();
    let ev = env
        .paths
        .data_dir()
        .join("cases")
        .join(&case_id)
        .join("evidence");
    std::fs::create_dir_all(&ev).unwrap();
    std::fs::write(
        ev.join(format!("{}.bin", "a".repeat(64))),
        vec![n as u8; 100],
    )
    .unwrap();
}

fn written(o: Result<BackupOutcome, core_common::error::Event>) -> BackupFile {
    match o {
        Ok(BackupOutcome::Written { file }) => *file,
        Ok(other) => panic!("expected a written backup, got {other:?}"),
        Err(e) => panic!("expected a written backup, got {}", e.number_text()),
    }
}

fn backups_in(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().and_then(|x| x.to_str()) == Some(EXT))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// 平文の中の ZIP（ZIP として開けて `keys/root.pkcs8` の項目を持つファイル）か、鍵のバイトそのものを持つファイル。
/// 目録や置き場の状態に載る名 `keys/root.pkcs8` は鍵ではないので数えない。
fn plaintext_keys_on_disk(dir: &Path, key: &[u8]) -> Option<PathBuf> {
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
                continue;
            }
            if let Ok(f) = std::fs::File::open(&p) {
                if let Ok(mut z) = zip::ZipArchive::new(f) {
                    if z.by_name("keys/root.pkcs8").is_ok() {
                        return Some(p);
                    }
                }
            }
            if let Ok(b) = std::fs::read(&p) {
                if b.windows(key.len()).any(|w| w == key) {
                    return Some(p);
                }
            }
        }
    }
    None
}

fn is_empty_dir(p: &Path) -> bool {
    std::fs::read_dir(p)
        .map(|mut r| r.next().is_none())
        .unwrap_or(true)
}

const PASS: &str = "correct horse battery staple 2026";
const PASS2: &str = "violet tractor sings at midnight 47";

// ---------------------------------------------------------------------------
// 合言葉と回復の鍵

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

/// BAK-003・BAK-004。2^23 の控えは、小さい強さで包んだ物の見出しの数字を書き換えて作る（age は強さを scrypt の
/// 計算の前に見る。段1設計 決め40）。
#[test]
fn recovery_wrap_unwrap_wrong_passphrase_and_excessive_work() {
    let (key, secret) = RecoveryKey::generate();
    assert!(key.public.starts_with("age1"));
    assert!(secret.starts_with("AGE-SECRET-KEY-1"));
    assert_eq!(container::public_of(&secret).unwrap(), key.public);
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
    use age::secrecy::SecretString;
    use std::io::Write as _;
    let mut r = age::scrypt::Recipient::new(SecretString::from(PASS.to_string()));
    r.set_work_factor(10);
    let enc = age::Encryptor::with_recipients(std::iter::once(&r as &dyn age::Recipient)).unwrap();
    let mut out = Vec::new();
    let mut w = enc.wrap_output(&mut out).unwrap();
    w.write_all(secret.as_bytes()).unwrap();
    w.finish().unwrap();
    let pos = out.windows(4).position(|x| x == b" 10\n").unwrap();
    out[pos + 1..pos + 3].copy_from_slice(b"23");
    let started = std::time::Instant::now();
    assert_eq!(
        container::unwrap_recovery(&out, PASS)
            .unwrap_err()
            .number_text(),
        "BAK-004"
    );
    assert!(started.elapsed().as_secs() < 5, "not computed");
}

/// 決め19：鍵が揃っていない端末は BAK-013、身元の無い端末は BAK-014。
#[test]
fn preconditions_bak013_bak014() {
    let root = tempdir();
    let fresh = env_in(&root.join("fresh"), false);
    let d = ready_dest(&fresh, &root, "usb-f");
    assert_eq!(
        Writer::new(&fresh)
            .create(&d, BackupKind::Full)
            .unwrap_err()
            .number_text(),
        "BAK-014"
    );
    let env = env_in(&root.join("a"), true);
    let da = ready_dest(&env, &root, "usb-a");
    let (other, _) = RecoveryKey::generate();
    env.settings
        .set(keys::RECOVERY_PUBLIC, Value::String(other.public))
        .unwrap();
    assert_eq!(
        Writer::new(&env)
            .create(&da, BackupKind::Full)
            .unwrap_err()
            .number_text(),
        "BAK-013"
    );
    assert_eq!(
        set_passphrase(&env, PASS).unwrap_err().number_text(),
        "BAK-013"
    );
}

/// 決め33・BM10：前の名の設定を移し、使わなくなった名を消す。
#[test]
fn migrate_settings_moves_old_names() {
    let root = tempdir();
    let env = env_in(&root, true);
    env.settings
        .set("device.backup.recovery_wrapped", json!("d3JhcA=="))
        .unwrap();
    env.settings
        .set("device.backup.include_originals", json!(false))
        .unwrap();
    env.settings
        .set(
            "device.backup.last_reachable_at",
            json!("2026-01-01T00:00:00Z"),
        )
        .unwrap();
    migrate_settings(&env).unwrap();
    assert_eq!(
        env.settings.get(keys::RECOVERY_WRAPPED),
        Some(json!("d3JhcA=="))
    );
    assert_eq!(
        env.settings.get(keys::INCLUDE_ORIGINALS),
        Some(json!(false))
    );
    let all = env.settings.all();
    for old in [
        "device.backup.recovery_wrapped",
        "device.backup.include_originals",
        "device.backup.last_reachable_at",
    ] {
        assert!(all.get(old).is_none_or(|e| e.value.is_null()), "{old}");
    }
    // 2度目は何もしない
    migrate_settings(&env).unwrap();
    assert_eq!(
        env.settings.get(keys::RECOVERY_WRAPPED),
        Some(json!("d3JhcA=="))
    );
}

// ---------------------------------------------------------------------------
// 目録と入れる物

#[test]
fn manifest_selects_follow_chapter8_2_1() {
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
    let planned: Vec<String> = walk_selected(&data, &[3])
        .into_iter()
        .map(|(rel, _, _)| rel)
        .collect();
    assert!(planned.contains(&"identity/history/DEV.jsonl".to_string()));
    assert!(planned.contains(&"cases/C1/evidence/x.wacz".to_string()));
    assert!(planned.contains(&"reference/3/index.json".to_string()));
    assert!(planned.contains(&"chain-heads.json".to_string()));
    assert!(!planned.contains(&"reference/4/index.json".to_string()));
    assert!(!planned.contains(&"works/index.json".to_string()));
    assert!(!planned.contains(&"sessions/s1/lock".to_string()));
    assert!(!planned
        .iter()
        .any(|p| p.starts_with("state/") || p.starts_with("migration-backup/")));
    assert_eq!(
        walk_selected(&data, &[])
            .iter()
            .filter(|(rel, _, _)| rel.starts_with("reference/"))
            .count(),
        2
    );
    assert!(!selects("state/seq", &[]));
    assert!(!selects("other.json", &[]));
    assert_eq!(
        parse_backup_name("backup-20261003-120000-3.nrsdbak"),
        Some(("20261003-120000".into(), 3))
    );
    assert_eq!(parse_backup_name("other.nrsdbak"), None);
}

/// 決め38：名の日時は端末の地方時。
#[test]
fn backup_name_uses_local_time() {
    use time::format_description::well_known::Rfc3339;
    let t = time::OffsetDateTime::parse("2026-12-10T23:30:05Z", &Rfc3339).unwrap();
    assert_eq!(
        stamp_at(t, time::UtcOffset::from_hms(9, 0, 0).unwrap()),
        "20261211-083005"
    );
    assert_eq!(stamp_at(t, time::UtcOffset::UTC), "20261210-233005");
}

// ---------------------------------------------------------------------------
// 作る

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
    let f1 = written(Writer::new(&env).create(&dest, BackupKind::Diff));
    assert_eq!(f1.manifest.kind, BackupKind::Full, "連なりが無ければ全体");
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
    assert!(is_empty_dir(&env.snap_root()), "写しは消える");
    // 目録と端末の署名が中の ZIP の最後の2つ（署名が最後。決め44）
    let sk = RecoveryKey::secret(&env).unwrap();
    let mut a = container::open_inner(&f1.path, &sk).unwrap();
    let last = a.len() - 1;
    assert_eq!(
        a.by_index(last).unwrap().name().unwrap(),
        container::MANIFEST_SIG
    );
    assert_eq!(
        a.by_index(last - 1).unwrap().name().unwrap(),
        container::MANIFEST
    );
    drop(a);
    let o = Reader::new(&env)
        .open(&f1.path, &Secret::Passphrase(PASS))
        .unwrap();
    assert_eq!(o.manifest, f1.manifest);
    drop(o);
    // 変わった物が無ければ書かない（帳簿だけの変わりも同じ）
    assert_eq!(
        Writer::new(&env).create(&dest, BackupKind::Diff).unwrap(),
        BackupOutcome::UpToDate
    );
    assert_eq!(backups_in(&dest.path).len(), 1);
    // 足せば新しい物だけの差分
    append_status(&env, 2);
    let f2 = written(Writer::new(&env).create(&dest, BackupKind::Diff));
    assert_eq!(f2.manifest.kind, BackupKind::Diff);
    assert_eq!(f2.manifest.seq, 2);
    assert_eq!(f2.manifest.chain_id, f1.manifest.chain_id);
    assert_eq!(f2.manifest.parent_sha256, Some(f1.manifest.sha256()));
    assert!(f2
        .manifest
        .files
        .iter()
        .any(|f| f.path.contains(&case_id(2))));
    assert!(!f2
        .manifest
        .files
        .iter()
        .any(|f| f.path.contains(&format!("{}/evidence", case_id(1)))));
    assert!(!f2
        .manifest
        .files
        .iter()
        .any(|f| f.path.starts_with("keys/")));
    let st = dest_state(&env, &dest.id);
    assert_eq!(st.written.len(), 2);
    assert_eq!(
        st.chain_public,
        RecoveryKey::from_settings(&env).map(|k| k.public)
    );
    // 外側の形
    let blob = container::read_recovery_blob(&f1.path).unwrap();
    assert!(blob.starts_with(b"age-encryption.org/v1"));
}

/// 決め29・42：変わった物が無ければ差分を書かず、控えが最新になった日時は進む。
#[test]
fn unchanged_data_writes_no_diff() {
    let root = tempdir();
    let a = env_in(&root.join("a"), true);
    let da = ready_dest(&a, &root, "usb-a");
    append_status(&a, 1);
    written(Writer::new(&a).create(&da, BackupKind::Full));
    let n = backups_in(&da.path).len();
    a.settings
        .set(keys::LAST_BACKUP_AT, json!("2026-01-01T00:00:00Z"))
        .unwrap();
    assert_eq!(
        Writer::new(&a).create(&da, BackupKind::Diff).unwrap(),
        BackupOutcome::UpToDate
    );
    assert_eq!(backups_in(&da.path).len(), n, "no empty diff");
    assert_ne!(
        a.settings.get(keys::LAST_BACKUP_AT),
        Some(json!("2026-01-01T00:00:00Z"))
    );
}

/// 第8章 5.6「古い控えを上書きしない」と core-store の B-021：置き場は他の端末も書く（Cloud の同期フォルダー）ので、
/// 名が有るかを見てから置くのでなく、上書きしない置き換えで置く（段2設計の実装の監査 BM15）。先の無い記号の
/// リンクは「有るか」の確かめには無いと見え、名の項目はある（確かめと置き換えの間に他の端末のファイルが現れた形）。
#[cfg(unix)]
#[test]
fn backup_never_replaces_an_entry_that_appears_under_its_name() {
    let root = tempdir();
    let env = env_in(&root, true);
    let dest = ready_dest(&env, &root, "usb");
    append_status(&env, 1);
    // 今の前後の名（最初の全体なので seq は1）に先の無い記号のリンクを置く
    let start = core_common::clock::now() - time::Duration::seconds(5);
    let mut planted = Vec::new();
    for s in 0..120 {
        let t = start + time::Duration::seconds(s);
        let p = dest
            .path
            .join(format!("backup-{}-1.{EXT}", crate::writer::stamp_local(t)));
        if std::fs::symlink_metadata(&p).is_err() {
            std::os::unix::fs::symlink(root.join("nowhere"), &p).unwrap();
            planted.push(p);
        }
    }
    let f = written(Writer::new(&env).create(&dest, BackupKind::Full));
    for p in &planted {
        assert!(
            std::fs::symlink_metadata(p)
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(false),
            "{} を置き換えた",
            p.display()
        );
    }
    assert!(!planted.contains(&f.path));
    assert!(f.path.is_file());
}

/// 進みを集め、済みが閾（MB）に届いたら取り消す受け口（決め43 の試験）。
fn cancel_at(mb: u32) -> (Job, Arc<std::sync::Mutex<Vec<Progress>>>) {
    let cancel = Cancel::new();
    let c2 = cancel.clone();
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let s2 = seen.clone();
    let job = Job {
        progress: Some(Arc::new(move |p: Progress| {
            if p.done >= mb {
                c2.request();
            }
            s2.lock().unwrap().push(p);
        })),
        cancel: Some(cancel),
        ..Job::default()
    };
    (job, seen)
}

/// 決め43（台帳 BAK-015）：作成の取り消しは、一時のファイルも写しも残さず、置き場の状態と帳簿を変えない。
#[test]
fn cancelled_create_leaves_nothing() {
    let root = tempdir();
    let env = env_in(&root, true);
    let dest = ready_dest(&env, &root, "usb");
    append_status(&env, 1);
    written(Writer::new(&env).create(&dest, BackupKind::Full));
    append_status(&env, 2);
    let state_before = dest_state(&env, &dest.id);
    let at_before = env.settings.get(keys::LAST_BACKUP_AT);
    let err_before = env.settings.get(keys::LAST_ERROR);
    let files_before = backups_in(&dest.path);
    // 1項目を書いた後（済みが 1 MB を示した時）に取り消す
    let (job, seen) = cancel_at(1);
    let e = Writer::new(&env)
        .with_job(job)
        .create(&dest, BackupKind::Full)
        .unwrap_err();
    assert_eq!(e.number_text(), "BAK-015");
    assert!(seen.lock().unwrap().iter().any(|p| p.done >= 1));
    assert_eq!(backups_in(&dest.path), files_before);
    assert!(std::fs::read_dir(&dest.path)
        .unwrap()
        .flatten()
        .all(|e| !e.file_name().to_string_lossy().ends_with(".tmp")));
    assert_eq!(dest_state(&env, &dest.id), state_before);
    assert_eq!(env.settings.get(keys::LAST_BACKUP_AT), at_before);
    assert_eq!(env.settings.get(keys::LAST_ERROR), err_before);
    assert!(!env.progress_path().exists());
    assert!(is_empty_dir(&env.snap_root()));
    // 取り消した後の作成は前の連なりに続く
    let f = written(Writer::new(&env).create(&dest, BackupKind::Diff));
    assert_eq!(f.manifest.seq, 2);
}

/// 決め43（台帳 BAK-015）：取り込みの取り消しは展開の間だけ受け、今の記録・鍵・設定に触れない。
#[test]
fn cancelled_restore_applies_nothing() {
    let root = tempdir();
    let env = env_in(&root.join("a"), true);
    let dest = ready_dest(&env, &root, "usb");
    append_status(&env, 1);
    append_status(&env, 2);
    let f1 = written(Writer::new(&env).create(&dest, BackupKind::Full));
    // 回復の鍵で開く（合言葉の scrypt を回さない。取り消しの道は同じ）
    let secret = RecoveryKey::secret(&env).unwrap();
    let env2 = env_in(&root.join("b"), false);
    let settings_before = env2.settings.all();
    let (job, seen) = cancel_at(1);
    let e = Reader::new(&env2)
        .with_job(job)
        .restore(&f1.path, &Secret::RecoveryKey(&secret), None, false)
        .unwrap_err();
    assert_eq!(e.number_text(), "BAK-015");
    assert!(seen.lock().unwrap().iter().any(|p| p.done >= 1));
    assert!(env2.identity.current().is_none());
    assert!(!env2.keystore.has_keys().unwrap());
    for n in [1, 2] {
        assert!(!env2
            .paths
            .data_dir()
            .join("cases")
            .join(case_id(n))
            .exists());
    }
    assert_eq!(env2.settings.all(), settings_before);
    assert!(!env2.progress_path().exists());
    assert!(is_empty_dir(&env2.stage_root()));
    // 取り消さなければ同じ控えから戻せる
    let r = Reader::new(&env2)
        .restore(&f1.path, &Secret::RecoveryKey(&secret), None, false)
        .unwrap();
    assert!(r.keys_imported);
}

/// 決め43：作成の進みは MB で、全体は変わらず、済みは減らず、最後に全体に届く。
#[test]
fn create_reports_progress_in_mb() {
    let root = tempdir();
    let env = env_in(&root, true);
    let dest = ready_dest(&env, &root, "usb");
    append_status(&env, 1);
    let seen = Arc::new(std::sync::Mutex::new(Vec::<Progress>::new()));
    let s2 = seen.clone();
    let job = Job {
        progress: Some(Arc::new(move |p: Progress| s2.lock().unwrap().push(p))),
        ..Job::default()
    };
    written(
        Writer::new(&env)
            .with_job(job)
            .create(&dest, BackupKind::Full),
    );
    let seen = seen.lock().unwrap();
    assert!(seen.len() >= 2, "{seen:?}");
    let total = seen[0].total;
    assert!(total >= 1);
    assert_eq!(seen[0].done, 0);
    assert!(seen.iter().all(|p| p.total == total), "{seen:?}");
    assert!(seen.windows(2).all(|w| w[0].done <= w[1].done), "{seen:?}");
    assert_eq!(seen.last().unwrap().done, total);
}

/// 決め43：作成は1つ。鍵を他が持つ間、裏の作成とまとめ直しは飛ばし、待つ作成は鍵が外れてから作り、
/// 待つ間も取り消せる。
#[test]
fn second_create_waits_and_background_skips() {
    let root = tempdir();
    let env = env_in(&root, true);
    let dest = ready_dest(&env, &root, "usb");
    append_status(&env, 1);
    let lock_dir = env.paths.state_dir().join("backup-create");
    let lock = core_store::session_lock::SessionLock::acquire(&lock_dir).unwrap();
    assert!(Scheduler::new(&env).run_all().is_empty());
    assert!(Scheduler::new(&env).consolidate().unwrap().is_empty());
    assert_eq!(
        Writer::new(&env)
            .with_job(Job {
                wait_for_lock: false,
                ..Job::default()
            })
            .create(&dest, BackupKind::Full)
            .unwrap(),
        BackupOutcome::Skipped
    );
    assert!(backups_in(&dest.path).is_empty());
    assert_eq!(env.settings.get(keys::LAST_CONSOLIDATED), None);
    // 待つ作成は取り消せる
    let cancel = Cancel::new();
    cancel.request();
    let e = Writer::new(&env)
        .with_job(Job {
            cancel: Some(cancel),
            ..Job::default()
        })
        .create(&dest, BackupKind::Full)
        .unwrap_err();
    assert_eq!(e.number_text(), "BAK-015");
    // 鍵が外れれば待つ作成が作る
    let started = std::time::Instant::now();
    let h = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(1500));
        drop(lock);
    });
    written(Writer::new(&env).create(&dest, BackupKind::Full));
    assert!(started.elapsed() >= std::time::Duration::from_millis(1400));
    h.join().unwrap();
}

/// 決め20：作る途中（読み直しの前）・開いている間・戻した後に、平文の鍵も平文の中の ZIP もディスクに無い。
#[test]
fn no_plaintext_keys_or_inner_zip_on_disk() {
    let root = tempdir();
    let a = env_in(&root.join("a"), true);
    let da = ready_dest(&a, &root, "usb-a");
    let signing = a.keystore.export_keys().unwrap().signing.to_vec();
    let seen = std::cell::Cell::new(None::<PathBuf>);
    let f = match Writer::new(&a)
        .create_with(&da, BackupKind::Full, &|_tmp| {
            seen.set(plaintext_keys_on_disk(&root.join("a"), &signing));
        })
        .unwrap()
    {
        BackupOutcome::Written { file } => *file,
        other => panic!("{other:?}"),
    };
    assert!(seen.take().is_none(), "while creating");
    let opened = Reader::new(&a)
        .open(&f.path, &Secret::Passphrase(PASS))
        .unwrap();
    let found = plaintext_keys_on_disk(&root.join("a"), &signing);
    assert!(found.is_none(), "plaintext keys at {found:?}");
    drop(opened);
    let b = env_in(&root.join("b"), false);
    Reader::new(&b)
        .restore(&f.path, &Secret::Passphrase(PASS), None, false)
        .unwrap();
    assert!(plaintext_keys_on_disk(&root.join("b"), &signing).is_none());
}

/// 決め27・42：原本は名が `known` にあれば読まない。読んだ物は作品データの値と同じ時だけ入れる。
#[test]
fn originals_are_checked_once_and_changed_ones_skipped() {
    let d = tempdir();
    let src = d.join("o.cr3");
    std::fs::write(&src, b"raw1").unwrap();
    let sha = core_common::hash::hex(&core_common::hash::sha256(b"raw1"));
    let o = PlannedOriginal {
        zip_path: format!("data/originals/{sha}.cr3"),
        source: src.clone(),
        sha256: sha.clone(),
        work: "W1".into(),
    };
    let (p, s) = pick_originals(vec![o.clone()], &BTreeMap::new(), true).unwrap();
    assert_eq!((p.len(), s.len()), (1, 0));
    assert_eq!(p[0].1, 4);
    std::fs::write(&src, b"raw2").unwrap();
    let mut known = BTreeMap::new();
    known.insert(
        o.zip_path.clone(),
        Known {
            sha256: sha,
            size: Some(4),
            mtime_ns: None,
        },
    );
    let (p, s) = pick_originals(vec![o.clone()], &known, false).unwrap();
    assert!(
        p.is_empty() && s.is_empty(),
        "known originals are not read again"
    );
    let (p, s) = pick_originals(vec![o], &BTreeMap::new(), false).unwrap();
    assert!(p.is_empty());
    assert_eq!(s, vec!["W1".to_string()]);
}

/// 決め47：控えに入れる原本は、自分の端末が今の場所を記録した原本のファイルの全部（本体と RAW の版。今の場所は結び
/// 付け直しの後）。第8章 5.5「原本そのもの（RAW・現像前）を控えに含める」。
#[test]
fn backup_plan_includes_raw_and_relinked_originals() {
    use core_common::ids::WorkId;
    use core_sign::model::OriginalVersion;
    use core_sign::works::Works;
    let root = tempdir();
    let env = env_in(&root, true);
    let works = Works::new(
        env.chain.clone(),
        env.work_index.clone(),
        env.paths.data_dir(),
    );
    let write = |p: &Path, b: &[u8]| {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, b).unwrap();
        core_common::hash::hex(&core_common::hash::sha256(b))
    };
    // 作品1：本体の原本を動かして結び付け直す
    let p1 = root.join("photos/a.jpg");
    let sha_a = write(&p1, b"original-a");
    let w1 = core_sign::testing::sample_work(WorkId::from_bits(1), &p1, "B1");
    works.append_work(&w1, 2026).unwrap();
    let moved = root.join("moved/a.jpg");
    std::fs::create_dir_all(moved.parent().unwrap()).unwrap();
    std::fs::rename(&p1, &moved).unwrap();
    works.link_original(&w1.id.display, &moved).unwrap();
    // 作品2：RAW の版
    let p2 = root.join("photos/b.jpg");
    write(&p2, b"original-b");
    let raw = root.join("photos/b.cr3");
    let sha_raw = write(&raw, b"raw-b");
    let mut w2 = core_sign::testing::sample_work(WorkId::from_bits(2), &p2, "B1");
    w2.original.versions.push(OriginalVersion {
        sha256: sha_raw.clone(),
        path: raw.to_string_lossy().to_string(),
        kind: "raw".into(),
        at: "2026-10-03T00:00:00Z".into(),
    });
    works.append_work(&w2, 2026).unwrap();
    let own = env.chain.signer().device_id().display();
    let planned = crate::manifest::plan_originals(&works.own_original_files(&own));
    let names: Vec<String> = planned.iter().map(|o| o.zip_path.clone()).collect();
    assert!(
        names.contains(&format!("data/originals/{sha_a}.jpg")),
        "結び付け直した本体 {names:?}"
    );
    assert!(
        names.contains(&format!("data/originals/{sha_raw}.cr3")),
        "RAW の版 {names:?}"
    );
}

/// 決め49：原本の見積もりは、控えに入れる原本の集合（決め47）の数と今のファイルの大きさの和（同じ SHA-256 は1つ）。
#[test]
fn originals_estimate_counts_planned_files() {
    use core_common::ids::WorkId;
    use core_sign::model::OriginalVersion;
    use core_sign::works::Works;
    let root = tempdir();
    let env = env_in(&root, true);
    let works = Works::new(
        env.chain.clone(),
        env.work_index.clone(),
        env.paths.data_dir(),
    );
    let write = |p: &Path, b: &[u8]| {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, b).unwrap();
        core_common::hash::hex(&core_common::hash::sha256(b))
    };
    // 作品データに原本が無い時は0
    assert_eq!(
        Writer::new(&env).originals_estimate(),
        OriginalsEstimate { count: 0, bytes: 0 }
    );
    let p1 = root.join("photos/a.jpg");
    write(&p1, b"original-a");
    let w1 = core_sign::testing::sample_work(WorkId::from_bits(1), &p1, "B1");
    works.append_work(&w1, 2026).unwrap();
    let p2 = root.join("photos/b.jpg");
    write(&p2, b"original-b2");
    let raw = root.join("photos/b.cr3");
    let sha_raw = write(&raw, b"raw-b");
    let mut w2 = core_sign::testing::sample_work(WorkId::from_bits(2), &p2, "B1");
    w2.original.versions.push(OriginalVersion {
        sha256: sha_raw,
        path: raw.to_string_lossy().to_string(),
        kind: "raw".into(),
        at: "2026-10-03T00:00:00Z".into(),
    });
    works.append_work(&w2, 2026).unwrap();
    // 作品1と同じファイルを原本に持つ作品3（同じ SHA-256 は1つに数える）
    let w3 = core_sign::testing::sample_work(WorkId::from_bits(3), &p1, "B2");
    works.append_work(&w3, 2026).unwrap();
    assert_eq!(
        Writer::new(&env).originals_estimate(),
        OriginalsEstimate {
            count: 3,
            bytes: (b"original-a".len() + b"original-b2".len() + b"raw-b".len()) as u64
        }
    );
}

/// 決め48：原本が入っている置き場は、置き場ごとの帳簿の名 `data/originals/<SHA-256>.<拡張子>` から（控えを開かない）。
#[test]
fn originals_in_destinations_reads_ledger() {
    let root = tempdir();
    let env = env_in(&root, true);
    let (d, _) = add_dest(&env, &root, "usb");
    let sha = "a".repeat(64);
    let mut st = DestState::load(&env, &d.id);
    st.known.insert(
        format!("data/originals/{sha}.cr3"),
        Known {
            sha256: sha.clone(),
            size: Some(4),
            mtime_ns: None,
        },
    );
    st.save(&env, &d.id).unwrap();
    let hits = crate::writer::originals_in_destinations(&env, &sha);
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(hits[0].path, d.path.to_string_lossy());
    assert!(crate::writer::originals_in_destinations(&env, &"b".repeat(64)).is_empty());
}

/// 決め34：置き場ごとの状態は形の名を持ち、前の形（`known` が名 → SHA-256）は読んで移す。読めなければ空。
#[test]
fn dest_state_has_schema_and_legacy_state_is_read() {
    let root = tempdir();
    let env = env_in(&root, true);
    let dir = env.state_dir_for("d1");
    std::fs::create_dir_all(&dir).unwrap();
    let sha = "a".repeat(64);
    std::fs::write(
        dir.join("state.json"),
        json!({"written": ["/x/backup-20261001-000000-1.nrsdbak"], "known": {"data/x": sha}})
            .to_string(),
    )
    .unwrap();
    let st = DestState::load(&env, "d1");
    assert_eq!(st.written.len(), 1);
    assert_eq!(st.known.get("data/x").map(|k| k.sha256.clone()), Some(sha));
    assert_eq!(st.known.get("data/x").and_then(|k| k.size), None);
    st.save(&env, "d1").unwrap();
    let v: Value = serde_json::from_slice(&std::fs::read(dir.join("state.json")).unwrap()).unwrap();
    assert_eq!(v["schema"], json!("nrsd.backup_dest_state/1"));
    assert_eq!(DestState::load(&env, "d1"), st);
    std::fs::write(dir.join("state.json"), b"not json").unwrap();
    assert_eq!(DestState::load(&env, "d1"), DestState::default());
}

// ---------------------------------------------------------------------------
// 戻す

/// BAK-005・BAK-006・BAK-003
#[test]
fn reader_rejects_newer_app_and_tampered_content() {
    let root = tempdir();
    let env = env_in(&root, true);
    let (key, secret) = RecoveryKey::generate();
    let wrapped = container::wrap_recovery(&secret, PASS).unwrap();
    let build = |m: &Manifest, bad: bool| -> PathBuf {
        let d = tempdir();
        let out = d.join(format!("backup-20261003-000000-1.{EXT}"));
        let b = |w: &mut container::InnerWriter<'_>| {
            w.add_bytes("data/file.txt", b"hello")?;
            Ok(m.clone())
        };
        if bad {
            container::write_container_tampered(&out, &key.public, &wrapped, b, &|m| {
                m.files[0].sha256 = "0".repeat(64);
            })
            .unwrap();
        } else {
            container::write_container(&out, &key.public, &wrapped, None, b).unwrap();
        }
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
        .restore(
            &bad,
            &Secret::Passphrase(PASS),
            Some(MergePolicy::Fresh),
            false,
        )
        .unwrap_err();
    assert_eq!(e.number_text(), "BAK-006");
    assert!(is_empty_dir(&env.stage_root()), "stage removed");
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
    let env = env_in(&root.join("a"), true);
    let dest = ready_dest(&env, &root, "usb");
    append_status(&env, 1);
    let f1 = written(Writer::new(&env).create(&dest, BackupKind::Full));
    let code = env.identity.current().unwrap().notice_code.display();
    // 新しい端末
    let env2 = env_in(&root.join("b"), false);
    assert!(env2.identity.current().is_none());
    let r = Reader::new(&env2)
        .restore(&f1.path, &Secret::Passphrase(PASS), None, false)
        .unwrap();
    assert_eq!(r.policy, Some(MergePolicy::Fresh));
    assert!(r.keys_imported);
    assert!(r.rows_added >= 1, "{r:?}");
    assert!(r.rows_rejected.is_empty() && r.rejected_streams.is_empty());
    assert!(r.files_copied >= 2);
    assert_eq!(r.applied_seqs, vec![1]);
    assert!(env2.keystore.has_keys().unwrap());
    assert_eq!(env2.identity.current().unwrap().notice_code.display(), code);
    assert!(env2
        .paths
        .data_dir()
        .join("identity/profile.json")
        .is_file());
    assert_eq!(
        env2.paths
            .data_dir()
            .join("cases")
            .join(case_id(1))
            .join("evidence")
            .read_dir()
            .unwrap()
            .count(),
        1
    );
    assert!(!env2.progress_path().exists());
    assert!(is_empty_dir(&env2.stage_root()));
    // 同じ端末に再び（同じルート）：行は増えず、拒否も無い
    let r2 = Reader::new(&env)
        .restore(&f1.path, &Secret::Passphrase(PASS), None, false)
        .unwrap();
    assert_eq!(r2.policy, Some(MergePolicy::SameRoot));
    assert_eq!(r2.rows_added, 0);
    assert!(r2.rows_rejected.is_empty());
    // 違うルート
    let env3 = env_in(&root.join("c"), true);
    ready_dest(&env3, &root, "usb-c");
    assert_ne!(env3.identity.current().unwrap().notice_code.display(), code);
    assert_eq!(
        Reader::new(&env3)
            .restore(&f1.path, &Secret::Passphrase(PASS), None, false)
            .unwrap_err()
            .number_text(),
        "BAK-007"
    );
    assert_eq!(
        Reader::new(&env3)
            .restore(
                &f1.path,
                &Secret::Passphrase(PASS),
                Some(MergePolicy::Cancel),
                false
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
            false,
        )
        .unwrap();
    assert!(r3.applied.contains(&"replaced".into()));
    assert!(r3.rows_added >= 1);
    assert_eq!(env3.identity.current().unwrap().notice_code.display(), code);
}

/// 決め46（ui の通しの実装の敵対的監査で露見。2026-12-11）：同じルートの取り込みで作業を合わせる時は写真の記録まで
/// 読む（`recover()` は見出しだけで、core-work の `put_raw` は写真の無い作業として書き直し、写真の記録を消す）。
#[test]
fn restore_same_root_keeps_session_photos() {
    let root = tempdir();
    let env = env_in(&root.join("a"), true);
    let dest = ready_dest(&env, &root, "usb");
    let data = env.paths.data_dir().to_path_buf();
    let t = core_work::templates::Templates::new(&data, env.schema.clone())
        .create(Lang::Ja)
        .unwrap();
    let sessions = core_work::sessions::Sessions::new(&data, env.schema.clone());
    let ctx = core_work::model::InsertContext {
        handle: "あや".into(),
        role: core_work::model::Role::Cosplayer,
        accounts: vec![],
        grantor: None,
        grant_id: None,
        coholder: None,
        coholder_role: None,
        shoot: None,
        export_date: "2026-12-11".into(),
        license_short: None,
        work_id: "00000-00000-000".into(),
    };
    let photos = [root.join("p/a.jpg"), root.join("p/b.jpg")];
    let s = sessions
        .create("撮影", &photos, &t, vec![], false, ctx)
        .unwrap();
    assert_eq!(sessions.load(&s.id).unwrap().photos.len(), 2);
    let f1 = written(Writer::new(&env).create(&dest, BackupKind::Full));
    std::fs::remove_dir_all(sessions.dir_of(&s.id)).unwrap();
    let r = Reader::new(&env)
        .restore(&f1.path, &Secret::Passphrase(PASS), None, false)
        .unwrap();
    assert_eq!(r.policy, Some(MergePolicy::SameRoot));
    let back = sessions.load(&s.id).unwrap();
    assert_eq!((back.photo_count, back.photos.len()), (2, 2));
}

/// 決め23：差分のファイルを選んでも、同じ連なりの全体と前の差分を順に当てる（鍵と身元も戻る）。
#[test]
fn restore_from_a_picked_diff_applies_the_whole_chain() {
    let root = tempdir();
    let a = env_in(&root.join("a"), true);
    let da = ready_dest(&a, &root, "usb-a");
    append_status(&a, 1);
    written(Writer::new(&a).create(&da, BackupKind::Full));
    append_status(&a, 2);
    written(Writer::new(&a).create(&da, BackupKind::Diff));
    append_status(&a, 3);
    let last = written(Writer::new(&a).create(&da, BackupKind::Diff));
    let b = env_in(&root.join("b"), false);
    let r = Reader::new(&b)
        .restore(&last.path, &Secret::Passphrase(PASS), None, false)
        .unwrap();
    assert!(r.keys_imported, "keys come from the full backup");
    assert_eq!(r.applied_seqs, vec![1, 2, 3]);
    assert!(b.identity.current().is_some());
    for n in 1..=3 {
        assert!(
            b.paths.data_dir().join("cases").join(case_id(n)).is_dir(),
            "case {n}"
        );
    }
}

/// 決め22：連なりに欠けがあれば、何も当てずに BAK-010（引数に欠けた seq）。手前までも選べる。
#[test]
fn chain_gap_applies_nothing_unless_stop_at_gap() {
    let root = tempdir();
    let a = env_in(&root.join("a"), true);
    let da = ready_dest(&a, &root, "usb-a");
    append_status(&a, 1);
    let first = written(Writer::new(&a).create(&da, BackupKind::Full));
    append_status(&a, 2);
    let second = written(Writer::new(&a).create(&da, BackupKind::Diff));
    append_status(&a, 3);
    let third = written(Writer::new(&a).create(&da, BackupKind::Diff));
    std::fs::remove_file(&second.path).unwrap();
    let b = env_in(&root.join("b"), false);
    let e = Reader::new(&b)
        .restore(&third.path, &Secret::Passphrase(PASS), None, false)
        .unwrap_err();
    assert_eq!(e.number_text(), "BAK-010");
    assert_eq!(e.args, vec![Arg::Number(2)]);
    assert!(b.identity.current().is_none(), "nothing applied");
    let r = Reader::new(&b)
        .restore(&third.path, &Secret::Passphrase(PASS), None, true)
        .unwrap();
    assert_eq!(r.applied_seqs, vec![1]);
    assert!(b.paths.data_dir().join("cases").join(case_id(1)).is_dir());
    assert!(!b.paths.data_dir().join("cases").join(case_id(3)).is_dir());
    // 全体が無ければ欠けは1
    std::fs::remove_file(&first.path).unwrap();
    let c = env_in(&root.join("c"), false);
    let e = Reader::new(&c)
        .restore(&third.path, &Secret::Passphrase(PASS), None, true)
        .unwrap_err();
    assert_eq!(e.args, vec![Arg::Number(1)]);
}

/// 決め23：同じフォルダーの他の人の控えは開けないので飛ばす。
#[test]
fn other_roots_backups_in_the_folder_are_skipped() {
    let root = tempdir();
    let shared = root.join("shared");
    std::fs::create_dir_all(&shared).unwrap();
    let a = env_in(&root.join("a"), true);
    let (da, _) = Destinations::new(&a)
        .add(DestKind::Removable { label: "s".into() }, &shared)
        .unwrap();
    set_passphrase(&a, PASS).unwrap();
    let c = env_in(&root.join("c"), true);
    let (dc, _) = Destinations::new(&c)
        .add(DestKind::Removable { label: "s".into() }, &shared)
        .unwrap();
    set_passphrase(&c, PASS).unwrap();
    written(Writer::new(&c).create(&dc, BackupKind::Full));
    append_status(&a, 1);
    let fa = written(Writer::new(&a).create(&da, BackupKind::Full));
    let b = env_in(&root.join("b"), false);
    let r = Reader::new(&b)
        .restore(&fa.path, &Secret::Passphrase(PASS), None, false)
        .unwrap();
    assert_eq!(r.applied_seqs, vec![1]);
    assert_eq!(
        b.identity.current().unwrap().notice_code.display(),
        a.identity.current().unwrap().notice_code.display()
    );
}

/// 決め24：行の電子署名の壊れた stream は置かず、`rejected_streams` に。ほかは置く。
#[test]
fn fresh_restore_rejects_a_stream_with_a_bad_row() {
    let root = tempdir();
    let a = env_in(&root.join("a"), true);
    let da = ready_dest(&a, &root, "usb-a");
    append_status(&a, 1);
    append_status(&a, 2);
    // 事件1の stream の行の署名を壊す（先端は合わせない）
    let device = a.chain.signer().device_id().display();
    let file = a
        .paths
        .data_dir()
        .join(format!("cases/{}/status/{device}.jsonl", case_id(1)));
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, text.replace("registered", "Registered")).unwrap();
    let f = written(Writer::new(&a).create(&da, BackupKind::Full));
    let b = env_in(&root.join("b"), false);
    let r = Reader::new(&b)
        .restore(&f.path, &Secret::Passphrase(PASS), None, false)
        .unwrap();
    assert_eq!(
        r.rejected_streams,
        vec![format!("cases/{}/status/{device}", case_id(1))]
    );
    assert!(!b
        .paths
        .data_dir()
        .join(format!("cases/{}/status/{device}.jsonl", case_id(1)))
        .exists());
    assert!(b
        .paths
        .data_dir()
        .join(format!("cases/{}/status/{device}.jsonl", case_id(2)))
        .is_file());
}

/// BM1：一時の場所の空きが足りなければ展開を始めない（BAK-008）。
#[test]
fn restore_needs_room_to_stage() {
    let root = tempdir();
    let a = env_in(&root.join("a"), true);
    let da = ready_dest(&a, &root, "usb-a");
    append_status(&a, 1);
    let f = written(Writer::new(&a).create(&da, BackupKind::Full));
    let b = env_in(&root.join("b"), false);
    let mut reader = Reader::new(&b);
    reader.free_override = Some(10);
    assert_eq!(
        reader
            .restore(&f.path, &Secret::Passphrase(PASS), None, false)
            .unwrap_err()
            .number_text(),
        "BAK-008"
    );
    assert!(b.identity.current().is_none());
}

/// 決め33：控えから戻した2台目の端末も控えを作れる（回復の鍵の秘密鍵と合言葉の包みを受け継ぐ）。
#[test]
fn second_device_restore_can_back_up() {
    let root = tempdir();
    let a = env_in(&root.join("a"), true);
    let da = ready_dest(&a, &root, "usb-a");
    append_status(&a, 1);
    let f = written(Writer::new(&a).create(&da, BackupKind::Full));
    let b = env_in(&root.join("b"), false);
    Reader::new(&b)
        .restore(&f.path, &Secret::Passphrase(PASS), None, false)
        .unwrap();
    let (db, _) = add_dest(&b, &root, "usb-b");
    let r = Writer::new(&b).create(&db, BackupKind::Diff);
    assert!(r.is_ok(), "{:?}", r.err().map(|e| e.number_text()));
}

/// 決め33・36：別の端末で作り直した鍵は、合言葉を1度入れるまで BAK-013。入れた後の控えは全体から。
#[test]
fn key_recreated_elsewhere_needs_unlock_then_full() {
    let root = tempdir();
    let a = env_in(&root.join("a"), true);
    let da = ready_dest(&a, &root, "usb-a");
    append_status(&a, 1);
    let f = written(Writer::new(&a).create(&da, BackupKind::Full));
    let b = env_in(&root.join("b"), false);
    Reader::new(&b)
        .restore(&f.path, &Secret::Passphrase(PASS), None, false)
        .unwrap();
    let (db, _) = add_dest(&b, &root, "usb-b");
    written(Writer::new(&b).create(&db, BackupKind::Diff));
    // A で作り直し → 同期で設定が B に届いた形
    let new_secret = RecoveryKey::recreate(&a, PASS2).unwrap();
    assert!(new_secret.starts_with("AGE-SECRET-KEY-1"));
    assert_eq!(a.settings.get(keys::HAS_KIT), Some(json!(false)));
    for k in [keys::RECOVERY_PUBLIC, keys::RECOVERY_WRAPPED] {
        b.settings.set(k, a.settings.get(k).unwrap()).unwrap();
    }
    assert_eq!(
        Writer::new(&b)
            .create(&db, BackupKind::Diff)
            .unwrap_err()
            .number_text(),
        "BAK-013"
    );
    assert_eq!(
        RecoveryKey::unlock(&b, PASS).unwrap_err().number_text(),
        "BAK-003"
    );
    RecoveryKey::unlock(&b, PASS2).unwrap();
    let fb = written(Writer::new(&b).create(&db, BackupKind::Diff));
    assert_eq!(fb.manifest.kind, BackupKind::Full, "the chain key changed");
    append_status(&a, 2);
    let fa = written(Writer::new(&a).create(&da, BackupKind::Diff));
    assert_eq!(fa.manifest.kind, BackupKind::Full);
    // 作り直しの合言葉は強さを見る
    assert_eq!(
        RecoveryKey::recreate(&a, "short")
            .unwrap_err()
            .number_text(),
        "BAK-002"
    );
}

/// 決め21：違う個人のルートの控えで置き換える前に、今の記録の全体の控えを1つ作る。
#[test]
fn replace_makes_a_full_backup_first() {
    let root = tempdir();
    let a = env_in(&root.join("a"), true);
    let da = ready_dest(&a, &root, "usb-a");
    let f = written(Writer::new(&a).create(&da, BackupKind::Full));
    let c = env_in(&root.join("c"), true);
    let dc = ready_dest(&c, &root, "usb-c");
    append_status(&c, 2);
    let before = backups_in(&dc.path).len();
    Reader::new(&c)
        .restore(
            &f.path,
            &Secret::Passphrase(PASS),
            Some(MergePolicy::ReplaceAfterBackup),
            false,
        )
        .unwrap();
    let after = backups_in(&dc.path);
    assert_eq!(after.len(), before + 1, "a full backup before replacing");
    // その控えには置き換える前の記録（事件2）が入っている
    let m = container::read_manifest(
        after.last().unwrap(),
        &container::open_identity(after.last().unwrap(), &Secret::Passphrase(PASS)).unwrap(),
    )
    .unwrap();
    assert!(m.files.iter().any(|e| e.path.contains(&case_id(2))));
    // 置き場が無い端末は置き換えない（BAK-009）
    let d = env_in(&root.join("d"), true);
    assert_eq!(
        Reader::new(&d)
            .restore(
                &f.path,
                &Secret::Passphrase(PASS),
                Some(MergePolicy::ReplaceAfterBackup),
                false
            )
            .unwrap_err()
            .number_text(),
        "BAK-009"
    );
    assert_ne!(
        d.identity.current().unwrap().notice_code.display(),
        a.identity.current().unwrap().notice_code.display()
    );
}

/// 段2設計の監査 BM3：置き換えた端末の端末に依らない設定は控えの物、端末ごとの置き場は今の物。
#[test]
fn replace_adopts_the_backups_settings() {
    let root = tempdir();
    let a = env_in(&root.join("a"), true);
    let da = ready_dest(&a, &root, "usb-a");
    let f = written(Writer::new(&a).create(&da, BackupKind::Full));
    let a_public = RecoveryKey::from_settings(&a).unwrap().public;
    let c = env_in(&root.join("c"), true);
    let dc = ready_dest(&c, &root, "usb-c");
    Reader::new(&c)
        .restore(
            &f.path,
            &Secret::Passphrase(PASS),
            Some(MergePolicy::ReplaceAfterBackup),
            false,
        )
        .unwrap();
    assert_eq!(RecoveryKey::from_settings(&c).unwrap().public, a_public);
    let ids: Vec<String> = Destinations::new(&c)
        .all()
        .into_iter()
        .map(|d| d.id)
        .collect();
    assert!(ids.contains(&dc.id), "the device's own destinations stay");
    assert!(
        RecoveryKey::ready(&c).is_ok(),
        "the recovery key is adopted"
    );
}

/// 決め21：置き換えの途中で失敗すれば、今の記録・鍵・設定は元のまま。
#[test]
fn replace_failure_puts_the_old_records_back() {
    let root = tempdir();
    let a = env_in(&root.join("a"), true);
    let da = ready_dest(&a, &root, "usb-a");
    append_status(&a, 1);
    let f = written(Writer::new(&a).create(&da, BackupKind::Full));
    let c = env_in(&root.join("c"), true);
    ready_dest(&c, &root, "usb-c");
    append_status(&c, 2);
    let c_code = c.identity.current().unwrap().notice_code.display();
    let c_public = RecoveryKey::from_settings(&c).unwrap().public;
    let mut reader = Reader::new(&c);
    reader.fail_at = Some(Phase::Applied);
    let e = reader
        .restore(
            &f.path,
            &Secret::Passphrase(PASS),
            Some(MergePolicy::ReplaceAfterBackup),
            false,
        )
        .unwrap_err();
    assert_eq!(e.number_text(), "STO-006");
    c.identity.reload().unwrap();
    assert_eq!(c.identity.current().unwrap().notice_code.display(), c_code);
    assert!(c.paths.data_dir().join("cases").join(case_id(2)).is_dir());
    assert!(!c.paths.data_dir().join("cases").join(case_id(1)).is_dir());
    assert_eq!(RecoveryKey::from_settings(&c).unwrap().public, c_public);
    let leftovers: Vec<_> = std::fs::read_dir(c.paths.state_dir())
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("replaced-"))
        .collect();
    assert!(leftovers.is_empty());
    assert!(!c.progress_path().exists());
}

/// 決め21：置き換えの途中で落ちた後の起動の掃除は、段に応じて戻すか終える。
#[test]
fn crash_during_replace_is_rolled_back_at_startup() {
    use crate::writer::{write_progress, Progress, Restoring};
    let root = tempdir();
    let env = env_in(&root, true);
    let data = env.paths.data_dir().to_path_buf();
    std::fs::create_dir_all(data.join("works")).unwrap();
    std::fs::write(data.join("works/mine.json"), b"mine").unwrap();
    std::fs::write(data.join("consent.json"), b"mine").unwrap();
    let progress = |phase: Phase, aside: &Path| {
        write_progress(
            &env,
            &Progress {
                schema: crate::SCHEMA_PROGRESS.into(),
                started_at: "2026-12-10T00:00:00Z".into(),
                creating: None,
                restoring: Some(Restoring {
                    temp_dir: env.stage_root().join("w").to_string_lossy().into_owned(),
                    source: "x".into(),
                    phase: Some(phase),
                    policy: Some("replace_after_backup".into()),
                    aside_dir: Some(aside.to_string_lossy().into_owned()),
                }),
            },
        )
        .unwrap();
    };
    // 移す途中（works は移した、consent はまだ）
    let aside = env.aside_dir("w1");
    std::fs::create_dir_all(&aside).unwrap();
    std::fs::rename(data.join("works"), aside.join("works")).unwrap();
    progress(Phase::Staged, &aside);
    Writer::cleanup_after_crash(&env);
    assert_eq!(
        std::fs::read(data.join("works/mine.json")).unwrap(),
        b"mine"
    );
    assert_eq!(std::fs::read(data.join("consent.json")).unwrap(), b"mine");
    assert!(!aside.exists());
    // 移し終えて当てた後（鍵の前）
    let aside = env.aside_dir("w2");
    std::fs::create_dir_all(&aside).unwrap();
    std::fs::rename(data.join("works"), aside.join("works")).unwrap();
    std::fs::rename(data.join("consent.json"), aside.join("consent.json")).unwrap();
    std::fs::create_dir_all(data.join("works")).unwrap();
    std::fs::write(data.join("works/theirs.json"), b"theirs").unwrap();
    progress(Phase::Applied, &aside);
    Writer::cleanup_after_crash(&env);
    assert!(data.join("works/mine.json").is_file());
    assert!(!data.join("works/theirs.json").exists());
    assert_eq!(std::fs::read(data.join("consent.json")).unwrap(), b"mine");
    // 鍵を入れた後：新しい方で終える
    let aside = env.aside_dir("w3");
    std::fs::create_dir_all(&aside).unwrap();
    std::fs::rename(data.join("works"), aside.join("works")).unwrap();
    std::fs::create_dir_all(data.join("works")).unwrap();
    std::fs::write(data.join("works/theirs.json"), b"theirs").unwrap();
    progress(Phase::KeysImported, &aside);
    Writer::cleanup_after_crash(&env);
    assert!(data.join("works/theirs.json").is_file());
    assert!(!aside.exists());
    assert!(!env.progress_path().exists());
}

// ---------------------------------------------------------------------------
// 引き継ぎ

/// 第1章 13、決め31・33：引き継ぎは鍵を入れず、印を書く。同じルートの新しい控えで開き直せ、違うルートは BAK-007。
#[test]
fn successor_opens_read_only_without_keys() {
    let root = tempdir();
    let env = env_in(&root.join("a"), true);
    let (dest, secret) = add_dest(&env, &root, "usb");
    let secret = secret.unwrap();
    set_passphrase(&env, PASS).unwrap();
    append_status(&env, 1);
    let f1 = written(Writer::new(&env).create(&dest, BackupKind::Full));
    let env2 = env_in(&root.join("handover"), false);
    let r = Reader::new(&env2)
        .open_as_successor(&f1.path, &secret)
        .unwrap();
    assert!(!r.keys_imported);
    assert!(!env2.keystore.has_keys().unwrap());
    assert!(RecoveryKey::ready(&env2).is_err(), "no recovery key either");
    assert!(Reader::is_successor(&env2));
    assert!(r.applied.contains(&"successor".into()));
    // 同じルートの新しい控えで開き直す
    append_status(&env, 2);
    let f2 = written(Writer::new(&env).create(&dest, BackupKind::Diff));
    env2.identity.reload().unwrap();
    let r2 = Reader::new(&env2)
        .open_as_successor(&f2.path, &secret)
        .unwrap();
    assert_eq!(
        r2.policy,
        Some(MergePolicy::Fresh),
        "replaced, not merged (no keys)"
    );
    assert_eq!(r2.applied_seqs, vec![1, 2]);
    assert!(env2
        .paths
        .data_dir()
        .join("cases")
        .join(case_id(2))
        .is_dir());
    assert!(!env2.keystore.has_keys().unwrap());
    // 違うルートの記録のある置き場では開けない
    let env3 = env_in(&root.join("c"), true);
    assert_eq!(
        Reader::new(&env3)
            .open_as_successor(&f1.path, &secret)
            .unwrap_err()
            .number_text(),
        "BAK-007"
    );
}

// ---------------------------------------------------------------------------
// 置き場・自動の控え・確かめ

/// 取り外せる媒体の検出が3つの OS で口として動く（段1設計 決め53。Windows・macOS は CI の pixels の job で流す。
/// runner に媒体は無いので、誤りでない事だけを見る）。
#[test]
fn detect_removable_runs_on_this_os() {
    let r = crate::destinations::detect_removable();
    assert!(r.is_ok(), "{:?}", r.err());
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

/// 決め39：同じ個人のルートの全体の控えが3つ以上なら、最も古い物を「消してよい」と示す。
#[test]
fn prunable_is_the_oldest_full_of_three() {
    let root = tempdir();
    let env = env_in(&root, true);
    let dest = ready_dest(&env, &root, "usb");
    let f1 = written(Writer::new(&env).create(&dest, BackupKind::Full));
    written(Writer::new(&env).create(&dest, BackupKind::Full));
    let st = || {
        Destinations::new(&env)
            .list()
            .into_iter()
            .find(|s| s.dest.id == dest.id)
            .unwrap()
    };
    assert_eq!(st().prunable, None, "two fulls");
    written(Writer::new(&env).create(&dest, BackupKind::Full));
    assert_eq!(st().prunable, Some(f1.path.clone()));
    // 覚えた要点で2度目は目録を開かない（同じ答え）
    assert_eq!(st().prunable, Some(f1.path));
    assert_eq!(DestState::load(&env, &dest.id).seen.len(), 3);
}

/// 決め29・30：自動の控えは1時間ごと、変わった物が無ければ書かない。止まれば理由を添えて知らせる。
#[test]
fn scheduler_run_due_and_status() {
    let root = tempdir();
    let env = env_in(&root, true);
    let dest = ready_dest(&env, &root, "usb");
    let sch = Scheduler::new(&env);
    assert!(sch.schedule(false), "自動の控えは切れない");
    let now = time::OffsetDateTime::now_utc();
    let made = sch.run_due(now);
    assert_eq!(made.len(), 1);
    assert!(matches!(made[0].1, Ok(BackupOutcome::Written { .. })));
    assert!(!sch.is_due(now), "1時間は空ける");
    assert!(sch.run_due(now).is_empty());
    // 閉じる時は間隔を見ない（変わった物があれば作る。BM14）
    append_status(&env, 1);
    let closing = sch.run_all();
    assert!(matches!(closing[0].1, Ok(BackupOutcome::Written { .. })));
    let later = now + time::Duration::hours(2);
    let r = sch.run_due(later);
    assert!(matches!(r[0].1, Ok(BackupOutcome::UpToDate)), "{r:?}");
    assert!(!sch.status(now).stale);
    let week = now + time::Duration::days(8);
    assert!(sch.status(week).stale);
    assert_eq!(sch.status(week).reason, None);
    // 届かない
    std::fs::remove_dir_all(&dest.path).unwrap();
    assert_eq!(
        Writer::new(&env)
            .create(&dest, BackupKind::Diff)
            .unwrap_err()
            .number_text(),
        "BAK-009"
    );
    assert_eq!(sch.status(week).reason, Some(StaleReason::NoneReachable));
    // 届くが失敗し続ける
    std::fs::create_dir_all(&dest.path).unwrap();
    env.settings
        .set(
            keys::LAST_ERROR,
            json!({"number": "BAK-013", "at": "2026-12-01T00:00:00Z"}),
        )
        .unwrap();
    assert_eq!(
        sch.status(week).reason,
        Some(StaleReason::Error {
            number: "BAK-013".into()
        })
    );
    // 置き場が無い
    Destinations::new(&env).remove(&dest.id).unwrap();
    let s = sch.status(now);
    assert!(s.stale);
    assert_eq!(s.reason, Some(StaleReason::NoDestination));
}

/// 5.6 のまとめ直し：全体を作り、この端末が書いた差分のうち最後の全体より前の物を消す。全体は残す。
#[test]
fn consolidate_keeps_fulls_and_removes_older_diffs() {
    let root = tempdir();
    let env = env_in(&root, true);
    let dest = ready_dest(&env, &root, "usb");
    let sch = Scheduler::new(&env);
    let f0 = written(Writer::new(&env).create(&dest, BackupKind::Full));
    append_status(&env, 1);
    let d1 = written(Writer::new(&env).create(&dest, BackupKind::Diff));
    assert_eq!(d1.manifest.kind, BackupKind::Diff);
    // どこからも参照されない素材はまとめ直しの前に掃除する（第1章 8.4）
    let assets = env.paths.data_dir().join("assets");
    std::fs::create_dir_all(&assets).unwrap();
    let orphan = assets.join("b".repeat(64));
    std::fs::write(&orphan, b"orphan").unwrap();
    let full = sch.consolidate().unwrap();
    assert!(!orphan.exists(), "unreferenced asset swept");
    assert_eq!(full.len(), 1);
    assert_eq!(full[0].manifest.kind, BackupKind::Full);
    let after = list_backups(&dest.path);
    assert_eq!(after.len(), 2, "古い全体は残し、差分は消す");
    assert!(after.iter().all(|b| b.seq == 1));
    assert!(f0.path.exists());
    assert!(!d1.path.exists());
    assert!(!sch.consolidate_due(time::OffsetDateTime::now_utc()));
}

/// 5.5 の月1の確かめ（通る・BAK-011）
#[test]
fn verify_monthly_restores_in_temp_and_reports() {
    let root = tempdir();
    let env = env_in(&root, true);
    let dest = ready_dest(&env, &root, "usb");
    append_status(&env, 1);
    let f1 = written(Writer::new(&env).create(&dest, BackupKind::Full));
    append_status(&env, 2);
    written(Writer::new(&env).create(&dest, BackupKind::Diff));
    let now = time::OffsetDateTime::now_utc();
    let r = Scheduler::new(&env).verify_monthly(now);
    assert_eq!(r.len(), 1);
    assert!(r[0].ok, "{r:?}");
    assert!(r[0].rows_checked >= 2);
    assert_eq!(r[0].files.len(), 2);
    let verified = env.settings.get(keys::LAST_VERIFIED).unwrap();
    assert!(verified.get(&dest.id).is_some());
    assert!(is_empty_dir(&env.work_dir()));
    // 壊す → BAK-011
    let mut bytes = std::fs::read(&f1.path).unwrap();
    let n = bytes.len();
    bytes[n / 2] ^= 0xff;
    std::fs::write(&f1.path, bytes).unwrap();
    let r = Scheduler::new(&env).verify_monthly(now);
    assert!(!r[0].ok);
    assert_eq!(r[0].error.as_deref(), Some("BAK-011"));
}

// ---------------------------------------------------------------------------
// 緊急キット・後片付け

#[test]
fn emergency_kit_is_pdf_with_qr() {
    core_common::text::init(&i18n_dir());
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

/// 決め26：緊急キットの文は文言のファイル（3言語）から。
#[test]
fn kit_texts_come_from_message_files() {
    core_common::text::init(&i18n_dir());
    for lang in [Lang::Ja, Lang::ZhHans, Lang::En] {
        for k in KIT_KEYS {
            let key = format!("core.backup.kit.{k}");
            let t = core_common::text::text(&key, &BTreeMap::new(), lang);
            assert_ne!(t, key, "{key} in {}", lang.tag());
            assert!(!t.trim().is_empty());
        }
    }
}

#[test]
fn cleanup_after_crash_removes_temp_files() {
    let root = tempdir();
    let env = env_in(&root, true);
    let tmp = root.join("dest").join(".backup-x.tmp");
    std::fs::create_dir_all(tmp.parent().unwrap()).unwrap();
    std::fs::write(&tmp, b"partial").unwrap();
    let snap = env.snap_root().join("w1");
    std::fs::create_dir_all(&snap).unwrap();
    let stray = env.stage_root().join("w0");
    std::fs::create_dir_all(&stray).unwrap();
    crate::writer::write_progress(
        &env,
        &crate::writer::Progress {
            schema: crate::SCHEMA_PROGRESS.into(),
            started_at: "2026-10-03T00:00:00Z".into(),
            creating: Some(crate::writer::Creating {
                temp_path: tmp.to_string_lossy().into_owned(),
                dest_id: "d".into(),
                work_dir: None,
                snap_dir: Some(snap.to_string_lossy().into_owned()),
            }),
            restoring: None,
        },
    )
    .unwrap();
    let removed = Writer::cleanup_after_crash(&env);
    assert!(removed.contains(&tmp));
    assert!(!tmp.exists());
    assert!(!snap.exists());
    assert!(!stray.exists());
    assert!(!env.progress_path().exists());
}

// ---- 決め45（行のルートを控えの身元で見る）と決め44（別の端末の控えで追いつく）

fn dev_of(env: &BackupEnv) -> String {
    env.chain.signer().device_id().display()
}

fn status_stream(env: &BackupEnv, n: u32) -> String {
    format!("cases/{}/status/{}", case_id(n), dev_of(env))
}

/// 決め45：違うルートの控えで置き換えると、行は控えの身元で確かめて移る（今の端末のルートで見ると全部が除かれる）。
#[test]
fn replace_restore_checks_rows_with_the_backups_identity() {
    let root = tempdir();
    let a = env_in(&root.join("a"), true);
    let da = ready_dest(&a, &root, "usb-a");
    append_status(&a, 1);
    let f = written(Writer::new(&a).create(&da, BackupKind::Full));
    let b = env_in(&root.join("b"), true);
    ready_dest(&b, &root, "usb-b");
    let r = Reader::new(&b)
        .restore(
            &f.path,
            &Secret::Passphrase(PASS),
            Some(MergePolicy::ReplaceAfterBackup),
            false,
        )
        .unwrap();
    assert!(r.rejected_streams.is_empty(), "{:?}", r.rejected_streams);
    assert_eq!(b.chain.read(&status_stream(&a, 1)).unwrap().rows.len(), 1);
}

/// 決め45：控えの身元と違う鍵で署名した行の stream は移さない（細工した控え。第2章 3.6、DD-1-5）。
#[test]
fn restore_rejects_rows_signed_by_a_foreign_root() {
    let root = tempdir();
    let a = env_in(&root.join("a"), true);
    let da = ready_dest(&a, &root, "usb-a");
    append_status(&a, 1);
    // 他人（別の身元）が a の置き場に行を書いた stream
    let c = env_in(&root.join("c"), true);
    let foreign = Chain::with_clock(
        a.paths.clone(),
        c.identity.signer(),
        a.schema.clone(),
        ClockSource::Own(Clock::open_for_test(&c.paths.state_dir())),
    );
    let fs = format!("cases/{}/status/{}", case_id(7), dev_of(&c));
    foreign
        .append(
            &fs,
            json!({"schema": "nrsd.status/1", "kind": "registered", "at": "2026-10-03T00:00:00Z"}),
        )
        .unwrap();
    // a 自身の読みでも使わない（STO-017）
    assert_eq!(a.chain.read(&fs).unwrap().untrusted, vec![1]);
    let f = written(Writer::new(&a).create(&da, BackupKind::Full));
    let fresh = env_in(&root.join("fresh"), false);
    let r = Reader::new(&fresh)
        .restore(&f.path, &Secret::Passphrase(PASS), None, false)
        .unwrap();
    assert_eq!(r.rejected_streams, vec![fs.clone()]);
    assert!(!fresh.paths.data_dir().join(format!("{fs}.jsonl")).exists());
    assert_eq!(
        fresh.chain.read(&status_stream(&a, 1)).unwrap().rows.len(),
        1
    );
}

fn add_cloud(env: &BackupEnv, dir: &Path) -> crate::destinations::Dest {
    std::fs::create_dir_all(dir).unwrap();
    Destinations::new(env)
        .add(
            DestKind::CloudFolder {
                provider: "test".into(),
            },
            dir,
        )
        .unwrap()
        .0
}

/// 同じ人の2台：a が Cloud の置き場に全体を書き、b はそれを取り込んだ2台目（同じ身元と回復の鍵）で、同じ置き場を持つ。
fn two_devices(root: &Path) -> (BackupEnv, BackupEnv, crate::destinations::Dest) {
    let a = env_in(&root.join("a"), true);
    let cloud = root.join("cloud");
    let da = add_cloud(&a, &cloud);
    set_passphrase(&a, PASS).unwrap();
    append_status(&a, 1);
    written(Writer::new(&a).create(&da, BackupKind::Full));
    let first = backups_in(&cloud).pop().unwrap();
    let b = env_in(&root.join("b"), false);
    Reader::new(&b)
        .restore(&first, &Secret::Passphrase(PASS), None, false)
        .unwrap();
    add_cloud(&b, &cloud);
    (a, b, da)
}

#[test]
fn catch_up_applies_other_devices_signed_diffs() {
    let root = tempdir();
    let (a, b, da) = two_devices(&root);
    append_status(&a, 2);
    written(Writer::new(&a).create(&da, BackupKind::Diff));
    let r = Scheduler::new(&b).catch_up();
    assert_eq!(r.len(), 1, "{r:?}");
    assert_eq!(r[0].device, dev_of(&a));
    assert_eq!(r[0].applied_seqs, vec![1, 2]);
    assert_eq!(b.chain.read(&status_stream(&a, 2)).unwrap().rows.len(), 1);
    // 当てた所を覚え、新しい物が無ければ何もしない
    assert!(Scheduler::new(&b).catch_up().is_empty());
    // 自分の控えは当てない
    assert!(Scheduler::new(&a).catch_up().is_empty());
}

#[test]
fn catch_up_skips_unsigned_and_foreign() {
    let root = tempdir();
    let (a, b, _da) = two_devices(&root);
    let cloud = root.join("cloud");
    let (key, _) = RecoveryKey::ready(&a).unwrap();
    let forge = |name: &str, device: &str, sign: Option<container::ManifestSigner<'_>>| {
        let m = Manifest::new(
            "2026-12-10T00:00:00Z".into(),
            "0.1.0".into(),
            a.identity.current().unwrap().notice_code.display(),
            device.into(),
            BackupKind::Full,
            format!("chain-{device}"),
            1,
            None,
            false,
        );
        let out = cloud.join(name);
        container::write_container(&out, &key.public, b"wrapped", sign, |w| {
            w.add_bytes("data/x.txt", b"x")?;
            Ok(m.clone())
        })
        .unwrap();
    };
    // 署名の無い控え（前の版の形）と、他人の鍵で署名した控え
    forge(&format!("backup-20261210T000001-1.{EXT}"), "UNSIGNED", None);
    let c = env_in(&root.join("c"), true);
    let sign_c = |bytes: &[u8]| c.chain.signer().sign(bytes);
    forge(
        &format!("backup-20261210T000002-1.{EXT}"),
        "FOREIGN0",
        Some(&sign_c),
    );
    let r = Scheduler::new(&b).catch_up();
    assert!(r.iter().all(|x| x.device == dev_of(&a)), "{r:?}");
    let st = DestState::load(&b, &Destinations::new(&b).all()[0].id);
    let signed: Vec<(Option<String>, Option<bool>)> = st
        .seen
        .values()
        .map(|s| (s.device.clone(), s.signed))
        .collect();
    assert!(signed.contains(&(Some("UNSIGNED".into()), Some(false))));
    assert!(signed.contains(&(Some("FOREIGN0".into()), Some(false))));
    assert!(signed.contains(&(Some(dev_of(&a)), Some(true))));
}

/// 決め44・core-identity の決め21：別の端末で直した身元（新しい署名用の証明書）は、行を当てた後に入れる。
#[test]
fn catch_up_adopts_newer_identity() {
    let root = tempdir();
    let (a, b, da) = two_devices(&root);
    let n = Validator::validate_input(
        &IdInput {
            handle: "あや2".into(),
            role: Some(Role::Cosplayer),
            accounts: vec!["https://x.com/aya".into()],
        },
        &WhatwgNormalizer,
        &rules(),
    )
    .unwrap();
    a.identity.update_profile(&n).unwrap();
    written(Writer::new(&a).create(&da, BackupKind::Diff));
    let r = Scheduler::new(&b).catch_up();
    assert_eq!(r.len(), 1, "{r:?}");
    assert_eq!(
        r[0].identity,
        Some(core_identity::identity::AdoptOutcome::Adopted {
            root_changed: false
        })
    );
    assert_eq!(b.identity.current().unwrap().handle, "あや2");
    assert_eq!(
        b.identity.current().unwrap().signing_serial,
        a.identity.current().unwrap().signing_serial
    );
}

/// 決め45・core-store の決め54：作り直した別の端末の控えの行（新しいルートで署名）は追いつきで除かれず、身元（作り直し）を
/// 入れた後は自分のルートの行として使える。
#[test]
fn catch_up_keeps_rows_of_a_rotated_device() {
    let root = tempdir();
    let (a, b, da) = two_devices(&root);
    a.identity
        .rotate_root(core_identity::identity::RotateReason::TwentyYears)
        .unwrap();
    append_status(&a, 2);
    written(Writer::new(&a).create(&da, BackupKind::Diff));
    let r = Scheduler::new(&b).catch_up();
    assert_eq!(r.len(), 1, "{r:?}");
    assert_eq!(
        r[0].identity,
        Some(core_identity::identity::AdoptOutcome::Adopted { root_changed: true })
    );
    let read = b.chain.read(&status_stream(&a, 2)).unwrap();
    assert_eq!(read.rows.len(), 1, "作り直した端末の行が残る");
    assert!(read.untrusted.is_empty(), "入れた後は自分のルートの行");
}

/// 決め44：欠けがあれば欠けの前まで当て、欠けが埋まれば続きから当てる。
#[test]
fn catch_up_resumes_after_a_gap() {
    let root = tempdir();
    let (a, b, da) = two_devices(&root);
    for n in 2..=4 {
        append_status(&a, n);
        written(Writer::new(&a).create(&da, BackupKind::Diff));
    }
    let cloud = root.join("cloud");
    let third = backups_in(&cloud)
        .into_iter()
        .find(|p| p.to_string_lossy().ends_with(&format!("-3.{EXT}")))
        .unwrap();
    let held = root.join("held");
    std::fs::rename(&third, &held).unwrap();
    let r = Scheduler::new(&b).catch_up();
    assert_eq!(r[0].applied_seqs, vec![1, 2]);
    assert!(b.chain.read(&status_stream(&a, 3)).unwrap().rows.is_empty());
    std::fs::rename(&held, &third).unwrap();
    let r = Scheduler::new(&b).catch_up();
    assert_eq!(r[0].applied_seqs, vec![3, 4]);
    assert_eq!(b.chain.read(&status_stream(&a, 4)).unwrap().rows.len(), 1);
}
