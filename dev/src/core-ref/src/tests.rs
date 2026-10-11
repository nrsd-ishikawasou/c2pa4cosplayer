// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 手順9：テストのコード。tough の editor で TUF の置き場を作り、手元の HTTP で配る。

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
use core_common::error::Category;
use core_net::http::Http;
use core_net::sources::{CheckKind, Sources};
use core_store::archive::{zip_write, Entry, ZipLimits};
use core_store::schema::Schema;
use tough::editor::signed::SignedRole;
use tough::editor::RepositoryEditor;
use tough::key_source::KeySource;
use tough::schema::key::Key;
use tough::schema::{Hashes, KeyHolder, PathPattern, PathSet, RoleKeys, RoleType, Root, Target};
use tough::sign::Sign;
use tough::TargetName;
use url::Url;

use crate::bundle::{parse_front_matter, schema_id_of, Correction, RefBundle, Text3};
use crate::consent::{Consent, ConsentState};
use crate::fetch::{BundleSource, Fetcher, Outcome};
use crate::store::Store;
use crate::tuf::Tough;
use crate::writer::{BundleSigner, SignerKey, Writer};

fn tempdir() -> PathBuf {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let d = std::env::temp_dir().join(format!("c2pa4cosplayer-ref-{}-{t}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn now_plus_days(days: i64) -> jiff::Timestamp {
    jiff::Timestamp::now()
        .checked_add(jiff::Span::new().hours(days * 24))
        .unwrap()
}

/// 試験の鍵（Ed25519 の PKCS#8）。
fn gen_key() -> Vec<u8> {
    Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
        .unwrap()
        .as_ref()
        .to_vec()
}

#[derive(Debug)]
struct MemKey(Vec<u8>);

#[async_trait::async_trait]
impl KeySource for MemKey {
    async fn as_sign(
        &self,
    ) -> Result<Box<dyn Sign>, Box<dyn std::error::Error + Send + Sync + 'static>> {
        Ok(Box::new(tough::sign::parse_keypair(&self.0)?))
    }
    async fn write(
        &self,
        _value: &str,
        _key_id_hex: &str,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync + 'static>> {
        Err("test key".into())
    }
}

/// `BundleSigner` のソフトの実装（app-operator のハードウェアトークンの代わり）。
struct SoftSigner(Vec<u8>);

impl BundleSigner for SoftSigner {
    fn public_key(&self) -> SignerKey {
        let kp = Ed25519KeyPair::from_pkcs8(&self.0).unwrap();
        SignerKey::Ed25519(kp.public_key().as_ref().to_vec())
    }
    fn sign(&self, msg: &[u8]) -> Result<Vec<u8>, core_common::error::Event> {
        let kp = Ed25519KeyPair::from_pkcs8(&self.0).unwrap();
        Ok(kp.sign(msg).as_ref().to_vec())
    }
    fn attestation_pem(&self) -> Option<String> {
        Some("-----BEGIN CERTIFICATE-----\nTEST\n-----END CERTIFICATE-----\n".into())
    }
}

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn text3(s: &str) -> Text3 {
    Text3 {
        ja: s.into(),
        zh: s.into(),
        en: s.into(),
    }
}

/// 包みの中身（schema に合う最小の形）。
fn fixture_files(extra_note: &str) -> Vec<(String, Vec<u8>)> {
    let platforms = serde_json::json!({"schema":"nrsd.ref.platforms/1","rows":[{
        "id":"x","name":{"ja":"X","zh":"X","en":"X"},"hosts":["x.com","twitter.com"],
        "paths":[{"kind":"profile","glob":"/*"},{"kind":"post","glob":"/*/status/*"}],
        "profile_limit":160,"c2pa_survives":false,
        "windows":{"copyright":{"url":"https://help.x.com/en/forms","method":"form","jp_art22":true,"notes":null},"portrait":null},
        "sources":["https://help.x.com"],"checked_at":"2026-10-03",
        "tests":[{"url":"https://x.com/hanako","kind":"profile"},{"url":"https://x.com/hanako/status/1","kind":"post"}]}]});
    let min = serde_json::json!({"schema":"nrsd.ref.minimum_version/1","app":"0.1.0","reason":{"ja":"初版","zh":"初版","en":"first"},"date":"2026-10-03"});
    let terms = serde_json::json!({"schema":"nrsd.ref.terms/1","version":"1","effective_date":"2026-10-03"});
    let notices = serde_json::json!({"schema":"nrsd.ref.notices/1","rows":[{"id":"n1","date":"2026-10-03","kind":"info","title":{"ja":"題","zh":"题","en":"t"},"body":{"ja":extra_note,"zh":extra_note,"en":extra_note},"expires":null}]});
    let tsa = serde_json::json!({"schema":"nrsd.ref.tsa/1","rows":[{"id":"freetsa","name":"FreeTSA","url":"https://freetsa.org/tsr","roots":["-----BEGIN CERTIFICATE-----\nX\n-----END CERTIFICATE-----"],"kind":"free","auth":"none","order":2,"retired":true},{"id":"digicert","name":"DigiCert","url":"http://timestamp.digicert.com","roots":[],"kind":"free","auth":"none","order":1}]});
    let relays = serde_json::json!({"schema":"nrsd.ref.relays/1","rows":[{"url":"https://relay.example/","region":"ap","operator":"n0"}]});
    let deadlines = serde_json::json!({"schema":"nrsd.ref.deadlines/1","rows":[{"id":"jp7","country":"JP","venue_kind":"large_platform","trigger":"filed","days":7,"unit":"calendar","basis":"情報流通プラットフォーム対処法 第25条","text":{"ja":"7日","zh":"7天","en":"7 days"}}]});
    let laws = serde_json::json!({"schema":"nrsd.ref.laws/1","rows":[{"country":"JP","area":"copyright","L":"L-32","summary":{"ja":"要旨","zh":"要旨","en":"summary"},"note":null,"url":"https://www.npa.go.jp/bureau/cyber/soudan.html","official":true,"checked_at":"2026-10-03"}]});
    let holidays = serde_json::json!({"schema":"nrsd.ref.holidays/1","countries":{"JP":["2026-01-01","2026-01-12"],"US":["2026-01-01"]}});
    let clearurls = serde_json::json!({"schema":"nrsd.ref.clearurls/1","providers":{"global":{"urlPattern":".*","rules":["utm_source","utm_medium","fbclid"],"rawRules":[],"exceptions":[]}}});
    let vex = serde_json::json!({"document":{"category":"csaf_vex","csaf_version":"2.0","title":"c2pa4cosplayer VEX","publisher":{"category":"vendor","name":"NRSD","namespace":"https://c2pa4cosplayer.nrsd.jp"},"tracking":{"id":"NRSD-VEX-2026-0001","status":"final","version":"1","current_release_date":"2026-10-03T00:00:00Z","initial_release_date":"2026-10-03T00:00:00Z"}},"vulnerabilities":[]});
    let rdap = serde_json::json!({"version":"1.0","publication":"2026-09-30T23:00:03Z","description":"RDAP bootstrap file for Domain Name System registrations","services":[[["jp"],["https://rdap.jprs.jp/"]],[["com"],["https://rdap.verisign.com/com/v1/"]]]});
    let tmpl = "---\nkind: dmca\nstanding: author\nversion: 1\nreviewed_by: \nreviewed_at: \n---\nI am the copyright owner of {work description}.\n";
    let common = "---\nversion: 1\nreviewed_by: \nreviewed_at: \n---\nこの画像の権利者は {handle}（{account}）です。\n";
    let terms_md = "---\nversion: 1\n---\n# 利用規約（下書き）\n";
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

struct Opts {
    version: u32,
    files: Vec<(String, Vec<u8>)>,
    timestamp_days: i64,
    reference_days: i64,
    /// (配布物の名前, 中身, 版, 最低限の版)
    release: Vec<(String, Vec<u8>, String, Option<String>)>,
}

impl Opts {
    fn v(version: u32) -> Opts {
        Opts {
            version,
            files: fixture_files("note"),
            timestamp_days: 7,
            reference_days: 120,
            release: vec![(
                "app.AppImage".into(),
                b"binary".to_vec(),
                "1.2.3".into(),
                Some("0.2.0".into()),
            )],
        }
    }
}

struct Repo {
    dir: PathBuf,
    root: Vec<u8>,
}

fn sha(b: &[u8]) -> Vec<u8> {
    use sha2::Digest;
    sha2::Sha256::digest(b).to_vec()
}

/// 第9章 4.3 の形の置き場：root（1本の鍵で全役割）、委任 reference と release。
fn build_repo(dir: &Path, key: &[u8], o: Opts) -> Repo {
    let rt = rt();
    let keys: Vec<Box<dyn KeySource>> = vec![Box::new(MemKey(key.to_vec()))];
    let signer: Arc<dyn BundleSigner> = Arc::new(SoftSigner(key.to_vec()));
    let tuf_key: Key = tough::sign::parse_keypair(key).unwrap().tuf_key();
    let keyid = tuf_key.key_id().unwrap();
    let mut roles = HashMap::new();
    for r in [
        RoleType::Root,
        RoleType::Snapshot,
        RoleType::Targets,
        RoleType::Timestamp,
    ] {
        roles.insert(
            r,
            RoleKeys {
                keyids: vec![keyid.clone()],
                threshold: NonZeroU64::new(1).unwrap(),
                _extra: HashMap::new(),
            },
        );
    }
    let mut keymap = HashMap::new();
    keymap.insert(keyid, tuf_key);
    let root = Root {
        spec_version: "1.0.0".into(),
        consistent_snapshot: true,
        version: NonZeroU64::new(1).unwrap(),
        expires: now_plus_days(365),
        keys: keymap,
        roles,
        _extra: HashMap::new(),
    };
    let tuf_dir = dir.join("tuf");
    std::fs::create_dir_all(&tuf_dir).unwrap();
    let signed_root = rt
        .block_on(SignedRole::new(
            root.clone(),
            &KeyHolder::Root(root.clone()),
            &keys,
            &SystemRandom::new(),
        ))
        .unwrap();
    let root_bytes = signed_root.buffer().clone();
    std::fs::write(tuf_dir.join("1.root.json"), &root_bytes).unwrap();
    std::fs::write(tuf_dir.join("root.json"), &root_bytes).unwrap();
    // 包み（Writer）
    let out = Writer::write_bundle(
        dir,
        &o.files,
        &[],
        o.version,
        "2026-10-03T00:00:00Z",
        o.reference_days,
        Vec::new(),
        signer,
        o.version as u64,
    )
    .unwrap();
    assert!(out.reference_json.exists());
    // 置き場（editor）
    rt.block_on(async {
        let mut editor = RepositoryEditor::new(tuf_dir.join("root.json"))
            .await
            .unwrap();
        editor
            .targets_version(NonZeroU64::new(o.version as u64).unwrap())
            .unwrap()
            .targets_expires(now_plus_days(180))
            .unwrap()
            .snapshot_version(NonZeroU64::new(o.version as u64).unwrap())
            .snapshot_expires(now_plus_days(180))
            .timestamp_version(NonZeroU64::new(o.version as u64).unwrap())
            .timestamp_expires(now_plus_days(o.timestamp_days));
        editor
            .delegate_role(
                "reference",
                &keys,
                PathSet::Paths(vec![PathPattern::new("reference/*").unwrap()]),
                true,
                NonZeroU64::new(1).unwrap(),
                now_plus_days(o.reference_days),
                NonZeroU64::new(o.version as u64).unwrap(),
            )
            .await
            .unwrap();
        editor
            .delegate_role(
                "release",
                &keys,
                PathSet::Paths(vec![PathPattern::new("dist/*").unwrap()]),
                true,
                NonZeroU64::new(1).unwrap(),
                now_plus_days(180),
                NonZeroU64::new(o.version as u64).unwrap(),
            )
            .await
            .unwrap();
        editor.sign_targets_editor(&keys).await.unwrap();
        editor.change_delegated_targets("reference").unwrap();
        editor
            .targets_version(NonZeroU64::new(o.version as u64).unwrap())
            .unwrap()
            .targets_expires(now_plus_days(o.reference_days))
            .unwrap();
        for f in &out.index.files {
            let zst = std::fs::read(out.dir.join(format!("{}.zst", f.path))).unwrap();
            let t = Target {
                length: zst.len() as u64,
                hashes: Hashes {
                    sha256: sha(&zst).into(),
                    _extra: HashMap::new(),
                },
                custom: HashMap::new(),
                _extra: HashMap::new(),
            };
            editor
                .add_target(
                    TargetName::new(format!("reference/{}/{}.zst", o.version, f.path)).unwrap(),
                    t,
                )
                .unwrap();
        }
        let index_bytes = std::fs::read(out.dir.join("index.json")).unwrap();
        editor
            .add_target(
                TargetName::new(format!("reference/{}/index.json", o.version)).unwrap(),
                Target {
                    length: index_bytes.len() as u64,
                    hashes: Hashes {
                        sha256: sha(&index_bytes).into(),
                        _extra: HashMap::new(),
                    },
                    custom: HashMap::new(),
                    _extra: HashMap::new(),
                },
            )
            .unwrap();
        editor.sign_targets_editor(&keys).await.unwrap();
        editor.change_delegated_targets("release").unwrap();
        editor
            .targets_version(NonZeroU64::new(o.version as u64).unwrap())
            .unwrap()
            .targets_expires(now_plus_days(180))
            .unwrap();
        for (name, bytes, ver, min) in &o.release {
            let mut custom = HashMap::new();
            custom.insert(
                "version".to_string(),
                serde_json::Value::String(ver.clone()),
            );
            if let Some(m) = min {
                custom.insert(
                    "minimum_version".to_string(),
                    serde_json::Value::String(m.clone()),
                );
            }
            editor
                .add_target(
                    TargetName::new(format!("dist/{name}")).unwrap(),
                    Target {
                        length: bytes.len() as u64,
                        hashes: Hashes {
                            sha256: sha(bytes).into(),
                            _extra: HashMap::new(),
                        },
                        custom,
                        _extra: HashMap::new(),
                    },
                )
                .unwrap();
        }
        editor.sign_targets_editor(&keys).await.unwrap();
        let signed = editor.sign(&keys).await.unwrap();
        signed.write(&tuf_dir).await.unwrap();
    });
    Repo {
        dir: dir.to_path_buf(),
        root: root_bytes,
    }
}

/// 手元の HTTP（GET だけ。無ければ 404）。
fn serve(dir: PathBuf) -> Url {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let dir = dir.clone();
            std::thread::spawn(move || {
                let mut s = stream;
                let mut buf = Vec::new();
                let mut tmp = [0u8; 1024];
                loop {
                    let n = match s.read(&mut tmp) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => n,
                    };
                    buf.extend_from_slice(&tmp[..n]);
                    if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                        break;
                    }
                }
                let head = String::from_utf8_lossy(&buf);
                let path = head
                    .lines()
                    .next()
                    .and_then(|l| l.split(' ').nth(1))
                    .unwrap_or("/")
                    .to_string();
                let file = dir.join(path.trim_start_matches('/'));
                let (status, body) = match std::fs::read(&file) {
                    Ok(b) if file.is_file() => ("200 OK", b),
                    _ => ("404 Not Found", b"no".to_vec()),
                };
                let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nContent-Type: application/octet-stream\r\nConnection: close\r\n\r\n", body.len());
                let _ = s.write_all(&body);
                let _ = s.flush();
            });
        }
    });
    Url::parse(&format!("http://127.0.0.1:{port}/")).unwrap()
}

struct App {
    data: PathBuf,
    store: Arc<Store>,
    consent: Arc<Consent>,
    fetcher: Fetcher,
    sources: Arc<Sources>,
}

fn app(bases: &[Url], root: &[u8], consented: bool) -> App {
    let data = tempdir();
    let schema = Arc::new(Schema::new());
    let state = data.join("state");
    std::fs::create_dir_all(&state).unwrap();
    let store = Arc::new(Store::open(&data, None, schema.clone()));
    let consent = Arc::new(Consent::open(&data, schema.clone()));
    if consented {
        consent
            .consent(&ConsentState {
                version: Some("1".into()),
                at: Some("2026-10-03T00:00:00Z".into()),
                declined: false,
                language: Some("ja".into()),
            })
            .unwrap();
    }
    let sources = Arc::new(Sources::open(&state, bases));
    let http = Arc::new(Http::new("0.1.0-test").unwrap());
    let fetcher = Fetcher::new(
        http,
        sources.clone(),
        store.clone(),
        consent.clone(),
        schema,
        Box::new(Tough),
        root.to_vec(),
        "0.1.0-test",
    );
    App {
        data,
        store,
        consent,
        fetcher,
        sources,
    }
}

fn is(e: &core_common::error::Event, n: u16) -> bool {
    e.category == Category::REF && e.number == n
}

fn rejected(o: Outcome) -> core_common::error::Event {
    match o {
        Outcome::Rejected(e) => e,
        other => panic!("expected Rejected, got {other:?}"),
    }
}

#[test]
fn schema_ids_and_front_matter() {
    assert_eq!(
        schema_id_of("platforms.json").as_deref(),
        Some("nrsd.ref.platforms/1")
    );
    assert_eq!(
        schema_id_of("minimum-version.json").as_deref(),
        Some("nrsd.ref.minimum_version/1")
    );
    assert_eq!(
        schema_id_of("rdap-bootstrap/dns.json").as_deref(),
        Some("nrsd.ref.rdap-bootstrap/1")
    );
    assert_eq!(schema_id_of("templates/dmca.en.md"), None);
    let d = parse_front_matter("---\nkind: dmca\nversion: \"2\"\n---\nbody line\n");
    assert_eq!(d.front.get("kind").map(String::as_str), Some("dmca"));
    assert_eq!(d.front.get("version").map(String::as_str), Some("2"));
    assert_eq!(d.body, "body line\n");
    assert_eq!(parse_front_matter("plain").body, "plain");
}

#[test]
fn refresh_updates_from_network_then_up_to_date() {
    let key = gen_key();
    let repo = build_repo(&tempdir(), &key, Opts::v(1));
    let base = serve(repo.dir.clone());
    let a = app(&[base], &repo.root, true);
    assert_eq!(a.store.current_version(), 0);
    assert!(matches!(a.fetcher.refresh(), Outcome::Updated(1)));
    let b = a.store.current().unwrap();
    assert_eq!(b.version(), 1);
    assert_eq!(b.platforms().len(), 1);
    assert_eq!(b.platform_rules()[0].hosts.len(), 2);
    assert_eq!(b.tsa()[0].id, "digicert", "order で並ぶ");
    // 第3章 4・第8章 3.4：`retired` は任意の欄（無ければ偽）。退役した行も消えずに残る。
    assert!(!b.tsa()[0].retired);
    assert_eq!(b.tsa()[1].id, "freetsa");
    assert!(b.tsa()[1].retired);
    assert_eq!(b.holidays()["JP"].len(), 2);
    assert_eq!(b.minimum_version().unwrap().app, "0.1.0");
    assert_eq!(b.terms().unwrap().version, "1");
    assert_eq!(b.clearurls().unwrap().providers[0].rules.len(), 3);
    assert!(b.rdap_bootstrap("dns").is_some());
    assert_eq!(b.vex().unwrap()["document"]["csaf_version"], "2.0");
    assert_eq!(b.template("dmca", "en").unwrap().front["kind"], "dmca");
    assert!(b.text("common", "ja").unwrap().body.contains("{handle}"));
    assert!(b.terms_text("ja").is_some());
    assert!(b
        .index
        .attestation
        .as_deref()
        .unwrap()
        .contains("CERTIFICATE"));
    assert!(
        a.data.join("reference/1/platforms.json.zst").exists(),
        "圧縮の原本も置く"
    );
    assert!(a.data.join("tuf/timestamp.json").exists() && a.data.join("tuf/1.root.json").exists());
    assert!(a.sources.last_checked(CheckKind::Ref).is_some());
    assert!(a.store.stale_check().is_none());
    assert!(!a.store.reference_expired());
    assert!(matches!(a.fetcher.refresh(), Outcome::UpToDate));
    // 最低限の版は参照情報と更新の案内の大きい方（第9章 4.2）
    let rel = a.fetcher.release_minimum_version();
    assert_eq!(
        rel.as_ref().map(ToString::to_string).as_deref(),
        Some("0.2.0")
    );
    assert_eq!(a.store.minimum_version(rel).unwrap().to_string(), "0.2.0");
}

#[test]
fn refresh_requires_consent_but_update_check_does_not() {
    let key = gen_key();
    let repo = build_repo(&tempdir(), &key, Opts::v(1));
    let base = serve(repo.dir.clone());
    let a = app(&[base], &repo.root, false);
    assert!(matches!(a.fetcher.refresh(), Outcome::NotConsented));
    assert_eq!(a.store.current_version(), 0);
    let manifest = serde_json::json!({"version":"1.2.3","notes":"n","pub_date":"2026-10-03T00:00:00Z","platforms":{"linux-x86_64":{"signature":"sig","url":"https://example.org/dist/app.AppImage"}}});
    let v = a
        .fetcher
        .verify_update_manifest(&serde_json::to_vec(&manifest).unwrap(), "linux-x86_64")
        .unwrap();
    assert_eq!(v.version.to_string(), "1.2.3");
    assert_eq!(v.sha256, crate::sha256_hex(b"binary"));
    assert_eq!(v.minimum_version.unwrap().to_string(), "0.2.0");
    assert!(a.sources.last_checked(CheckKind::Update).is_some());
    let wrong = serde_json::json!({"version":"9.9.9","notes":"n","pub_date":"2026-10-03T00:00:00Z","platforms":{"linux-x86_64":{"signature":"sig","url":"https://example.org/dist/app.AppImage"}}});
    assert!(is(
        &a.fetcher
            .verify_update_manifest(&serde_json::to_vec(&wrong).unwrap(), "linux-x86_64")
            .unwrap_err(),
        8
    ));
    assert!(is(
        &a.fetcher
            .verify_update_manifest(&serde_json::to_vec(&manifest).unwrap(), "windows-x86_64")
            .unwrap_err(),
        8
    ));
    assert!(is(
        &a.fetcher
            .verify_update_manifest(b"{}", "linux-x86_64")
            .unwrap_err(),
        8
    ));
    // 拒否
    a.consent
        .consent(&ConsentState {
            version: Some("1".into()),
            at: None,
            declined: true,
            language: None,
        })
        .unwrap();
    assert!(matches!(a.fetcher.refresh(), Outcome::NotConsented));
    assert!(!a.consent.is_consented(&a.store));
}

#[test]
fn refresh_reports_stale_when_no_source_reachable() {
    let key = gen_key();
    let repo = build_repo(&tempdir(), &key, Opts::v(1));
    let a = app(
        &[Url::parse("http://127.0.0.1:9/").unwrap()],
        &repo.root,
        true,
    );
    assert!(matches!(a.fetcher.refresh(), Outcome::Stale(None)));
    assert_eq!(a.sources.ordered()[0].failures, 1);
}

#[test]
fn older_or_same_version_is_rejected() {
    let key = gen_key();
    let v2 = build_repo(&tempdir(), &key, Opts::v(2));
    let v1 = build_repo(&tempdir(), &key, Opts::v(1));
    let a = app(&[serve(v2.dir.clone())], &v2.root, true);
    assert!(matches!(a.fetcher.refresh(), Outcome::Updated(2)));
    // 古い版の包みをファイルから
    let zip = export_dir(&v1.dir, 1);
    assert!(is(&rejected(a.fetcher.import_bundle(&zip)), 4));
    assert_eq!(a.store.current_version(), 2);
    // 網の案内が古い版を返す
    let b = app(&[serve(v1.dir.clone())], &v1.root, true);
    assert!(matches!(b.fetcher.refresh(), Outcome::Updated(1)));
    let b2 = Store::open(&b.data, None, Arc::new(Schema::new()));
    assert_eq!(b2.current_version(), 1);
}

/// 置き場から同期・ファイルの形（ZIP）を作る。
fn export_dir(dir: &Path, version: u32) -> Vec<u8> {
    let mut entries = Vec::new();
    for e in std::fs::read_dir(dir.join("tuf")).unwrap().flatten() {
        entries.push(Entry {
            path: format!("tuf/{}", e.file_name().to_str().unwrap()),
            bytes: std::fs::read(e.path()).unwrap(),
        });
    }
    let rdir = dir.join("reference").join(version.to_string());
    fn walk(base: &Path, d: &Path, out: &mut Vec<(String, Vec<u8>)>) {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(base, &p, out);
            } else {
                let rel = p
                    .strip_prefix(base)
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .replace('\\', "/");
                out.push((rel, std::fs::read(&p).unwrap()));
            }
        }
    }
    let mut files = Vec::new();
    walk(&rdir, &rdir, &mut files);
    for (rel, bytes) in files {
        entries.push(Entry {
            path: format!("reference/{version}/{rel}"),
            bytes,
        });
    }
    let p = tempdir().join("x.zip");
    let p = zip_write(
        &p,
        &entries,
        ZipLimits {
            max_entries: 4096,
            max_total_bytes: 64 << 20,
        },
    )
    .unwrap();
    std::fs::read(p).unwrap()
}

#[test]
fn tampered_file_is_rejected() {
    let key = gen_key();
    let repo = build_repo(&tempdir(), &key, Opts::v(1));
    let p = repo.dir.join("reference/1/platforms.json.zst");
    let mut b = std::fs::read(&p).unwrap();
    b.push(0);
    std::fs::write(&p, b).unwrap();
    let a = app(&[serve(repo.dir.clone())], &repo.root, true);
    assert!(is(&rejected(a.fetcher.refresh()), 5));
    assert_eq!(a.store.current_version(), 0, "包み全体を使わない");
    assert_eq!(
        a.sources.ordered()[0].failures,
        1,
        "中身が通らない取得先は後ろに回す"
    );
}

#[test]
fn tampered_metadata_is_rejected() {
    let key = gen_key();
    let repo = build_repo(&tempdir(), &key, Opts::v(1));
    // snapshot を書き換える（署名が合わなくなる）
    let p = repo.dir.join("tuf/1.snapshot.json");
    let s = std::fs::read_to_string(&p)
        .unwrap()
        .replace("\"version\": 1", "\"version\": 2");
    std::fs::write(&p, s).unwrap();
    let a = app(&[serve(repo.dir.clone())], &repo.root, true);
    assert!(is(&rejected(a.fetcher.refresh()), 3));
    // 別の鍵の root を信頼の起点にすると通らない
    let repo2 = build_repo(&tempdir(), &key, Opts::v(1));
    let other = build_repo(&tempdir(), &gen_key(), Opts::v(1));
    let b = app(&[serve(repo2.dir.clone())], &other.root, true);
    assert!(is(&rejected(b.fetcher.refresh()), 3));
}

#[test]
fn oversized_bundle_is_rejected() {
    let key = gen_key();
    let mut files = fixture_files("x");
    files.push(("big.json".into(), vec![b'0'; 1024 * 1024 + 1]));
    let signer: Arc<dyn BundleSigner> = Arc::new(SoftSigner(key));
    let e = Writer::write_bundle(
        &tempdir(),
        &files,
        &[],
        1,
        "2026-10-03T00:00:00Z",
        120,
        Vec::new(),
        signer,
        1,
    )
    .unwrap_err();
    assert!(is(&e, 2));
}

#[test]
fn expired_timestamp_fails_from_network_but_imports_with_stale_mark() {
    let key = gen_key();
    let mut o = Opts::v(1);
    o.timestamp_days = -1;
    let repo = build_repo(&tempdir(), &key, o);
    let a = app(&[serve(repo.dir.clone())], &repo.root, true);
    assert!(is(&rejected(a.fetcher.refresh()), 9));
    assert_eq!(a.store.current_version(), 0);
    let zip = export_dir(&repo.dir, 1);
    assert!(matches!(a.fetcher.import_bundle(&zip), Outcome::Updated(1)));
    assert!(a.store.stale_check().is_some(), "確かめの日付が古い印");
    // 網から取れた時に印は消える（同じ版なら UpToDate で消す）
    let good = build_repo(&tempdir(), &key, Opts::v(1));
    let b = app(&[serve(good.dir.clone())], &good.root, true);
    assert!(matches!(b.fetcher.import_bundle(&zip), Outcome::Updated(1)));
    assert!(b.store.stale_check().is_some());
    assert!(matches!(b.fetcher.refresh(), Outcome::UpToDate));
    assert!(b.store.stale_check().is_none());
}

#[test]
fn expired_reference_role_is_marked_not_rejected() {
    let key = gen_key();
    let mut o = Opts::v(1);
    o.reference_days = -1;
    let repo = build_repo(&tempdir(), &key, o);
    let a = app(&[serve(repo.dir.clone())], &repo.root, true);
    assert!(matches!(a.fetcher.refresh(), Outcome::Updated(1)));
    assert!(a.store.reference_expired(), "REF-006 は印だけ");
    assert!(a.store.reference_expiry().is_some());
}

#[test]
fn file_not_matching_schema_is_rejected() {
    let key = gen_key();
    let mut o = Opts::v(1);
    o.files.retain(|(p, _)| p != "platforms.json");
    o.files.push((
        "platforms.json".into(),
        br#"{"schema":"nrsd.ref.platforms/1","rows":[{"id":"x"}]}"#.to_vec(),
    ));
    let repo = build_repo(&tempdir(), &key, o);
    let a = app(&[serve(repo.dir.clone())], &repo.root, true);
    assert!(is(&rejected(a.fetcher.refresh()), 10));
    assert_eq!(a.store.current_version(), 0);
}

#[test]
fn export_import_roundtrip_and_bad_zip() {
    let key = gen_key();
    let repo = build_repo(&tempdir(), &key, Opts::v(3));
    let a = app(&[serve(repo.dir.clone())], &repo.root, true);
    assert!(matches!(a.fetcher.refresh(), Outcome::Updated(3)));
    let zip = a.fetcher.export_bundle().unwrap();
    let b = app(
        &[Url::parse("http://127.0.0.1:9/").unwrap()],
        &repo.root,
        true,
    );
    assert!(matches!(b.fetcher.import_bundle(&zip), Outcome::Updated(3)));
    assert_eq!(b.store.current().unwrap().platforms().len(), 1);
    assert!(
        b.store.stale_check().is_none(),
        "timestamp が有効なら印は無い"
    );
    assert!(is(&rejected(b.fetcher.import_bundle(b"not a zip")), 11));
    // BundleSource（同期）から届く包みは網より新しければそれを使う
    struct Mem(Vec<u8>);
    impl BundleSource for Mem {
        fn latest(&self) -> Option<(u32, Vec<u8>)> {
            Some((3, self.0.clone()))
        }
    }
    let v1 = build_repo(&tempdir(), &key, Opts::v(1));
    let mut c = app(&[serve(v1.dir.clone())], &repo.root, true);
    c.fetcher.add_source(Box::new(Mem(zip)));
    assert!(matches!(c.fetcher.refresh(), Outcome::Updated(3)));
}

#[test]
fn store_pinned_corrections_and_bundled() {
    let key = gen_key();
    let v1 = build_repo(&tempdir(), &key, Opts::v(1));
    let a = app(&[serve(v1.dir.clone())], &v1.root, true);
    assert!(matches!(a.fetcher.refresh(), Outcome::Updated(1)));
    let mut o = Opts::v(2);
    o.files = fixture_files("changed");
    let v2dir = tempdir();
    let v2 = build_repo(&v2dir, &key, o);
    // 訂正の印を目録に付けてから配る形（M-01）
    let idx = RefBundle::open(&v2.dir.join("reference/2")).unwrap().index;
    let marked = Writer::mark_errata(
        idx,
        vec![Correction {
            file: "notices.json".into(),
            since: 1,
            reason: text3("誤り"),
        }],
    );
    assert_eq!(marked.corrections.len(), 1);
    let warns = Writer::budget_check(&marked);
    assert!(warns.is_empty());
    let diff = Writer::diff_bundle(
        &a.store.current().unwrap(),
        &RefBundle::open(&v2.dir.join("reference/2")).unwrap(),
    );
    assert_eq!(diff.changed, vec!["notices.json".to_string()]);
    assert!(diff.added.is_empty() && diff.removed.is_empty());
    let fetched = serde_json::json!({"services":[[["jp"],["https://rdap.jprs.jp/"]],[["xyz"],["https://x/"]]]});
    let current =
        serde_json::json!({"services":[[["jp"],["https://old/"]],[["com"],["https://c/"]]]});
    let d = Writer::iana_bootstrap_diff(&fetched, &current);
    assert_eq!(
        (d.added, d.removed, d.changed),
        (
            vec!["xyz".to_string()],
            vec!["com".to_string()],
            vec!["jp".to_string()]
        )
    );
    // 同梱の包み（P-8）：手元に無ければ同梱を読む。pinned は版で引く
    let schema = Arc::new(Schema::new());
    let fresh = Store::open(&tempdir(), Some(&v2.dir), schema);
    assert_eq!(fresh.bundled_version(), 2);
    assert_eq!(fresh.current_version(), 2);
    assert_eq!(fresh.pinned(2).unwrap().version(), 2);
    assert!(fresh.pinned(5).is_none());
    assert!(a.store.pinned(1).is_some());
    // 同意：規約の版が変わった
    assert!(a.consent.terms_changed_since("1", &a.store).is_none());
    assert_eq!(
        a.consent
            .terms_changed_since("0", &a.store)
            .unwrap()
            .current,
        "1"
    );
}
