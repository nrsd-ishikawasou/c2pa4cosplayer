// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 試験の足場（単体の試験と `tests/seq_*.rs` の L1 が共有。feature `test-support` の下。第17稿 2.5・6.2）。
//! `App` を記憶の鍵保管・HTTP 無し・同梱の包み（core-ref の `Writer` で作る）で組む。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_identity::validator::{IdentityInput as IdInput, Role as IdRole};
use core_ref::writer::{BundleSigner, SignerKey, Writer};
use core_store::paths::Paths;
use core_sync::codephrase::MemoryDirectory;
use core_sync::lookup::MemoryLookup;
use ed25519_dalek::{Signer as _, SigningKey};
use serde_json::json;
use url::Url;

use crate::commands::{identity, startup as cmd_startup};
use crate::events::MemorySink;
use crate::minisign;
use crate::osbridge::RecordingBridge;
use crate::{App, AppConfig, KeystoreKind, WebviewInfo};

// ---------------------------------------------------------------------------
// 足場

pub fn tempdir() -> PathBuf {
    core_common::testing::tempdir("app")
}

pub fn assets() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets")
}

/// 参照情報の包みの署名（運営者のトークンの代わり）。
pub struct SoftSigner(pub SigningKey);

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

pub fn signing_key() -> SigningKey {
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).unwrap();
    SigningKey::from_bytes(&seed)
}

/// 同梱の包み（core-ref の試験と同じ中身。最低限の版は 0.1.0）。
pub fn fixture_files() -> Vec<(String, Vec<u8>)> {
    fixture_files_with(None)
}

/// `site_base` を渡すと、投稿先の表と RDAP の起点を手元の HTTP に向ける（L1 の S-05・S-07）。
pub fn fixture_files_with(site_base: Option<&str>) -> Vec<(String, Vec<u8>)> {
    let platforms = json!({"schema":"nrsd.ref.platforms/1","rows":[{
        "id":"x","name":{"ja":"X","zh":"X","en":"X"},"hosts":["x.com","twitter.com"],
        "paths":[{"kind":"profile","glob":"/*"},{"kind":"post","glob":"/*/status/*"}],
        "profile_limit":160,"c2pa_survives":false,
        "windows":{"copyright":{"url":"https://help.x.com/en/forms","method":"form","jp_art22":true,"notes":null},"portrait":null},
        "sources":["https://help.x.com"],"checked_at":"2026-10-03",
        "tests":[{"url":"https://x.com/hanako","kind":"profile"},{"url":"https://x.com/hanako/status/1","kind":"post"}]}]});
    let mut platforms = platforms;
    if let Some(b) = site_base {
        let host = b
            .trim_start_matches("http://")
            .split(':')
            .next()
            .unwrap()
            .to_string();
        platforms["rows"].as_array_mut().unwrap().push(json!({
            "id":"loop","name":{"ja":"手元","zh":"本地","en":"Local"},"hosts":[host],
            "paths":[{"kind":"post","glob":"/post"}],
            "profile_limit":160,"c2pa_survives":true,
            // 第22条の窓口（国は印から JP）と肖像の窓口：T-L1-06 の立場3種と期限（段1設計 決め151）
            "windows":{"copyright":{"url":format!("{b}/report"),"method":"form","jp_art22":false,"notes":null},
                "copyright_jp":{"url":format!("{b}/report-jp"),"method":"form","jp_art22":true,"notes":null},
                "portrait":{"url":format!("{b}/privacy"),"method":"form","jp_art22":false,"notes":null}},
            "sources":[b],"checked_at":"2026-10-11",
            "tests":[{"url":format!("{b}/post"),"kind":"post"}]}));
    }
    let min = json!({"schema":"nrsd.ref.minimum_version/1","app":"0.1.0","reason":{"ja":"初版","zh":"初版","en":"first"},"date":"2026-10-03"});
    let terms = json!({"schema":"nrsd.ref.terms/1","version":"1","effective_date":"2026-10-03"});
    let notices = json!({"schema":"nrsd.ref.notices/1","rows":[{"id":"n1","date":"2026-10-03","kind":"info","title":{"ja":"題","zh":"题","en":"t"},"body":{"ja":"本文","zh":"正文","en":"body"},"expires":null}]});
    let tsa = json!({"schema":"nrsd.ref.tsa/1","rows":[{"id":"freetsa","name":"FreeTSA","url":"https://freetsa.org/tsr","roots":["-----BEGIN CERTIFICATE-----\nX\n-----END CERTIFICATE-----"],"kind":"free","auth":"none","order":2},{"id":"digicert","name":"DigiCert","url":"http://timestamp.digicert.com","roots":[],"kind":"paid","auth":"basic","order":1}]});
    let relays = json!({"schema":"nrsd.ref.relays/1","rows":[{"url":"https://relay.example/","region":"ap","operator":"n0"}]});
    // 本物の表（reference/src/deadlines.yaml の jp_platform_7d）と同じ形。種類は窓口の種類の値（段1設計 決め151）
    let deadlines = json!({"schema":"nrsd.ref.deadlines/1","rows":[{"id":"jp7","jp_art22":true,"country":"JP","venue_kind":"platform","trigger":"filed","days":7,"unit":"calendar","basis":"情報流通プラットフォーム対処法 第25条","text":{"ja":"7日","zh":"7天","en":"7 days"}}]});
    let laws = json!({"schema":"nrsd.ref.laws/1","rows":[{"country":"JP","area":"copyright","L":"L-32","summary":{"ja":"要旨","zh":"要旨","en":"summary"},"note":null,"url":"https://www.npa.go.jp/bureau/cyber/soudan.html","official":true,"checked_at":"2026-10-03"}]});
    let holidays = json!({"schema":"nrsd.ref.holidays/1","countries":{"JP":["2026-01-01","2026-01-12"],"US":["2026-01-01"]}});
    let clearurls = json!({"schema":"nrsd.ref.clearurls/1","providers":{"global":{"urlPattern":".*","rules":["utm_source","utm_medium","fbclid"],"rawRules":[],"exceptions":[]}}});
    // 形 `nrsd.ref.vex/1` に合う勧告1件（既定の版 0.1.0 の葉が当たらない。段2設計 項19 の後の行）
    let vex = core_ref::testing::vex_doc("0.1.0");
    let rdap = match site_base {
        Some(b) => {
            json!({"version":"1.0","publication":"2026-09-30T23:00:03Z","description":"RDAP bootstrap","services":[[["test"],[format!("{b}/rdap/")]]]})
        }
        None => {
            json!({"version":"1.0","publication":"2026-09-30T23:00:03Z","description":"RDAP bootstrap file for Domain Name System registrations","services":[[["jp"],["https://rdap.jprs.jp/"]],[["com"],["https://rdap.verisign.com/com/v1/"]]]})
        }
    };
    let rdap_ipv4 = match site_base {
        Some(b) => json!({"version":"1.0","services":[[["127.0.0.0/8"],[format!("{b}/rdap/")]]]}),
        None => json!({"version":"1.0","services":[]}),
    };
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
        (
            "rdap-bootstrap/ipv4.json".into(),
            serde_json::to_vec_pretty(&rdap_ipv4).unwrap(),
        ),
        ("templates/dmca.en.md".into(), tmpl.as_bytes().to_vec()),
        ("texts/common.ja.md".into(), common.as_bytes().to_vec()),
        ("terms/ja.md".into(), terms_md.as_bytes().to_vec()),
    ];
    // 文言の実物（P-7 の reference/src/texts。notice・scope・country・common）。無ければ上の下書きのまま
    for sub in ["texts", "templates"] {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../reference/src")
            .join(sub);
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if name.ends_with(".md") {
                    if let Ok(bytes) = std::fs::read(e.path()) {
                        v.retain(|(n, _)| n != &format!("{sub}/{name}"));
                        v.push((format!("{sub}/{name}"), bytes));
                    }
                }
            }
        }
    }
    v.sort();
    v
}

pub fn bundled_dir(root: &Path) -> PathBuf {
    bundled_dir_with(root, None)
}

pub fn bundled_dir_with(root: &Path, site_base: Option<&str>) -> PathBuf {
    let dir = root.join("bundled");
    Writer::write_bundle(
        &dir,
        &fixture_files_with(site_base),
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

pub struct Fx {
    pub root: PathBuf,
    pub app: Arc<App>,
    pub sink: Arc<MemorySink>,
    pub os: Arc<RecordingBridge>,
    pub update_key: SigningKey,
}

pub const KEY_ID: [u8; 8] = [1, 2, 3, 4, 5, 6, 7, 8];

pub fn build(app_version: &str, with_models: bool) -> Fx {
    build_opts(app_version, with_models, true)
}

pub fn build_opts(app_version: &str, with_models: bool, self_update: bool) -> Fx {
    build_with(BuildOpts {
        app_version: app_version.into(),
        with_models,
        self_update,
        ..Default::default()
    })
}

/// 組み立ての選択（L1 のシーケンスの試験が使う）。
#[derive(Default)]
pub struct BuildOpts {
    pub app_version: String,
    pub with_models: bool,
    pub self_update: bool,
    /// 手元の HTTP（投稿先・RDAP・参照情報）。`None` なら外に出ない（既定）。
    pub site_base: Option<String>,
    /// 手元の偽の TSA（core-sign の `FakeTsa`）。
    pub tsa: Option<Vec<core_sign::timestamps::TsaCredential>>,
    /// 2つの `App` で共有する記憶の名簿（S-09）。
    pub lookup: Option<Arc<MemoryLookup>>,
    pub directory: Option<Arc<MemoryDirectory>>,
    pub device_name: Option<String>,
    pub online: bool,
    /// 公開ページ（手元の TUF の置き場。core-ref の `testing::build_repo` と `serve`）と、その root（S-07c）。
    pub sources: Option<Vec<Url>>,
    pub trusted_root: Option<Vec<u8>>,
    /// 引き継ぎの窓の名（S-08。core-backup の段1設計 決め31）。
    pub successor: Option<String>,
    /// 既にある試験の根で組み直す（時計の記録が消えた時の起動の試験。段2設計 項1）。無ければ新しい根。
    pub root: Option<PathBuf>,
    /// 鍵保管の種類（無ければ記憶。合言葉のファイルの試験。段2設計 2026-12-11 の項2）。
    pub keystore: Option<KeystoreKind>,
    /// `KeystoreKind::PortalFile` の字（core-identity の決め43）。
    pub portal_passphrase: Option<String>,
    /// 識別番号の種（無ければ OS の乱数。T-L5-06 の「同じ作業」。段1設計 決め132）。
    pub work_id_seed: Option<u64>,
    /// 更新の電子署名の鍵（無ければ乱数。送る側と受ける側が同じ公開鍵を持つ持ち出しキットの往復。段1設計 決め139）。
    pub update_key: Option<SigningKey>,
    /// 更新を入れ替えられない場所から起動した形（実の道は見ない。段1設計 決め144）。
    pub install_read_only: bool,
}

pub fn build_with(o: BuildOpts) -> Fx {
    // 記録は工程に1つの置き場へ（どの App の起動より先に始める。決め110 (a)）
    test_log_dir();
    let app_version = if o.app_version.is_empty() {
        "0.1.0".to_string()
    } else {
        o.app_version
    };
    let with_models = o.with_models;
    let self_update = o.self_update;
    let root = o.root.clone().unwrap_or_else(tempdir);
    let sink = Arc::new(MemorySink::default());
    let os = Arc::new(RecordingBridge::default());
    // ごみ箱は試験の場所の中（利用者の本物のごみ箱に触らない。段1設計 決め116）
    *os.trash_dir.lock().unwrap() = Some(root.join("trash"));
    // 試験は本物の OS の鍵保管に触らない（下の設定の書き込みが端末の番号を鍵保管に聞き、開発の機械では利用者の鍵束の
    // 本番の service の項目を読み書きし、CI には Secret Service が無い。core-identity の段1設計 決め43 の (259) で露見）
    assert_ne!(
        o.keystore,
        Some(KeystoreKind::Os),
        "試験の組み立ては OS の鍵保管を使わない"
    );
    let key = o.update_key.clone().unwrap_or_else(signing_key);
    let pubkey = minisign::public_key_of(&key, KEY_ID).to_tauri_string();
    let cfg = AppConfig {
        paths: Paths::new(&root.join("data"), &root.join("cache"), &root.join("log")),
        assets_dir: assets(),
        messages_dir: Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../i18n"),
        app_version,
        platform: "linux-x86_64".into(),
        keystore: o.keystore.unwrap_or(KeystoreKind::Memory),
        portal_passphrase: o.portal_passphrase.clone().map(zeroize::Zeroizing::new),
        online: o.online,
        with_models,
        sources: o.sources.unwrap_or_else(|| {
            o.site_base
                .as_deref()
                .and_then(|b| format!("{b}/site/").parse().ok())
                .into_iter()
                .collect()
        }),
        bundled_reference: Some(bundled_dir_with(&root, o.site_base.as_deref())),
        trusted_root: o.trusted_root.unwrap_or_default(),
        update_pubkey: pubkey,
        device_name: o.device_name.unwrap_or_else(|| "試験の端末".into()),
        events: sink.clone(),
        os: os.clone(),
        lookup: o.lookup.unwrap_or_else(|| Arc::new(MemoryLookup::new())),
        directory: o
            .directory
            .unwrap_or_else(|| Arc::new(MemoryDirectory::new())),
        sync_in_memory: true,
        self_update,
        install_read_only: o.install_read_only,
        tsa_override: o.tsa,
        identifier: match &o.successor {
            Some(n) => crate::commands::backup::successor_identifier(n),
            None => crate::APP_IDENTIFIER.into(),
        },
        successor: o.successor.clone(),
        work_id_seed: o.work_id_seed,
    };
    let app = App::build(cfg).unwrap();
    // 試験の根は利用者が選んだ場所に当たる（命令は受けたパスの範囲を確かめるだけ。第1章 6.2。段2設計 項2）
    crate::guard::Guard::allow(&app, std::slice::from_ref(&root));
    // 試験では OS の本人の確かめ（polkit の窓）を出さない（取り込み・記録の消去。第2章 7.4 の設定 G-20）。
    // 合言葉のファイルの施錠で公開鍵のファイルが無い間は端末の番号が分からず書けない（段1設計 決め73。その試験だけ）
    if let Err(e) = app
        .settings
        .set("device.identity.os_auth", serde_json::json!(false))
    {
        assert_eq!(
            app.keystore.status(),
            core_identity::keystore::KeystoreStatus::FileLocked,
            "{e:?}"
        );
    }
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

/// 試験の根の外のパス（別の試験の App の控え、リポジトリの素材）を、利用者が選んだ物として範囲に足す（第1章 6.2。
/// 命令は範囲を確かめるだけ。段2設計 項2）。
pub fn pick(app: &App, path: &Path) {
    crate::guard::Guard::allow(app, &[path.to_path_buf()]);
}

/// L1 の写真のフォルダーの名（D-10 の目印を含む。写真の場所はファイル名だけを記録に出す。第1章 10.4。T-L1-17）。
pub const PHOTOS: &str = "photos-D10MARKPHOTO";

/// D-10 の目印（写真のフォルダー名・合言葉・転載ページの中身・ハンドルネーム・告知先の URL の問い合わせの部分。試験の
/// 設計書 試験_04 の D-10、T-L1-17）。記録に出てはならない（回復の鍵は流すたびに変わる字なので seq_08 がその場で探す）。
pub const MARKS: [&str; 5] = [
    "D10MARKPHOTO",
    "D10MARKPASS",
    "D10MARKPAGE",
    "D10MARKNAME",
    "D10MARKURL",
];

/// 工程に1つの試験の記録の置き場（段1設計 決め110 (a)。T-L1-17）：どの App より先に記録を始め、同じ工程の全部の試験の
/// 記録をここに書く（起動の記録の初めは工程に1度の口なので何もしない）。`assert_clean` はここを探す。
pub fn test_log_dir() -> &'static Path {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let d = core_common::testing::tempdir("client-logs");
        core_common::logging::init_logging(&d, "test");
        d
    })
}

pub fn fx() -> Fx {
    build("0.1.0", false)
}

pub fn create_identity(fx: &Fx) {
    identity::create_identity(
        &fx.app,
        &IdInput {
            // D-10 の目印（ハンドルネーム、告知先の URL の問い合わせの部分。問い合わせは正規化で落ちる。T-L1-17）
            handle: "あやD10MARKNAME".into(),
            role: Some(IdRole::Cosplayer),
            accounts: vec!["https://x.com/aya?s=D10MARKURL".into()],
        },
    )
    .unwrap();
}

pub fn photo_jpeg(dir: &Path, name: &str, w: u32, h: u32) -> PathBuf {
    photo_jpeg_from(dir, name, w, h, None)
}

/// 種ごとに別の中身の試験の写真（`photo_jpeg` の模様に、種で場所を変えた 64×64 の白い四角を描く。性能の試験の写真は
/// 番号ごとに別の写真でないと、製品から見て同じ写真（識別番号が1つ）になる。段1設計 決め175 の (C)）。左上は
/// `(種×97 mod (幅−64), 種×61 mod (高さ−64))`。
pub fn photo_jpeg_seeded(dir: &Path, name: &str, w: u32, h: u32, seed: u32) -> PathBuf {
    photo_jpeg_from(dir, name, w, h, Some(seed))
}

fn photo_jpeg_from(dir: &Path, name: &str, w: u32, h: u32, seed: Option<u32>) -> PathBuf {
    use core_image::encode::{EncodeSettings, Encoder};
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            let base = if x < w / 2 { 40 } else { 220 };
            let n = ((x * 7 + y * 13) % 17) as u8;
            rgb.extend_from_slice(&[base + n, base.saturating_sub(n), base]);
        }
    }
    if let Some(s) = seed {
        const SQ: u32 = 64;
        assert!(w > SQ && h > SQ, "種つきの試験の写真は 64 画素より大きく");
        let (x0, y0) = (
            (u64::from(s) * 97 % u64::from(w - SQ)) as u32,
            (u64::from(s) * 61 % u64::from(h - SQ)) as u32,
        );
        for y in y0..y0 + SQ {
            let row = ((y * w + x0) * 3) as usize;
            rgb[row..row + (SQ * 3) as usize].fill(255);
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

pub fn cleanup(fx: Fx) {
    if let Some(n) = fx.app.sync_node() {
        n.shutdown();
    }
    let _ = std::fs::remove_dir_all(&fx.root);
}

// ---------------------------------------------------------------------------
// 手元の HTTP（S-05 の転載ページと RDAP、S-07 の参照情報。core-case の試験と同じ経路）

#[derive(Clone)]
pub struct Route {
    pub path: String,
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

pub fn jpeg_bytes(w: u32, h: u32, seed: u8) -> Vec<u8> {
    use core_image::encode::{EncodeSettings, Encoder};
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            let n = ((x * 7 + y * 13 + seed as u32) % 17) as u8;
            rgb.extend_from_slice(&[60 + n, 120 + n, 200u8.saturating_sub(n)]);
        }
    }
    let img = core_image::image::Image::new_rgb8(w, h, rgb);
    Encoder::encode(
        &img,
        core_image::Format::Jpeg,
        &EncodeSettings::for_social(),
        None,
    )
    .unwrap()
}

fn html_page(base: &str) -> Vec<u8> {
    format!(
        r#"<!doctype html><html><head><meta property="og:image" content="{base}/og.jpg"><title>t</title></head>
<body><p>D10MARKPAGE</p><img src="/small.jpg" srcset="/small.jpg 320w, {base}/big.jpg 1280w"><footer>沪ICP备12345678号-2</footer></body></html>"#
    )
    .into_bytes()
}

/// 手元の HTTP が受けた要求（T-L1-15：端末の外へ送る物を見る）。
#[derive(Clone, Debug)]
pub struct SeenRequest {
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body_len: usize,
}

static SEEN: std::sync::Mutex<Vec<SeenRequest>> = std::sync::Mutex::new(Vec::new());

/// これまでに手元の HTTP が受けた要求（全部の `serve_site`）。
pub fn seen_requests() -> Vec<SeenRequest> {
    SEEN.lock().unwrap().clone()
}

pub fn clear_seen_requests() {
    SEEN.lock().unwrap().clear();
}

/// 手元の HTTP を1つ立て、根の URL（`http://127.0.0.1:port`）を返す。経路は `site_routes` と `extra`。受けた要求は `seen_requests`。
pub fn serve_site(extra: Vec<Route>) -> String {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    let l0 = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", l0.local_addr().unwrap());
    drop(l0);
    let html = || {
        vec![(
            "Content-Type".to_string(),
            "text/html; charset=utf-8".to_string(),
        )]
    };
    let jpeg = || vec![("Content-Type".to_string(), "image/jpeg".to_string())];
    let rdap = || {
        vec![(
            "Content-Type".to_string(),
            "application/rdap+json".to_string(),
        )]
    };
    let mut routes = vec![
        Route { path: "/post".into(), status: 200, headers: html(), body: html_page(&base) },
        Route { path: "/og.jpg".into(), status: 200, headers: jpeg(), body: jpeg_bytes(96, 64, 1) },
        Route { path: "/big.jpg".into(), status: 200, headers: jpeg(), body: jpeg_bytes(128, 96, 2) },
        Route { path: "/small.jpg".into(), status: 200, headers: jpeg(), body: jpeg_bytes(32, 24, 2) },
        Route { path: "/private".into(), status: 302, headers: vec![("Location".into(), "/login".into())], body: vec![] },
        Route { path: "/login".into(), status: 200, headers: html(), body: b"<html>login</html>".to_vec() },
        Route { path: "/rdap/ip/127.0.0.1".into(), status: 200, headers: rdap(), body: json!({
            "objectClassName": "ip network", "handle": "NET-127", "name": "LOOPBACK", "country": "JP",
            "startAddress": "127.0.0.0", "endAddress": "127.255.255.255",
            "entities": [{"roles": ["registrant"], "vcardArray": ["vcard", [["fn", {}, "text", "Loop Org"]]],
                "entities": [{"roles": ["abuse"], "vcardArray": ["vcard", [["email", {}, "text", "abuse@loop.test"]]]}]}]
        }).to_string().into_bytes() },
    ];
    routes.extend(extra);
    let listener = TcpListener::bind(base.trim_start_matches("http://")).unwrap();
    let routes = Arc::new(routes);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut st) = stream else { break };
            let routes = routes.clone();
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                loop {
                    let n = st.read(&mut tmp).unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                        break;
                    }
                }
                let head = String::from_utf8_lossy(&buf).to_string();
                let path = head
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/")
                    .to_string();
                {
                    let method = head.split_whitespace().next().unwrap_or("").to_string();
                    let headers: Vec<(String, String)> = head
                        .lines()
                        .skip(1)
                        .filter_map(|l| {
                            l.split_once(':')
                                .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
                        })
                        .collect();
                    let body_len = headers
                        .iter()
                        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                        .and_then(|(_, v)| v.parse().ok())
                        .unwrap_or(0);
                    SEEN.lock().unwrap().push(SeenRequest {
                        method,
                        path: path.clone(),
                        headers,
                        body_len,
                    });
                }
                let r = routes
                    .iter()
                    .find(|r| r.path == path)
                    .cloned()
                    .unwrap_or(Route {
                        path,
                        status: 404,
                        headers: vec![("Content-Type".into(), "text/html".into())],
                        body: b"<html><body>gone</body></html>".to_vec(),
                    });
                let mut out = format!(
                    "HTTP/1.1 {} X\r\nContent-Length: {}\r\nConnection: close\r\n",
                    r.status,
                    r.body.len()
                );
                for (k, v) in &r.headers {
                    out.push_str(&format!("{k}: {v}\r\n"));
                }
                out.push_str("\r\n");
                let _ = st.write_all(out.as_bytes());
                let _ = st.write_all(&r.body);
            });
        }
    });
    base
}

// ---------------------------------------------------------------------------
// fixtures（第17稿 5.7）と閉じの確かめ（第17稿 6.2）

/// 命令の戻りを `dev/generated/fixtures/<命令>.json` に書く。揺れる欄（識別番号・日時・ハッシュ・経路）は固定の値に置き換える。
pub fn fixture<T: serde::Serialize>(command: &str, value: &T) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generated/fixtures");
    std::fs::create_dir_all(&dir).unwrap();
    let mut v = serde_json::to_value(value).unwrap();
    normalize(&mut v, &mut std::collections::HashMap::new());
    let text = serde_json::to_string_pretty(&v).unwrap() + "\n";
    let path = dir.join(format!("{command}.json"));
    // 形（鍵と型）が今のファイルと同じなら書かない（fixtures は形の見本で、値の揺れで書き換えない。全体実装設計書 5.7。
    // app-client の段2設計 DA9）
    let old = std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok());
    if old.as_ref().is_some_and(|o| same_shape(o, &v)) {
        return;
    }
    std::fs::write(path, text).unwrap();
}

/// 形（鍵と型）が同じか。配列は要素の形を互いに覆うかで比べ（並びと数に依らない）、空の配列はどの配列とも同じとみなす
/// （要素が見えないだけで値の揺れ）。先頭の要素だけで比べると、種類の混ざる一覧（承認書と取り消し書の `list_grants`）の
/// 並びや、組の中の一覧の空・空でない（`regenerate_enclosure`）で書き換えた（2026-12-10。app-client の段2設計 CB10）。
pub(crate) fn same_shape(a: &serde_json::Value, b: &serde_json::Value) -> bool {
    use serde_json::Value;
    match (a, b) {
        (Value::Array(x), Value::Array(y)) => {
            x.is_empty()
                || y.is_empty()
                || (x.iter().all(|p| y.iter().any(|q| same_shape(p, q)))
                    && y.iter().all(|q| x.iter().any(|p| same_shape(p, q))))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, p)| y.get(k).is_some_and(|q| same_shape(p, q)))
        }
        (Value::Null, Value::Null)
        | (Value::Bool(_), Value::Bool(_))
        | (Value::Number(_), Value::Number(_))
        | (Value::String(_), Value::String(_)) => true,
        _ => false,
    }
}

/// 値を固定する。識別子は同じ fixture の中で出た順に `fixed-1`, `fixed-2`…（元が同じなら同じ値。画面の keyed each が重複の鍵で落ちないため）。
fn normalize(v: &mut serde_json::Value, ids: &mut std::collections::HashMap<String, String>) {
    use serde_json::Value;
    match v {
        Value::Object(m) => {
            for (k, x) in m.iter_mut() {
                if let Value::String(s) = x {
                    let k = k.as_str();
                    if k.ends_with("_at")
                        || k == "at"
                        || k == "when"
                        || k == "created_at"
                        || k == "gen_time"
                        || k == "mtime"
                        || k == "taken_at"
                        || k == "updated_at"
                        || k == "date"
                    {
                        *s = "2026-01-01T00:00:00Z".into();
                    } else if k.ends_with("sha256")
                        || k.ends_with("_hex")
                        || k == "pdq"
                        || k == "iscc"
                        || k == "iscc_content"
                        || k == "hash"
                    {
                        // ハッシュも出た順に 0…1, 0…2（同じ元は同じ値。証拠の一覧の鍵が重複しないため）
                        let len = s.len().clamp(8, 64);
                        let n = ids.len() + 1;
                        *s = ids
                            .entry(format!("#{s}"))
                            .or_insert_with(|| format!("{n:0>len$}"))
                            .clone();
                    } else if k == "id"
                        || k.ends_with("_id")
                        || k == "display"
                        || k == "work_id"
                        || k == "case_id"
                        || k == "serial"
                        || k == "cert_serial"
                    {
                        let n = ids.len() + 1;
                        *s = ids
                            .entry(s.clone())
                            .or_insert_with(|| format!("fixed-{n}"))
                            .clone();
                    } else if k == "path"
                        || k.ends_with("_path")
                        || k.ends_with("_dir")
                        || k == "root"
                        || k == "sums"
                    {
                        *s = "/fixed/path".into();
                    } else if s.chars().count() > 4000 {
                        // fixtures は形の見本（第17稿 5.7）。長い本文（ライセンスの一覧等）は頭だけ残す
                        let head: String = s.chars().take(4000).collect();
                        *s = format!("{head}…");
                    }
                } else {
                    normalize(x, ids);
                }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| normalize(x, ids)),
        Value::String(s) if s.chars().count() > 4000 => {
            let head: String = s.chars().take(4000).collect();
            *s = format!("{head}…");
        }
        _ => {}
    }
}

/// 試験の終わりの共通の確かめ（第17稿 6.2）：連鎖の検証が通り、`state/` に処理中の印が無く、一時の名前が残らない。
pub fn assert_clean(fx: &Fx) {
    // 1日1回の印に依らず毎回全件を見る
    let _ = std::fs::remove_file(fx.app.paths.state_dir().join("last-verify.json"));
    let report = core_store::startup::verify_all_on_startup(
        &fx.app.paths,
        &fx.app.chain,
        &fx.app.work_index,
    )
    .unwrap();
    let c = &report.chains;
    assert!(
        c.quarantined.is_empty() && c.broken.is_empty() && c.head_mismatch.is_empty(),
        "連鎖の検証に通らない行 quarantined={:?} broken={:?} head={:?}",
        c.quarantined,
        c.broken,
        c.head_mismatch
    );
    let state = fx.app.paths.state_dir();
    if let Ok(rd) = std::fs::read_dir(&state) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            assert!(
                !name.starts_with("case-"),
                "登録の段の印が残っている {name}"
            );
        }
    }
    assert!(
        fx.app.export_queue.temps().is_empty(),
        "書き出しの一時の名前が残っている"
    );
    // T-L1-17：記録（ログ）に D-10 の目印が1つも無い（写真の場所はファイル名だけ。第1章 10.4）
    let hits = core_common::logging::find_in_logs(test_log_dir(), &MARKS);
    assert!(hits.is_empty(), "記録に目印が出ている {hits:?}");
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p
                    .file_name()
                    .map(|n| n.to_string_lossy().starts_with("~$"))
                    .unwrap_or(false)
                {
                    out.push(p);
                }
            }
        }
    }
    let mut tmp = Vec::new();
    walk(fx.app.paths.data_dir(), &mut tmp);
    assert!(tmp.is_empty(), "一時のファイルが残っている {tmp:?}");
}

/// QR を PNG に描く（`decode_recovery_qr` の入力。1モジュール4画素、静かな領域4）。
pub fn qr_png(dir: &Path, url: &core_common::url::AppUrl) -> PathBuf {
    use core_image::encode::{EncodeSettings, Encoder};
    let code = core_common::qr::encode(url).unwrap();
    let scale = 4u32;
    let quiet = 4u32;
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
                        rgb[i] = 0;
                        rgb[i + 1] = 0;
                        rgb[i + 2] = 0;
                    }
                }
            }
        }
    }
    let img = core_image::image::Image::new_rgb8(side, side, rgb);
    let bytes = Encoder::encode(
        &img,
        core_image::Format::Png,
        &EncodeSettings::for_delivery(core_image::Format::Png),
        None,
    )
    .unwrap();
    std::fs::create_dir_all(dir).unwrap();
    let p = dir.join("qr.png");
    std::fs::write(&p, bytes).unwrap();
    p
}
