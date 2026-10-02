//! 手順9・10：台帳 UPD-001〜005・INP-019〜021 と、第1章 7・9.3、第9章 2.3・4.1・4.5・5、第10章 8 の確かめ。
//! 鍵保管は記憶、HTTP 無し、参照情報は同梱の包み（core-ref の `Writer` で作る）。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_identity::validator::{Input as IdInput, Role as IdRole};
use core_ref::writer::{BundleSigner, SignerKey, Writer};
use core_store::paths::Paths;
use core_sync::codephrase::MemoryDirectory;
use core_sync::lookup::MemoryLookup;
use ed25519_dalek::{Signer as _, SigningKey};
use serde_json::json;

use crate::commands::{
    self, backup, editor, export, grants, guidance, home, identity, notices, os, settings,
    startup as cmd_startup, works,
};
use crate::events::{Event as Ev, MemorySink, PeerEventKind};
use crate::guard::Guard;
use crate::minisign;
use crate::osbridge::{OsBridgeOps, RecordingBridge, WATCH_FOLDER_KEY};
use crate::startup::Startup;
use crate::updater::{ApplyTrigger, CodeSignVerifier as _, Staged, Updater};
use crate::wipe::Wipe;
use crate::{App, AppConfig, AppState, KeystoreKind, WebviewInfo};

// ---------------------------------------------------------------------------
// 足場

fn tempdir() -> PathBuf {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let d = std::env::temp_dir().join(format!("c2pa4cosplayer-app-{}-{t}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn assets() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets")
}

/// 参照情報の包みの署名（運営者のトークンの代わり）。
struct SoftSigner(SigningKey);

impl BundleSigner for SoftSigner {
    fn public_key(&self) -> SignerKey {
        SignerKey::Ed25519(self.0.verifying_key().to_bytes().to_vec())
    }
    fn sign(&self, msg: &[u8]) -> Result<Vec<u8>, core_common::error::Event> {
        Ok(self.0.sign(msg).to_bytes().to_vec())
    }
    fn attestation_pem(&self) -> Option<String> {
        None
    }
}

fn signing_key() -> SigningKey {
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).unwrap();
    SigningKey::from_bytes(&seed)
}

/// 同梱の包み（core-ref の試験と同じ中身。最低限の版は 0.1.0）。
fn fixture_files() -> Vec<(String, Vec<u8>)> {
    let platforms = json!({"schema":"nrsd.ref.platforms/1","rows":[{
        "id":"x","name":{"ja":"X","zh":"X","en":"X"},"hosts":["x.com","twitter.com"],
        "paths":[{"kind":"profile","glob":"/*"},{"kind":"post","glob":"/*/status/*"}],
        "profile_limit":160,"c2pa_survives":false,
        "windows":{"copyright":{"url":"https://help.x.com/en/forms","method":"form","jp_art22":true,"notes":null},"portrait":null},
        "sources":["https://help.x.com"],"checked_at":"2026-10-03",
        "tests":[{"url":"https://x.com/hanako","kind":"profile"},{"url":"https://x.com/hanako/status/1","kind":"post"}]}]});
    let min = json!({"schema":"nrsd.ref.minimum_version/1","app":"0.1.0","reason":{"ja":"初版","zh":"初版","en":"first"},"date":"2026-10-03"});
    let terms = json!({"schema":"nrsd.ref.terms/1","version":"1","effective_date":"2026-10-03"});
    let notices = json!({"schema":"nrsd.ref.notices/1","rows":[{"id":"n1","date":"2026-10-03","kind":"info","title":{"ja":"題","zh":"题","en":"t"},"body":{"ja":"本文","zh":"正文","en":"body"},"expires":null}]});
    let tsa = json!({"schema":"nrsd.ref.tsa/1","rows":[{"id":"freetsa","name":"FreeTSA","url":"https://freetsa.org/tsr","roots":["-----BEGIN CERTIFICATE-----\nX\n-----END CERTIFICATE-----"],"kind":"free","auth":"none","order":2},{"id":"digicert","name":"DigiCert","url":"http://timestamp.digicert.com","roots":[],"kind":"paid","auth":"basic","order":1}]});
    let relays = json!({"schema":"nrsd.ref.relays/1","rows":[{"url":"https://relay.example/","region":"ap","operator":"n0"}]});
    let deadlines = json!({"schema":"nrsd.ref.deadlines/1","rows":[{"id":"jp7","country":"JP","venue_kind":"large_platform","trigger":"filed","days":7,"unit":"calendar","basis":"情報流通プラットフォーム対処法 第25条","text":{"ja":"7日","zh":"7天","en":"7 days"}}]});
    let laws = json!({"schema":"nrsd.ref.laws/1","rows":[{"country":"JP","area":"copyright","L":"L-32","summary":{"ja":"要旨","zh":"要旨","en":"summary"},"note":null,"url":"https://www.npa.go.jp/bureau/cyber/soudan.html","official":true,"checked_at":"2026-10-03"}]});
    let holidays = json!({"schema":"nrsd.ref.holidays/1","countries":{"JP":["2026-01-01","2026-01-12"],"US":["2026-01-01"]}});
    let clearurls = json!({"schema":"nrsd.ref.clearurls/1","providers":{"global":{"urlPattern":".*","rules":["utm_source","utm_medium","fbclid"],"rawRules":[],"exceptions":[]}}});
    let vex = json!({"document":{"category":"csaf_vex","csaf_version":"2.0","title":"c2pa4cosplayer VEX","publisher":{"category":"vendor","name":"NRSD","namespace":"https://c2pa4cosplayer.nrsd.jp"},"tracking":{"id":"NRSD-VEX-2026-0001","status":"final","version":"1","current_release_date":"2026-10-03T00:00:00Z","initial_release_date":"2026-10-03T00:00:00Z"}},"vulnerabilities":[]});
    let rdap = json!({"version":"1.0","publication":"2026-09-30T23:00:03Z","description":"RDAP bootstrap file for Domain Name System registrations","services":[[["jp"],["https://rdap.jprs.jp/"]],[["com"],["https://rdap.verisign.com/com/v1/"]]]});
    let tmpl = "---\nkind: dmca\nstanding: author\nversion: 1\nreviewed_by: \nreviewed_at: \n---\nI am the copyright owner of {work description}.\n";
    let common = "---\nversion: 1\nreviewed_by: \nreviewed_at: \n---\nこの画像の権利者は {handle}（{account}）です。\n";
    let terms_md = "---\nversion: 1\nsummary: 要点\n---\n# 利用規約（下書き）\n";
    let mut v: Vec<(String, Vec<u8>)> = vec![
        (
            "platforms.json".into(),
            serde_json::to_vec_pretty(&platforms).unwrap(),
        ),
        (
            "minimum-version.json".into(),
            serde_json::to_vec_pretty(&min).unwrap(),
        ),
        (
            "terms.json".into(),
            serde_json::to_vec_pretty(&terms).unwrap(),
        ),
        (
            "notices.json".into(),
            serde_json::to_vec_pretty(&notices).unwrap(),
        ),
        ("tsa.json".into(), serde_json::to_vec_pretty(&tsa).unwrap()),
        (
            "relays.json".into(),
            serde_json::to_vec_pretty(&relays).unwrap(),
        ),
        (
            "deadlines.json".into(),
            serde_json::to_vec_pretty(&deadlines).unwrap(),
        ),
        (
            "laws.json".into(),
            serde_json::to_vec_pretty(&laws).unwrap(),
        ),
        (
            "holidays.json".into(),
            serde_json::to_vec_pretty(&holidays).unwrap(),
        ),
        (
            "clearurls.json".into(),
            serde_json::to_vec_pretty(&clearurls).unwrap(),
        ),
        ("vex.json".into(), serde_json::to_vec_pretty(&vex).unwrap()),
        (
            "rdap-bootstrap/dns.json".into(),
            serde_json::to_vec_pretty(&rdap).unwrap(),
        ),
        ("templates/dmca.en.md".into(), tmpl.as_bytes().to_vec()),
        ("texts/common.ja.md".into(), common.as_bytes().to_vec()),
        ("terms/ja.md".into(), terms_md.as_bytes().to_vec()),
    ];
    v.sort();
    v
}

fn bundled_dir(root: &Path) -> PathBuf {
    let dir = root.join("bundled");
    Writer::write_bundle(
        &dir,
        &fixture_files(),
        &[],
        1,
        "2026-10-03T00:00:00Z",
        365,
        Vec::new(),
        Arc::new(SoftSigner(signing_key())),
        1,
    )
    .unwrap();
    dir
}

struct Fx {
    root: PathBuf,
    app: Arc<App>,
    sink: Arc<MemorySink>,
    os: Arc<RecordingBridge>,
    update_key: SigningKey,
}

const KEY_ID: [u8; 8] = [1, 2, 3, 4, 5, 6, 7, 8];

fn build(app_version: &str, with_models: bool) -> Fx {
    let root = tempdir();
    let sink = Arc::new(MemorySink::default());
    let os = Arc::new(RecordingBridge::default());
    let key = signing_key();
    let pubkey = minisign::public_key_of(&key, KEY_ID).to_tauri_string();
    let cfg = AppConfig {
        paths: Paths::new(&root.join("data"), &root.join("cache"), &root.join("log")),
        assets_dir: assets(),
        app_version: app_version.into(),
        platform: "linux-x86_64".into(),
        keystore: KeystoreKind::Memory,
        online: false,
        with_models,
        sources: vec![],
        bundled_reference: Some(bundled_dir(&root)),
        trusted_root: vec![],
        update_pubkey: pubkey,
        device_name: "試験の端末".into(),
        events: sink.clone(),
        os: os.clone(),
        lookup: Arc::new(MemoryLookup::new()),
        directory: Arc::new(MemoryDirectory::new()),
        sync_in_memory: true,
    };
    let app = App::build(cfg).unwrap();
    cmd_startup::set_webview_info(
        &app,
        WebviewInfo {
            user_agent: "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36".into(),
            accept_language: "ja,en;q=0.8".into(),
            lang: "ja".into(),
        },
    );
    Fx {
        root,
        app,
        sink,
        os,
        update_key: key,
    }
}

fn fx() -> Fx {
    build("0.1.0", false)
}

fn create_identity(fx: &Fx) {
    identity::create_identity(
        &fx.app,
        &IdInput {
            handle: "あや".into(),
            role: Some(IdRole::Cosplayer),
            accounts: vec!["https://x.com/aya".into()],
        },
    )
    .unwrap();
}

fn photo_jpeg(dir: &Path, name: &str, w: u32, h: u32) -> PathBuf {
    use core_image::encode::{EncodeSettings, Encoder};
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            let base = if x < w / 2 { 40 } else { 220 };
            let n = ((x * 7 + y * 13) % 17) as u8;
            rgb.extend_from_slice(&[base + n, base.saturating_sub(n), base]);
        }
    }
    let img = core_image::image::Image::new_rgb8(w, h, rgb);
    let bytes = Encoder::encode(
        &img,
        core_image::Format::Jpeg,
        &EncodeSettings::for_social(),
        None,
    )
    .unwrap();
    std::fs::create_dir_all(dir).unwrap();
    let p = dir.join(name);
    std::fs::write(&p, bytes).unwrap();
    p
}

fn cleanup(fx: Fx) {
    if let Some(n) = fx.app.sync_node() {
        n.shutdown();
    }
    let _ = std::fs::remove_dir_all(&fx.root);
}

// ---------------------------------------------------------------------------

#[test]
fn guard_table_follows_screen_states() {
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
fn minisign_sign_verify_and_tamper() {
    let key = signing_key();
    let pk = minisign::public_key_of(&key, KEY_ID);
    let text = pk.to_tauri_string();
    let parsed = minisign::PublicKey::parse(&text).unwrap();
    assert_eq!(parsed, pk);
    let content = b"distributable bytes";
    let sig = minisign::sign(&key, KEY_ID, content, "timestamp:1 file:app.AppImage");
    let s = minisign::SignatureBox::parse(&sig).unwrap();
    assert!(s.prehashed);
    assert_eq!(s.trusted_comment, "timestamp:1 file:app.AppImage");
    minisign::verify(&pk, &s, content).unwrap();
    assert_eq!(
        minisign::verify(&pk, &s, b"tampered")
            .unwrap_err()
            .number_text(),
        "UPD-003"
    );
    let other = minisign::public_key_of(&signing_key(), KEY_ID);
    assert_eq!(
        minisign::verify(&other, &s, content)
            .unwrap_err()
            .number_text(),
        "UPD-003"
    );
    let wrong_id = minisign::public_key_of(&key, [9; 8]);
    assert_eq!(
        minisign::verify(&wrong_id, &s, content)
            .unwrap_err()
            .number_text(),
        "UPD-003"
    );
    // trusted comment を書き換えると全体の署名が合わない
    let mut s2 = s.clone();
    s2.trusted_comment = "timestamp:2".into();
    assert_eq!(
        minisign::verify(&pk, &s2, content)
            .unwrap_err()
            .number_text(),
        "UPD-003"
    );
    // 生の本文の署名（Ed）も受ける
    let raw_sig = key.sign(content);
    let mut s3 = s.clone();
    s3.prehashed = false;
    s3.signature = raw_sig;
    let mut g = raw_sig.to_bytes().to_vec();
    g.extend_from_slice(s3.trusted_comment.as_bytes());
    s3.global_signature = key.sign(&g);
    minisign::verify(&pk, &s3, content).unwrap();
    assert_eq!(
        minisign::SignatureBox::parse("not base64 !!")
            .unwrap_err()
            .number_text(),
        "UPD-003"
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
    let sha = core_hash::sha256::hex(&core_hash::sha256::sha256_bytes(&content));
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
        let actual = core_hash::sha256::hex(&core_hash::sha256::sha256_file(&p).unwrap());
        assert_eq!(h, actual, "{name}");
    }
    cleanup(f);
}

#[test]
fn notices_aggregate_and_mark_read() {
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
    let file = backup::create_backup(
        &f.app,
        &added.dest.id,
        Some("correct horse battery staple 2026"),
    )
    .unwrap();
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
    assert!(!r.further_steps.is_empty());
    let o = guidance::guidance_options(&f.app, None).unwrap();
    assert_eq!(o.standing_choices.len(), 3);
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
        settings::set_setting(&f.app, "device.update.staged", json!(1))
            .unwrap_err()
            .number_text(),
        "INP-001"
    );
    // 端末のリンクの QR と合い言葉（端末どうしの接続は起動済み）
    assert!(settings::devices(&f.app).is_empty());
    let (qr, phrase) = settings::device_link_qr(&f.app).unwrap();
    assert!(qr.url.starts_with("c2pa4cosplayer://link?"));
    assert!(qr.svg.contains("<svg"));
    assert_eq!(phrase.split('-').count(), 3);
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
    assert!(editor::goto(&f.app, &target, first).unwrap());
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
    let probes = export::probe_photos(&f.app, &[p1.clone(), p2.clone(), p1.clone()]);
    assert_eq!(probes.len(), 2, "同じ写真は1度だけ");
    assert!(probes.iter().all(|p| p.ok && !p.blocked));
    let t = editor::templates_create(&f.app).unwrap();
    let s = export::create_session(
        &f.app,
        &export::CreateSessionInput {
            name: "撮影".into(),
            photos: vec![p1.clone(), p2.clone()],
            template_id: t.id,
            purpose: export::Purpose::Sns,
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
    assert_eq!(export::session_grid(&f.app, &s.id).photos.len(), 2);
    export::auto_place_all(&f.app, &s.id).unwrap();
    assert!(f
        .sink
        .take()
        .iter()
        .any(|e| matches!(e, Ev::SaveState { ok: true, .. })));
    let out = f.root.join("out");
    std::fs::create_dir_all(&out).unwrap();
    let pre = export::precheck(&f.app, &s.id, Some(&out)).unwrap();
    assert!(pre.can_start, "{:?}", pre.issues);
    export::start_export(&f.app, &s.id, &out).unwrap();
    // 裏のスレッドが終わるまで（progress の done == total）
    let mut done = false;
    for _ in 0..600 {
        if f.sink.take().iter().any(|e| matches!(e, Ev::Progress { op, done, total, .. } if op == "export" && done == total && *total > 0)) {
            done = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    assert!(done, "書き出しが終わる");
    let r = export::export_result(&f.app, &s.id).unwrap();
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
