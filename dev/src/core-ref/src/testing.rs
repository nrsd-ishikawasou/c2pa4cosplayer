// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 試験の足場（core-ref の単体の試験と app-client の L1 が共有。feature `test-support` の下）。
//! tough の editor で TUF の置き場を作り、手元の HTTP で配る。

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
use core_store::archive::{zip_write, Entry, ZipLimits};
use tough::editor::signed::SignedRole;
use tough::editor::RepositoryEditor;
use tough::key_source::KeySource;
use tough::schema::key::Key;
use tough::schema::{Hashes, KeyHolder, PathPattern, PathSet, RoleKeys, RoleType, Root, Target};
use tough::sign::Sign;
use tough::TargetName;
use url::Url;

use crate::bundle::Text3;
use crate::writer::{BundleSigner, SignerKey, Writer};

pub fn tempdir() -> PathBuf {
    core_common::testing::tempdir("ref")
}

pub fn now_plus_days(days: i64) -> jiff::Timestamp {
    jiff::Timestamp::now()
        .checked_add(jiff::Span::new().hours(days * 24))
        .unwrap()
}
/// 試験の鍵（Ed25519 の PKCS#8）。
pub fn gen_key() -> Vec<u8> {
    Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
        .unwrap()
        .as_ref()
        .to_vec()
}
#[derive(Debug)]
pub struct MemKey(pub Vec<u8>);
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
pub struct SoftSigner(pub Vec<u8>);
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
pub fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}
pub fn text3(s: &str) -> Text3 {
    Text3 {
        ja: s.into(),
        zh: s.into(),
        en: s.into(),
    }
}
/// 形 `nrsd.ref.vex/1` に合う VEX（OASIS CSAF 2.0 の 4.5。勧告1件）。製品の木は第11章 5.3 の名の付け方で、
/// `version` の版の葉が当たらない（理由の `flags` つき）。上のブロックの試験と運営者ツールの原稿が使う。
pub fn vex_doc(version: &str) -> serde_json::Value {
    serde_json::json!({
        "document":{"category":"csaf_vex","csaf_version":"2.0","title":"c2pa4cosplayer VEX",
            "publisher":{"category":"vendor","name":"NRSD","namespace":"https://c2pa4cosplayer.nrsd.jp"},
            "tracking":{"id":"NRSD-VEX-2026-0001","status":"final","version":"1",
                "current_release_date":"2026-10-03T00:00:00Z","initial_release_date":"2026-10-03T00:00:00Z",
                "revision_history":[{"date":"2026-10-03T00:00:00Z","number":"1","summary":"Initial version."}],
                "generator":{"engine":{"name":"test"}}}},
        "product_tree":{"branches":[{"category":"vendor","name":"NRSD","branches":[
            {"category":"product_name","name":"c2pa4cosplayer","branches":[
                {"category":"product_version","name":version,
                    "product":{"name":format!("c2pa4cosplayer {version}"),"product_id":"CSAFPID-0001"}}]}]}]},
        "vulnerabilities":[{"cve":"CVE-2026-0001","title":"部品の穴",
            "notes":[{"category":"description","text":"A flaw in a bundled component."}],
            "product_status":{"known_not_affected":["CSAFPID-0001"]},
            "flags":[{"label":"vulnerable_code_not_in_execute_path","product_ids":["CSAFPID-0001"]}]}]
    })
}

/// 包みの中身（schema に合う最小の形）。
pub fn fixture_files(extra_note: &str) -> Vec<(String, Vec<u8>)> {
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
    let vex = vex_doc("0.1.0");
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
pub struct Opts {
    pub version: u32,
    pub files: Vec<(String, Vec<u8>)>,
    pub timestamp_days: i64,
    pub reference_days: i64,
    /// 委任 `release` の期限の日数（段1設計 決め25 の試験。負なら切れている）。
    pub release_days: i64,
    /// (配布物の名前, 中身, 版, 最低限の版)
    pub release: Vec<(String, Vec<u8>, String, Option<String>)>,
    /// 目録の訂正の行（第8章 3.4。app-client の S-07c の訂正の場面）。
    pub corrections: Vec<crate::Correction>,
    /// root の版（新しい連なりを前の最新の次の版で始める場面。段1設計 決め28 の (4)）。
    pub root_version: u64,
}
impl Opts {
    pub fn v(version: u32) -> Opts {
        Opts {
            version,
            files: fixture_files("note"),
            timestamp_days: 7,
            reference_days: 120,
            release_days: 180,
            release: vec![(
                "app.AppImage".into(),
                b"binary".to_vec(),
                "1.2.3".into(),
                Some("0.2.0".into()),
            )],
            corrections: Vec::new(),
            root_version: 1,
        }
    }
}
pub struct Repo {
    pub dir: PathBuf,
    pub root: Vec<u8>,
}
pub fn sha(b: &[u8]) -> Vec<u8> {
    core_common::hash::sha256(b).to_vec()
}
/// 1本の鍵で全役割を持つ root（`build_repo` と `add_root`）。
fn single_key_root(key: &[u8], version: u64) -> Root {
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
    Root {
        spec_version: "1.0.0".into(),
        consistent_snapshot: true,
        version: NonZeroU64::new(version).unwrap(),
        expires: now_plus_days(365),
        keys: keymap,
        roles,
        _extra: HashMap::new(),
    }
}

/// 同じ鍵で署名した root の版 `version` を `<dir>/tuf/<version>.root.json` に足し、中身を返す（鍵を替えない root の
/// 版の連なり。段1設計 決め28 の root の保存の試験）。
pub fn add_root(dir: &Path, key: &[u8], version: u64) -> Vec<u8> {
    let keys: Vec<Box<dyn KeySource>> = vec![Box::new(MemKey(key.to_vec()))];
    let root = single_key_root(key, version);
    let signed = rt()
        .block_on(SignedRole::new(
            root.clone(),
            &KeyHolder::Root(root),
            &keys,
            &SystemRandom::new(),
        ))
        .unwrap();
    let bytes = signed.buffer().clone();
    std::fs::write(dir.join("tuf").join(format!("{version}.root.json")), &bytes).unwrap();
    bytes
}

/// 第9章 4.3 の形の置き場：root（1本の鍵で全役割。版は `Opts::root_version`）、委任 reference と release。
pub fn build_repo(dir: &Path, key: &[u8], o: Opts) -> Repo {
    let rt = rt();
    let keys: Vec<Box<dyn KeySource>> = vec![Box::new(MemKey(key.to_vec()))];
    let signer: Arc<dyn BundleSigner> = Arc::new(SoftSigner(key.to_vec()));
    let root = single_key_root(key, o.root_version);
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
    std::fs::write(
        tuf_dir.join(format!("{}.root.json", o.root_version)),
        &root_bytes,
    )
    .unwrap();
    std::fs::write(tuf_dir.join("root.json"), &root_bytes).unwrap();
    // 包み（Writer）
    let out = Writer::write_bundle(
        dir,
        &o.files,
        &[],
        o.version,
        "2026-10-03T00:00:00Z",
        o.reference_days,
        o.corrections.clone(),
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
                now_plus_days(o.release_days),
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
            .targets_expires(now_plus_days(o.release_days))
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
/// 試験の中心の参照情報の口（core-ref の試験と、app-operator の T-O-03 が使う。段2設計 2026-12-17 の項6）。
pub struct TestClient {
    pub data: PathBuf,
    pub schema: Arc<core_store::schema::Schema>,
    pub store: Arc<crate::store::Store>,
    pub consent: Arc<crate::consent::Consent>,
    pub fetcher: crate::fetch::Fetcher,
    pub sources: Arc<core_net::sources::Sources>,
}

/// `data` の置き場で、同梱 `bundled`（`reference/<版>/` と `tuf/`）と取得先 `bases`、埋め込みの root `root` を持つ口。
pub fn test_client(
    data: PathBuf,
    bundled: Option<&Path>,
    bases: &[Url],
    root: &[u8],
    consented: bool,
) -> TestClient {
    use core_store::schema::Schema;
    let schema = Arc::new(Schema::new());
    let state = data.join("state");
    std::fs::create_dir_all(&state).unwrap();
    let store = Arc::new(crate::store::Store::open(&data, bundled, schema.clone()));
    let consent = Arc::new(crate::consent::Consent::open(&data, schema.clone()));
    if consented {
        consent
            .consent(&crate::consent::ConsentState {
                version: Some("1".into()),
                at: Some("2026-10-03T00:00:00Z".into()),
                declined: false,
                language: Some("ja".into()),
            })
            .unwrap();
    }
    let sources = Arc::new(core_net::sources::Sources::open(
        &state,
        bases,
        schema.clone(),
    ));
    let http = Arc::new(core_net::http::Http::new("0.1.0-test").unwrap());
    let fetcher = crate::fetch::Fetcher::new(
        http,
        sources.clone(),
        store.clone(),
        consent.clone(),
        schema.clone(),
        Box::new(crate::tuf::Tough),
        root.to_vec(),
        "0.1.0-test",
    );
    TestClient {
        data,
        schema,
        store,
        consent,
        fetcher,
        sources,
    }
}

/// 手元の HTTP（GET だけ。無ければ 404）。
pub fn serve(dir: PathBuf) -> Url {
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
/// 置き場から同期・ファイルの形（ZIP）を作る。
pub fn export_dir(dir: &Path, version: u32) -> Vec<u8> {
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
