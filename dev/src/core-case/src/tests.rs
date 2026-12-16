// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 手順9・10：台帳 CAS-002〜006 と、第6章 2.2・2.2.1・2.2.2・3.3・4.1・4.2・5・6・7・8・3.4 の確かめ。
//! 外との通信は手元の HTTP（127.0.0.1）と偽の TSA（core-sign の test-support）。

use std::collections::BTreeMap;
use std::io::{Read as _, Write as _};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use core_common::algo::WhatwgNormalizer;
use core_common::clock::Clock;
use core_common::hash::{hex, sha256};
use core_common::ids::WorkId;
use core_common::qr::Pixels8;
use core_common::text::Lang;
use core_common::url::{HostPattern, PathKind, PathPattern, PlatformId, PlatformRule};
use core_identity::identity::IdentityStore;
use core_identity::keystore::Keystore;
use core_identity::validator::{IdentityInput as IdInput, Role, Validator};
use core_image::encode::{EncodeSettings, Encoder};
use core_image::{Format, Image};
use core_mark::watermark::{ModelInfo, SoftBindingValue, Variant, Watermark};
use core_net::http::{RawExchange, Response};
use core_sign::model::*;
use core_sign::testing::{fake_tsa, FakeTsa};
use core_sign::timestamps::Timestamps;
use core_store::archive::{zip_read, Entry, ZipLimits};
use core_store::chain::{Chain, ClockSource};
use core_store::paths::Paths;
use core_store::schema::Schema;
use serde_json::json;
use url::Url;

use crate::bundle::Bundle;
use crate::capture::{classify, exif_to_rfc3339, Capture};
use crate::cases::Cases;
use crate::html::{has_images, largest_of_srcset, pick_images};
use crate::matcher::Matcher;
use crate::model::*;
use crate::registrar::Registrar;
use crate::status::Status;
use crate::testing::*;
use crate::wacz::{self, check_compat, compat_rows, read_digest, verify_signed_data, WaczSigner};
use crate::warc::{list_records, surt, WarcFile};
use crate::whois::{find_icp, rdap_base_for_domain, rdap_base_for_ip, Whois};
use crate::{CaseEnv, COMPAT_YAML, EVIDENCE_LIMIT};

// ---------------------------------------------------------------------------
// 足場

/// 文言のファイル（i18n）を読み込む（報告書と手順書の文を鍵から引く。段1設計 決め25）。
fn init_messages() {
    core_common::text::init(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../i18n"));
}

fn tempdir() -> PathBuf {
    core_common::testing::tempdir("case")
}

/// 取り下げた証拠のフォルダーを OS のごみ箱へ移すと、元の場所から消える（第6章 7。段1設計 決め58。macOS は許しの
/// 要らない NSFileManager の方式）。利用者の本物のごみ箱に触るので既定では流さず、CI の pixels の job の Windows・macOS
/// の段で `--ignored` で流す（runner のごみ箱は使い捨て）。
#[test]
#[ignore = "OS の本物のごみ箱に触る（CI の Windows・macOS の段で流す）"]
fn os_trash_moves_a_folder_on_this_os() {
    use crate::TrashBin;
    let root = tempdir();
    let evidence = root.join("evidence");
    std::fs::create_dir_all(evidence.join("warc")).unwrap();
    std::fs::write(evidence.join("warc").join("a.warc"), b"x").unwrap();
    crate::OsTrash.trash(&evidence).unwrap();
    assert!(!evidence.exists(), "元の場所に残らない");
    let _ = std::fs::remove_dir_all(&root);
}

/// Flatpak の版は、証拠のフォルダーを O_PATH の fd で xdg-desktop-portal の `org.freedesktop.portal.Trash.TrashFile`
/// に渡し、答え1で移した、0で誤り（段1設計 決め59）。本物の portal は机のごみ箱に触るので、p2p の繋ぎの偽の portal で、
/// 渡った fd の開き方と指す道を見る。
#[cfg(target_os = "linux")]
#[test]
fn flatpak_trash_passes_an_o_path_fd_to_the_portal() {
    use std::os::fd::AsRawFd;
    use std::os::unix::net::UnixStream;
    struct FakeTrash {
        answer: u32,
        got: Arc<Mutex<Option<(i32, PathBuf)>>>,
    }
    #[zbus::interface(name = "org.freedesktop.portal.Trash")]
    impl FakeTrash {
        fn trash_file(&self, fd: zbus::zvariant::OwnedFd) -> u32 {
            // SAFETY: 受けた fd の開き方の印を読むだけ
            let flags = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GETFL) };
            let path = std::fs::read_link(format!("/proc/self/fd/{}", fd.as_raw_fd())).unwrap();
            *self.got.lock().unwrap() = Some((flags, path));
            self.answer
        }
    }
    let root = tempdir();
    let evidence = root.join("evidence");
    std::fs::create_dir_all(&evidence).unwrap();
    for answer in [1u32, 0] {
        let got = Arc::new(Mutex::new(None));
        let (a, b) = UnixStream::pair().unwrap();
        let fake = FakeTrash {
            answer,
            got: got.clone(),
        };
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
        let r = crate::portal_trash(&client, &evidence);
        let (flags, path) = got.lock().unwrap().clone().expect("portal に届く");
        assert_eq!(flags & libc::O_PATH, libc::O_PATH, "O_PATH で渡す");
        assert_eq!(
            flags & libc::O_NOFOLLOW,
            0,
            "portal は O_NOFOLLOW の O_PATH を断る"
        );
        assert_eq!(path, evidence.canonicalize().unwrap());
        if answer == 1 {
            assert_eq!(r, Ok(()));
        } else {
            assert!(r.is_err(), "答え0は移せなかった（第6章 7 の道）");
        }
    }
    let _ = std::fs::remove_dir_all(&root);
}

fn assets() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets")
}

fn paths_in(root: &Path) -> Paths {
    let p = Paths::new(&root.join("data"), &root.join("cache"), &root.join("log"));
    p.ensure_layout().unwrap();
    p
}

fn rules(host: &str) -> Vec<PlatformRule> {
    vec![PlatformRule {
        id: PlatformId("x".into()),
        hosts: vec![HostPattern("x.com".into()), HostPattern(host.into())],
        paths: vec![PathPattern {
            kind: PathKind::Post,
            glob: "/*/status/*".into(),
        }],
    }]
}

fn photo_image(w: u32, h: u32, seed: u8) -> Image {
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            let base = if x < w / 2 { 40 } else { 220 };
            let n = ((x * 7 + y * 13 + seed as u32 * 31) % 17) as u8;
            rgb.extend_from_slice(&[base + n, base.saturating_sub(n), base ^ seed]);
        }
    }
    Image::new_rgb8(w, h, rgb)
}

fn jpeg_bytes(w: u32, h: u32, seed: u8) -> Vec<u8> {
    Encoder::encode(
        &photo_image(w, h, seed),
        Format::Jpeg,
        &EncodeSettings::for_social(),
        None,
    )
    .unwrap()
}

fn write_jpeg(dir: &Path, name: &str, w: u32, h: u32, seed: u8) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, jpeg_bytes(w, h, seed)).unwrap();
    p
}

fn write_png(dir: &Path, name: &str) -> PathBuf {
    let bytes = Encoder::encode(
        &photo_image(64, 48, 3),
        Format::Png,
        &EncodeSettings::for_social(),
        None,
    )
    .unwrap();
    let p = dir.join(name);
    std::fs::write(&p, bytes).unwrap();
    p
}

struct Ident {
    store: Arc<IdentityStore>,
    keystore: Arc<Keystore>,
    paths: Paths,
}

fn identity_in(root: &Path) -> Ident {
    let paths = paths_in(root);
    let keystore = Arc::new(Keystore::memory());
    let store = IdentityStore::open(
        paths.clone(),
        keystore.clone(),
        Arc::new(Schema::new()),
        ClockSource::Own(Clock::open_for_test(&paths.state_dir())),
    )
    .unwrap();
    let n = Validator::validate_input(
        &IdInput {
            handle: "あや".into(),
            role: Some(Role::Cosplayer),
            accounts: vec!["https://x.com/aya".into()],
        },
        &WhatwgNormalizer,
        // 告知先アカウントはアカウントの形を確かめる（core-identity の段1設計 決め39）ので、x のアカウントの道を足した表
        &{
            let mut r = rules("x.com");
            r[0].paths.insert(
                0,
                PathPattern {
                    kind: PathKind::Profile,
                    glob: "/*".into(),
                },
            );
            r
        },
    )
    .unwrap();
    store.create(&n).unwrap();
    Ident {
        store: Arc::new(store),
        keystore,
        paths,
    }
}

/// 透かし：読み出す番号を決め打ちする（モデルは使わない）。
struct FakeWm(Mutex<Option<WorkId>>);

impl Watermark for FakeWm {
    fn embed(
        &self,
        pixels: &Pixels8,
        id: WorkId,
    ) -> Result<(Pixels8, SoftBindingValue), core_common::error::Event> {
        Ok((pixels.clone(), SoftBindingValue::from_work_id(id)))
    }
    fn extract(
        &self,
        _pixels: &Pixels8,
        _all: bool,
    ) -> Result<Option<WorkId>, core_common::error::Event> {
        Ok(*self.0.lock().unwrap())
    }
    fn model_info(&self) -> ModelInfo {
        ModelInfo {
            variant: Variant::Q,
            model_version: "fake".into(),
            encoder_sha256: String::new(),
            decoder_sha256: String::new(),
        }
    }
}

fn env_in(
    id: &Ident,
    http: Option<Arc<core_net::http::Http>>,
    watermark: Option<Arc<dyn Watermark>>,
) -> CaseEnv {
    let chain = Arc::new(Chain::with_clock(
        id.paths.clone(),
        id.store.signer(),
        Arc::new(Schema::new()),
        ClockSource::Own(Clock::open_for_test(&id.paths.state_dir())),
    ));
    CaseEnv {
        paths: id.paths.clone(),
        chain,
        identity: id.store.clone(),
        keystore: id.keystore.clone(),
        http,
        dns: None,
        watermark,
        timestamps: Arc::new(Timestamps::new(
            id.paths.clone(),
            Arc::new(Clock::open_for_test(&id.paths.state_dir().join("ts-clock"))),
            Arc::new(core_store::schema::Schema::new()),
        )),
        app_version: "0.1.0".into(),
        page_user_agent: "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36".into(),
        page_accept_language: "ja,en;q=0.8".into(),
        lang: Lang::Ja,
        known_roots: vec![],
        evidence_limit: EVIDENCE_LIMIT,
        // 試験の場所の中のごみ箱（段1設計 決め54。利用者の本物のごみ箱に触らない）
        trash: Arc::new(crate::testing::DirTrash(
            id.paths.data_dir().parent().unwrap().join("trash"),
        )),
    }
}

fn sample_work(id: WorkId, original: &Path, pdq: &str, iscc_content: &str) -> WorkView {
    let h = core_common::hash::sha256_file(original)
        .map(|h| core_common::hash::hex(&h))
        .unwrap_or_else(|_| "0".repeat(64));
    let data = WorkData {
        schema: "nrsd.work/1".into(),
        id: WorkIdRecord::of(id),
        stream: Stream::Sns,
        original: Original {
            sha256: h,
            format: "jpg".into(),
            width: 64,
            height: 48,
            pdq: None,
            pdq_quality: None,
            path: original.to_string_lossy().to_string(),
            versions: vec![],
            date_time_original: None,
        },
        output: Output {
            sha256: "1".repeat(64),
            format: "jpg".into(),
            width: 64,
            height: 48,
            pdq: pdq.into(),
            pdq_quality: Some(100),
            iscc: Some("ISCC:X".into()),
            iscc_content: Some(iscc_content.into()),
            file_name: "a.jpg".into(),
            original_name: "orig.jpg".into(),
            name_fix: None,
            locations: vec![],
        },
        manifest: String::new(),
        rights: Rights {
            scope_id: "P2+A1".into(),
            scope_version: 1,
            enclosure_hashes: None,
            ref_version: 1,
            text_file_hashes: vec![],
        },
        co_rights: None,
        grantor: None,
        signer: SignerRecord {
            cert_serial: "01".into(),
            root_sha256: "2".repeat(64),
        },
        tsa: TsaRecord {
            state: TsaState::Attached,
            responses: vec![TsResponseRecord {
                tsa_id: "t".into(),
                gen_time: "2026-09-01T00:00:00Z".into(),
                response_b64: String::new(),
                root_sha256: None,
            }],
        },
        app: AppInfo {
            app_version: "0.1.0".into(),
            c2pa_version: "x".into(),
            watermark_variant: "Q".into(),
            watermark_model_version: "x".into(),
            color_engine: "moxcms".into(),
            pdq_threshold: 31,
        },
        created_at: "2026-10-03T00:00:00Z".into(),
        duplicate_of: None,
        ingredients: vec![],
        shoot: Some("秋".into()),
        batch_id: "b".into(),
    };
    WorkView {
        shoot_now: data.shoot.clone(),
        coholder_now: data.co_rights.as_ref().map(|c| c.handle.clone()),
        scope_unreadable: false,
        originals: Vec::new(),
        data,
        corrections: vec![],
        published: vec![],
        stream: "works/2026/b".into(),
        seq: 1,
        created_estimated: None,
        clock_jumped: false,
    }
}

/// 手元の HTTP の経路。
#[derive(Clone)]
struct Route {
    path: String,
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

fn html_page(base: &str) -> Vec<u8> {
    format!(
        r#"<!doctype html><html><head><meta property="og:image" content="{base}/og.jpg"><title>t</title></head>
<body><img src="/small.jpg" srcset="/small.jpg 320w, {base}/big.jpg 1280w"><img src="data:image/png;base64,AAAA">
<footer>沪ICP备12345678号-2</footer></body></html>"#
    )
    .into_bytes()
}

fn rdap_ip_json(abuse: &str) -> Vec<u8> {
    json!({
        "objectClassName": "ip network", "handle": "NET-127", "name": "LOOPBACK", "country": "JP",
        "startAddress": "127.0.0.0", "endAddress": "127.255.255.255",
        "arin_originas0_originautnums": [64512],
        "entities": [
            {"roles": ["registrant"], "vcardArray": ["vcard", [["fn", {}, "text", "Loop Org"]]],
             "entities": [{"roles": ["abuse"], "vcardArray": ["vcard", [["email", {}, "text", abuse], ["tel", {}, "text", "+81-0"]]]}]}
        ]
    })
    .to_string()
    .into_bytes()
}

fn rdap_domain_json(base: &str) -> Vec<u8> {
    json!({
        "objectClassName": "domain", "ldhName": "example.test", "status": ["active"],
        "events": [{"eventAction": "registration", "eventDate": "2020-01-01T00:00:00Z"}, {"eventAction": "expiration", "eventDate": "2030-01-01T00:00:00Z"}],
        "entities": [{"roles": ["registrar"], "handle": "9", "links": [{"rel": "related", "href": format!("{base}/rdap/registrar")}]}]
    })
    .to_string()
    .into_bytes()
}

fn rdap_registrar_json() -> Vec<u8> {
    json!({
        "objectClassName": "domain", "ldhName": "example.test",
        "entities": [{"roles": ["registrar"], "vcardArray": ["vcard", [["fn", {}, "text", "Reg Inc"]]],
            "entities": [{"roles": ["abuse"], "vcardArray": ["vcard", [["email", {}, "text", "abuse@reg.test"]]]}]}]
    })
    .to_string()
    .into_bytes()
}

/// 自分の番地を経路の本文に埋めるため、先に bind して番地を決める。
fn reserve_base() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    base
}

fn site_routes(base: &str) -> Vec<Route> {
    let html = || {
        vec![(
            "Content-Type".to_string(),
            "text/html; charset=utf-8".to_string(),
        )]
    };
    vec![
        Route {
            path: "/post".into(),
            status: 200,
            headers: html(),
            body: html_page(base),
        },
        Route {
            path: "/og.jpg".into(),
            status: 200,
            headers: vec![("Content-Type".into(), "image/jpeg".into())],
            body: jpeg_bytes(96, 64, 1),
        },
        Route {
            path: "/big.jpg".into(),
            status: 200,
            headers: vec![("Content-Type".into(), "image/jpeg".into())],
            body: jpeg_bytes(128, 96, 2),
        },
        Route {
            path: "/small.jpg".into(),
            status: 200,
            headers: vec![("Content-Type".into(), "image/jpeg".into())],
            body: jpeg_bytes(32, 24, 2),
        },
        Route {
            path: "/private".into(),
            status: 302,
            headers: vec![("Location".into(), "/login".into())],
            body: vec![],
        },
        Route {
            path: "/login".into(),
            status: 200,
            headers: html(),
            body: b"<html>login</html>".to_vec(),
        },
        Route {
            path: "/rdap/ip/127.0.0.1".into(),
            status: 200,
            headers: vec![("Content-Type".into(), "application/rdap+json".into())],
            body: rdap_ip_json("abuse@loop.test"),
        },
        Route {
            path: "/rdap/domain/example.test".into(),
            status: 200,
            headers: vec![("Content-Type".into(), "application/rdap+json".into())],
            body: rdap_domain_json(base),
        },
        Route {
            path: "/rdap/registrar".into(),
            status: 200,
            headers: vec![("Content-Type".into(), "application/rdap+json".into())],
            body: rdap_registrar_json(),
        },
    ]
}

/// 経路の本文に自分の URL を埋めるため、1度 bind して番地を決めてから同じ番地で待ち受ける。
fn serve_site() -> String {
    let base = reserve_base();
    let routes = site_routes(&base);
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

fn refs_for(base: &str, tsa: Option<&FakeTsa>) -> CaseRefs {
    let host = base
        .trim_start_matches("http://")
        .split(':')
        .next()
        .unwrap()
        .to_string();
    CaseRefs {
        platforms: vec![PlatformInfo {
            rule: PlatformRule {
                id: PlatformId("loop".into()),
                hosts: vec![HostPattern(host)],
                paths: vec![PathPattern {
                    kind: PathKind::Post,
                    glob: "/post".into(),
                }],
            },
            c2pa_survives: Some(true),
        }],
        clearurls: Default::default(),
        rdap: RdapBootstrap {
            ipv4: json!({"services": [[["127.0.0.0/8"], [format!("{base}/rdap/")]], [["10.0.0.0/8"], ["https://other.test/"]]]}),
            ipv6: json!({"services": []}),
            dns: json!({"services": [[["test"], [format!("{base}/rdap/")]]]}),
        },
        tsa_free: tsa.map(|t| vec![t.credential(1)]).unwrap_or_default(),
        tsa_paid: vec![],
    }
}

fn input(
    url: &str,
    image: Option<PathBuf>,
    screenshot: Option<PathBuf>,
    capture: bool,
) -> CaseInput {
    CaseInput {
        url: url.into(),
        image: image.map(ImageInput::File),
        screenshots: screenshot.into_iter().collect(),
        wacz: None,
        capture_page: capture,
        notes: UserNotes {
            account: Some("thief".into()),
            commercial: vec![CommercialKind::PaidDistribution],
            ..Default::default()
        },
        tsa: TsaChoice::Free,
        screen_opened_at: crate::now_rfc3339(),
    }
}

fn http() -> Arc<core_net::http::Http> {
    Arc::new(core_net::http::Http::new("0.1.0").unwrap())
}

// ---------------------------------------------------------------------------
// WARC・HTML・WACZ（第6章 2.2・2.2.1・2.2.2）

#[test]
fn warc_records_are_gzip_members_with_cdxj() {
    let root = tempdir();
    let p = root.join("capture-1.warc.gz");
    let mut w = WarcFile::begin(
        &p,
        "capture-1.warc.gz",
        "c2pa4cosplayer/0.1.0",
        "2026-10-03T00:00:00Z",
    )
    .unwrap();
    let url = Url::parse("https://www.Example.com/a/b?x=1").unwrap();
    let resp = Response {
        status: 200,
        body: b"<html>hi</html>".to_vec(),
        headers: vec![("content-type".into(), "text/html; charset=utf-8".into())],
        final_url: url.clone(),
        ip: Some("127.0.0.1".parse().unwrap()),
        tls_subject: None,
        tls_issuer: None,
        exchanges: vec![
            RawExchange {
                request_head: b"GET /old HTTP/1.1\r\nHost: www.example.com\r\n\r\n".to_vec(),
                response_head: b"HTTP/1.1 301 Moved\r\nLocation: /a/b?x=1\r\n\r\n".to_vec(),
                url: Url::parse("https://www.example.com/old").unwrap(),
            },
            RawExchange {
                request_head: b"GET /a/b?x=1 HTTP/1.1\r\nHost: www.example.com\r\n\r\n".to_vec(),
                response_head: b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\r\n".to_vec(),
                url: url.clone(),
            },
        ],
    };
    w.response(&resp, "2026-10-03T00:00:01Z", true).unwrap();
    w.metadata(
        url.as_str(),
        &[("fetched-at".into(), "2026-10-03T00:00:01Z".into())],
        "2026-10-03T00:00:01Z",
    )
    .unwrap();
    w.resource(
        "dns:example.com?type=A",
        "application/dns-message",
        vec![1, 2, 3],
        "2026-10-03T00:00:02Z",
    )
    .unwrap();
    let cdx = w.cdxj();
    let (path, sha, size) = w.finish().unwrap();
    assert_eq!(path, p);
    assert_eq!(core_common::hash::sha256_file(&p).unwrap(), sha);
    assert_eq!(std::fs::metadata(&p).unwrap().len(), size);
    let recs = list_records(&p).unwrap();
    let types: Vec<&str> = recs.iter().map(|(t, _)| t.as_str()).collect();
    assert_eq!(
        types,
        vec!["warcinfo", "request", "response", "request", "response", "metadata", "resource"]
    );
    assert_eq!(recs[6].1, "dns:example.com?type=A");
    assert_eq!(surt(&url), "com,example)/a/b?x=1");
    let lines: Vec<&str> = cdx.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines
        .iter()
        .any(|l| l.starts_with("com,example)/a/b?x=1 20261003000001 {")));
    assert!(lines
        .iter()
        .any(|l| l.contains("\"status\":\"200\"")
            && l.contains("\"filename\":\"capture-1.warc.gz\"")));
    assert!(lines.iter().any(|l| l.contains("\"status\":\"301\"")));
}

#[test]
fn html_picks_og_image_then_img_srcset_largest() {
    let base = Url::parse("https://site.test/p/1").unwrap();
    let html = html_page("https://cdn.test");
    let urls = pick_images(&html, &base, 5);
    let s: Vec<String> = urls.iter().map(|u| u.to_string()).collect();
    assert_eq!(
        s,
        vec!["https://cdn.test/og.jpg", "https://cdn.test/big.jpg"]
    );
    assert_eq!(
        largest_of_srcset("/a.jpg 1x, /b.jpg 2x"),
        Some("/b.jpg".into())
    );
    assert_eq!(
        largest_of_srcset("/w.jpg 640w,/x.jpg 1920w"),
        Some("/x.jpg".into())
    );
    assert!(has_images(&html));
    assert!(!has_images(b"<html><body>text only</body></html>"));
    assert_eq!(
        pick_images(
            b"<html><img src='/a.png'><img src='/a.png'><img src='/b.png'>",
            &base,
            1
        )
        .len(),
        1
    );
}

#[test]
fn wacz_import_checks_hashes_compat_and_resigns() {
    let root = tempdir();
    let id = identity_in(&root);
    let tsx = Timestamps::new(
        id.paths.clone(),
        Arc::new(Clock::open_for_test(&root.join("ts-clock"))),
        Arc::new(core_store::schema::Schema::new()),
    );
    let rs = id.store.signer();
    let signer = WaczSigner {
        record_signer: rs.as_ref(),
        http: None,
        tsa_set: &[],
        timestamps: &tsx,
        software: "c2pa4cosplayer/0.1.0".into(),
    };
    let ev = root.join("evidence");
    let ok = fake_extension_wacz(&root, "nrsd-capture/1.0 (Firefox/130)", false);
    let imp = wacz::import(&ok, &ev, "0.1.0", &signer).unwrap();
    assert!(imp.path.is_file());
    assert_eq!(imp.extension.browser.as_deref(), Some("Firefox/130"));
    assert_eq!(imp.extension.page_ts, vec!["2026-10-03T00:00:00Z"]);
    let digest = read_digest(&imp.path).unwrap();
    let sd: wacz::SignedData = serde_json::from_value(digest["signedData"].clone()).unwrap();
    verify_signed_data(&sd).unwrap();
    // signedData は anonymous の形の欄だけ、`created` は拡張の datapackage.json の値（段1設計 決め52）
    let mut keys: Vec<&String> = digest["signedData"].as_object().unwrap().keys().collect();
    keys.sort();
    assert_eq!(
        keys,
        [
            "created",
            "hash",
            "publicKey",
            "signature",
            "software",
            "version"
        ]
    );
    assert_eq!(sd.created, "2026-10-03T00:00:00Z");
    wacz::verify_identity(&digest).unwrap();
    assert!(digest["identitySignature"].get("timeSignature").is_none());
    assert!(digest.get("extensionSignedData").is_none());
    // CAS-004：ハッシュが合わない
    std::fs::create_dir_all(root.join("bad")).unwrap();
    std::fs::create_dir_all(root.join("new")).unwrap();
    let bad = fake_extension_wacz(&root.join("bad"), "nrsd-capture/1.0", true);
    assert_eq!(
        wacz::import(&bad, &ev, "0.1.0", &signer)
            .unwrap_err()
            .number_text(),
        "CAS-004"
    );
    // CAS-003：拡張が新しすぎる
    let newer = fake_extension_wacz(&root.join("new"), "nrsd-capture/9.0", false);
    assert_eq!(
        wacz::import(&newer, &ev, "0.1.0", &signer)
            .unwrap_err()
            .number_text(),
        "CAS-003"
    );
}

/// ReplayWeb.page の確かめ（wabac.js 2.28.2 の src/wacz/certutils.ts の `verifyWACZSignature` の anonymous の道）と同じ
/// WebCrypto の手順：`publicKey` を P-384 の SPKI で取り込み、`signature`（r‖s）を `hash` の字の UTF-8 で確かめる。
const REPLAYWEB_CHECK: &str = r#"
const fs = require('fs');
const sd = JSON.parse(fs.readFileSync(process.argv[1], 'utf8')).signedData;
(async () => {
  const key = await crypto.subtle.importKey('spki', Buffer.from(sd.publicKey, 'base64'), { name: 'ECDSA', namedCurve: 'P-384' }, true, ['verify']);
  const ok = await crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, key, Buffer.from(sd.signature, 'base64'), new TextEncoder().encode(sd.hash));
  console.log(ok ? 'verified' : 'invalid');
  process.exit(ok ? 0 : 1);
})().catch((e) => { console.log('error ' + e.message); process.exit(2); });
"#;

/// 試験の一般の道具の Python（試験の設計書 04 の E-10。環境変数 `NRSD_TOOLS_PYTHON`、無ければ `python3`）。
fn tools_python() -> String {
    std::env::var("NRSD_TOOLS_PYTHON").unwrap_or_else(|_| "python3".to_string())
}

/// 一般の道具を流し、成否と出力（標準出力と標準の誤り）を返す。道具が無ければ赤（飛ばさない。E-10）。
fn run_tool(program: &str, args: &[&std::ffi::OsStr]) -> (bool, String) {
    let out = std::process::Command::new(program)
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("{program}: {e}（試験の設計書 04 の E-10）"));
    (
        out.status.success(),
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
    )
}

/// WACZ の digest を一時のファイルに書く（道具に渡す）。
fn digest_file(wacz: &Path) -> PathBuf {
    let file = tempdir().join("digest.json");
    std::fs::write(
        &file,
        serde_json::to_vec(&read_digest(wacz).unwrap()).unwrap(),
    )
    .unwrap();
    file
}

/// 段1設計 決め52 (a)：ReplayWeb.page と同じ手順（`REPLAYWEB_CHECK`）で WACZ の `signedData` を確かめる。
fn replayweb_check(wacz: &Path) {
    let file = digest_file(wacz);
    let (ok, text) = run_tool(
        "node",
        &["-e".as_ref(), REPLAYWEB_CHECK.as_ref(), file.as_os_str()],
    );
    assert!(ok && text.contains("verified"), "{text}");
}

/// 段1設計 決め52 (b)：py-wacz の確かめ（`--verify-auth` は domain の形だけを確かめるので付けない。WZ2）。
fn py_wacz_validate(wacz: &Path) {
    let (ok, text) = run_tool(
        &tools_python(),
        &[
            "-m".as_ref(),
            "wacz".as_ref(),
            "validate".as_ref(),
            "-f".as_ref(),
            wacz.as_os_str(),
        ],
    );
    assert!(ok && text.contains("Validation succeeded"), "{text}");
}

/// WACZ の `archive/` の項は STORE（WACZ 1.1.1 の「Zip Compression」。core-store の段1設計 決め67）。
fn assert_archive_stored(wacz: &Path) {
    let mut z = zip::ZipArchive::new(std::fs::File::open(wacz).unwrap()).unwrap();
    let mut seen = 0;
    for i in 0..z.len() {
        let f = z.by_index(i).unwrap();
        let name = f.name().unwrap().into_owned();
        if name.starts_with("archive/") {
            seen += 1;
            assert_eq!(f.compression(), zip::CompressionMethod::Stored, "{name}");
        }
    }
    assert!(seen > 0);
}

/// 身元の JWS（flattened）を一般の JWS の道具（PyJWT）で確かめる：compact に組み直して x5c[0] の鍵で検証し、連なりと、
/// 本文の `hash`・`publicKey`・`created` が `signedData` と同じことを見る（段1設計 決め52 (b)）。
const IDENTITY_CHECK: &str = r#"
import base64, json, sys
import jwt
from cryptography import x509
d = json.load(open(sys.argv[1], encoding="utf-8"))
j = d["identitySignature"]["jws"]
token = j["protected"] + "." + j["payload"] + "." + j["signature"]
header = jwt.get_unverified_header(token)
certs = [x509.load_der_x509_certificate(base64.b64decode(c)) for c in header["x5c"]]
certs[0].verify_directly_issued_by(certs[1])
done = jwt.PyJWS().decode_complete(token, certs[0].public_key(), algorithms=["ES256"])
body = json.loads(done["payload"])
sd = d["signedData"]
assert body["schema"] == "nrsd.wacz_identity/1", body
assert (body["hash"], body["publicKey"], body["created"]) == (sd["hash"], sd["publicKey"], sd["created"]), body
print("identity ok")
"#;

fn identity_check(wacz: &Path) {
    let file = digest_file(wacz);
    let (ok, text) = run_tool(
        &tools_python(),
        &["-c".as_ref(), IDENTITY_CHECK.as_ref(), file.as_os_str()],
    );
    assert!(ok && text.contains("identity ok"), "{text}");
}

/// 証拠の束（ZIP の頂のフォルダーが bag）を bagit-python で確かめる（第13章 5.1 の「BagIt の bag を bagit の道具で」）。
const BAGIT_CHECK: &str = r#"
import os, sys, tempfile, zipfile
import bagit
d = tempfile.mkdtemp()
zipfile.ZipFile(sys.argv[1]).extractall(d)
bagit.Bag(os.path.join(d, os.listdir(d)[0])).validate()
print("bag valid")
"#;

fn bagit_validate(zip: &Path) {
    let (ok, text) = run_tool(
        &tools_python(),
        &["-c".as_ref(), BAGIT_CHECK.as_ref(), zip.as_os_str()],
    );
    assert!(ok && text.contains("bag valid"), "{text}");
}

/// WARC の各記録の digest を warcio（pywb の WARC の部品）の `check` で確かめる（第13章 5.1 の「WARC を一般の道具で」）。
fn warcio_check(warc: &Path) {
    let (ok, text) = run_tool(
        &tools_python(),
        &[
            "-c".as_ref(),
            "import sys\nfrom warcio.cli import main\nmain(sys.argv[1:])\n".as_ref(),
            "check".as_ref(),
            "-v".as_ref(),
            warc.as_os_str(),
        ],
    );
    assert!(
        ok && text.contains("digest pass") && !text.contains("fail"),
        "{text}"
    );
}

/// 段1設計 決め52（第6章 2.2.1。第13章 5.1 の「WACZ Signing の形の記録を ReplayWeb.page で検証できること」）：取り込みで
/// 付け直した WACZ の `signedData` を、ReplayWeb.page と同じ手順で確かめる。
#[test]
fn wacz_signature_verifies_like_replayweb() {
    let root = tempdir();
    let id = identity_in(&root);
    let tsx = Timestamps::new(
        id.paths.clone(),
        Arc::new(Clock::open_for_test(&root.join("ts-clock"))),
        Arc::new(core_store::schema::Schema::new()),
    );
    let rs = id.store.signer();
    let signer = WaczSigner {
        record_signer: rs.as_ref(),
        http: None,
        tsa_set: &[],
        timestamps: &tsx,
        software: "c2pa4cosplayer/0.1.0".into(),
    };
    let ext = fake_extension_wacz(&root, "nrsd-capture/1.0 (Firefox/130)", false);
    let imp = wacz::import(&ext, &root.join("evidence"), "0.1.0", &signer).unwrap();
    replayweb_check(&imp.path);
    identity_check(&imp.path);
}

#[test]
fn compat_table_rows_and_check() {
    let rows = compat_rows(COMPAT_YAML);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].software, "nrsd-capture");
    assert_eq!(rows[0].wacz_version, "1.1.1");
    assert!(check_compat("nrsd-capture/1.2.3", "1.1.1", "0.1.0", &rows).is_ok());
    assert_eq!(
        check_compat("nrsd-capture/2.0", "1.1.1", "0.1.0", &rows)
            .unwrap_err()
            .number_text(),
        "CAS-003"
    );
    assert_eq!(
        check_compat("nrsd-capture/1.0", "1.2.0", "0.1.0", &rows)
            .unwrap_err()
            .number_text(),
        "CAS-003"
    );
    assert_eq!(
        check_compat("other/1.0", "1.1.1", "0.1.0", &rows)
            .unwrap_err()
            .number_text(),
        "CAS-004"
    );
    assert_eq!(
        check_compat("nrsd-capture/1.0", "1.1.1", "0.0.9", &rows)
            .unwrap_err()
            .number_text(),
        "CAS-003"
    );
}

// ---------------------------------------------------------------------------
// 取得の結果と画面の画像の日時（第6章 3.3・2.2.2）

fn resp(status: u16, path: &str, hops: usize) -> Response {
    let url = Url::parse(&format!("https://site.test{path}")).unwrap();
    Response {
        status,
        body: vec![],
        headers: vec![],
        final_url: url.clone(),
        ip: None,
        tls_subject: None,
        tls_issuer: None,
        exchanges: (0..hops)
            .map(|_| RawExchange {
                request_head: vec![],
                response_head: vec![],
                url: url.clone(),
            })
            .collect(),
    }
}

#[test]
fn capture_classifies_outcomes_and_reads_screenshot_date() {
    assert_eq!(classify(&resp(200, "/p", 1), false), FetchOutcome::Ok);
    assert_eq!(classify(&resp(404, "/p", 1), false), FetchOutcome::Gone);
    assert_eq!(classify(&resp(410, "/p", 1), false), FetchOutcome::Gone);
    assert_eq!(
        classify(&resp(200, "/accounts/login", 2), false),
        FetchOutcome::LoginRedirect
    );
    assert_eq!(
        classify(&resp(200, "/accounts/login", 1), false),
        FetchOutcome::Ok
    );
    assert_eq!(
        classify(&resp(403, "/p", 1), false),
        FetchOutcome::LoginRedirect
    );
    assert_eq!(classify(&resp(200, "/p", 1), true), FetchOutcome::TooLarge);
    assert_eq!(
        classify(&resp(503, "/p", 1), false),
        FetchOutcome::Unreachable
    );
    let root = tempdir();
    let png = write_png(&root, "shot.png");
    let (at, src) = Capture::screenshot_date(&png);
    assert_eq!(src, DateSource::FileMtime);
    assert!(at.is_some());
    assert_eq!(
        exif_to_rfc3339("2026:10:03 12:34:56"),
        Some("2026-10-03T12:34:56Z".into())
    );
    assert_eq!(exif_to_rfc3339("bad"), None);
}

// ---------------------------------------------------------------------------
// 誰が、どこで（第6章 5）

#[test]
fn whois_bootstrap_prefixes_vcards_and_icp() {
    let v4 = json!({"services": [[["127.0.0.0/8"], ["https://a.test/"]], [["127.0.0.0/16", "10.0.0.0/8"], ["https://b.test/"]]]});
    assert_eq!(
        rdap_base_for_ip(&v4, "127.0.0.1".parse().unwrap()),
        Some("https://b.test/".into())
    );
    assert_eq!(
        rdap_base_for_ip(&v4, "127.1.0.1".parse().unwrap()),
        Some("https://a.test/".into())
    );
    assert_eq!(rdap_base_for_ip(&v4, "192.0.2.1".parse().unwrap()), None);
    let v6 = json!({"services": [[["2001:db8::/32"], ["https://six.test/"]]]});
    assert_eq!(
        rdap_base_for_ip(&v6, "2001:db8::1".parse().unwrap()),
        Some("https://six.test/".into())
    );
    let dns = json!({"services": [[["com", "net"], ["https://verisign.test/"]]]});
    assert_eq!(
        rdap_base_for_domain(&dns, "www.example.COM"),
        Some("https://verisign.test/".into())
    );
    assert_eq!(rdap_base_for_domain(&dns, "example.jp"), None);
    assert_eq!(
        find_icp(&html_page("x")),
        Some("沪ICP备12345678号-2".into())
    );
    assert_eq!(find_icp(b"<html>no</html>"), None);
}

#[test]
fn whois_lookup_records_rdap_ip_and_domain_in_warc() {
    let base = serve_site();
    let refs = refs_for(&base, None);
    let http = http();
    let root = tempdir();
    let mut sink = WarcFile::begin(
        &root.join("w.warc.gz"),
        "w.warc.gz",
        "t/0",
        "2026-10-03T00:00:00Z",
    )
    .unwrap();
    let w = Whois {
        http: Some(&http),
        dns: None,
        app_version: "0.1.0".into(),
    };
    let r = w.lookup(
        &Url::parse(&format!("{base}/post")).unwrap(),
        &refs.rdap,
        Some(&html_page(&base)),
        &mut sink,
    );
    assert_eq!(r.host, "127.0.0.1");
    assert_eq!(r.ip_rdap.len(), 1);
    assert_eq!(r.ip_rdap[0].abuse_email, vec!["abuse@loop.test"]);
    assert_eq!(r.ip_rdap[0].org.as_deref(), Some("Loop Org"));
    assert_eq!(r.ip_rdap[0].country.as_deref(), Some("JP"));
    assert_eq!(r.ip_rdap[0].asn, vec![64512]);
    assert!(r.domain_rdap.is_none());
    assert_eq!(r.icp.as_deref(), Some("沪ICP备12345678号-2"));
    let d = w.lookup(
        &Url::parse("http://example.test/x").unwrap(),
        &refs.rdap,
        None,
        &mut sink,
    );
    assert!(d.failures.iter().any(|f| f.starts_with("dns NET-009")));
    let dom = d.domain_rdap.unwrap();
    assert_eq!(dom.registrar.as_deref(), Some("Reg Inc"));
    assert_eq!(dom.abuse_email, vec!["abuse@reg.test"]);
    assert_eq!(dom.registered.as_deref(), Some("2020-01-01T00:00:00Z"));
    assert!(dom
        .registrar_rdap_url
        .as_deref()
        .unwrap()
        .ends_with("/rdap/registrar"));
    let (p, _, _) = sink.finish().unwrap();
    let recs = list_records(&p).unwrap();
    let uris: Vec<&str> = recs
        .iter()
        .filter(|(t, _)| t == "response")
        .map(|(_, u)| u.as_str())
        .collect();
    assert_eq!(uris.len(), 3);
    assert!(uris[0].ends_with("/rdap/ip/127.0.0.1"));
    assert!(uris[1].ends_with("/rdap/domain/example.test"));
    assert!(uris[2].ends_with("/rdap/registrar"));
}

// ---------------------------------------------------------------------------
// 照合と抵触（第6章 4.1・4.2）

#[test]
fn matcher_levels_watermark_pdq_iscc_and_other_owner() {
    let root = tempdir();
    // PDQ の段を見るので、画質の点が下限以上の画像（第3章 6。段1設計 決め30）
    let a = root.join("a.jpg");
    let a_bytes = Encoder::encode(
        &textured(96, 72),
        Format::Jpeg,
        &EncodeSettings::for_social(),
        None,
    )
    .unwrap();
    std::fs::write(&a, a_bytes).unwrap();
    let b = write_jpeg(&root, "b.jpg", 64, 48, 9);
    let img = core_image::Decoder::decode(&a).unwrap();
    let a_pdq = core_hash::pdq::Pdq::hash(&img.to_pixels8()).unwrap();
    assert!(
        a_pdq.quality >= crate::matcher::PDQ_QUALITY_MIN,
        "{}",
        a_pdq.quality
    );
    let pdq = a_pdq.to_hex();
    let iscc =
        core_hash::iscc::Iscc::compute(&img.to_pixels8(), &std::fs::read(&a).unwrap()).unwrap();
    let id1 = WorkId::random();
    let id2 = WorkId::random();
    let works = vec![
        sample_work(id1, &a, &pdq, &iscc.content),
        sample_work(id2, &b, &"f".repeat(64), "ISCC:OTHER"),
    ];
    let wm = FakeWm(Mutex::new(None));
    let m = Matcher::match_image(&a, &works, Some(&wm)).unwrap();
    assert_eq!(m.level, MatchLevel::PdqNear);
    assert_eq!(m.work_refs.len(), 1);
    assert_eq!(m.work_refs[0].pdq_distance, Some(0));
    // 一致の行に書き出しの型（第6章 4.1 の「受け渡し用」の表示。段1設計 決め43 (e)）
    assert_eq!(m.work_refs[0].stream, Some(Stream::Sns));
    assert_eq!(m.groups.len(), 1);
    *wm.0.lock().unwrap() = Some(id1);
    let m = Matcher::match_image(&a, &works, Some(&wm)).unwrap();
    assert_eq!(m.level, MatchLevel::Watermark);
    assert_eq!(m.watermark_id.as_deref(), Some(id1.display().as_str()));
    *wm.0.lock().unwrap() = Some(WorkId::random());
    let m = Matcher::match_image(&b, &works, Some(&wm)).unwrap();
    assert_eq!(m.level, MatchLevel::OtherOwner);
    let m = Matcher::match_image(&b, &works, None).unwrap();
    assert_eq!(m.level, MatchLevel::Unconfirmed);
    // ISCC だけ一致
    let works2 = vec![sample_work(id1, &a, &"f".repeat(64), &iscc.content)];
    let m = Matcher::match_image(&a, &works2, None).unwrap();
    assert_eq!(m.level, MatchLevel::Iscc);
}

/// 段1設計 決め43 (f)：重複の行（同じ識別番号の2行目。第3章 9）に一致しても、一致の行は識別番号ごとに1つ
/// （同じ識別番号が2つ並ぶと、画面の鍵付きの並びが鍵の重なりで止まる）。
#[test]
fn duplicate_rows_give_one_ref() {
    let root = tempdir();
    let a = root.join("a.jpg");
    let a_bytes = Encoder::encode(
        &textured(96, 72),
        Format::Jpeg,
        &EncodeSettings::for_social(),
        None,
    )
    .unwrap();
    std::fs::write(&a, a_bytes).unwrap();
    let img = core_image::Decoder::decode(&a).unwrap();
    let pdq = core_hash::pdq::Pdq::hash(&img.to_pixels8())
        .unwrap()
        .to_hex();
    let id = WorkId::random();
    let first = sample_work(id, &a, &pdq, "ISCC:X");
    let mut dup = sample_work(id, &a, &pdq, "ISCC:X");
    dup.data.duplicate_of = Some(id.display());
    dup.seq = first.seq + 1;
    let works = vec![first, dup];
    let m = Matcher::match_image(&a, &works, None).unwrap();
    assert_eq!(m.work_refs.len(), 1, "{:?}", m.work_refs);
    assert_eq!(m.groups[0].work_ids.len(), 1);
}

/// 縁の多い画像（PDQ の画質の点が高い）。
fn textured(w: u32, h: u32) -> Image {
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            let v = (((x / 4 + y / 4) % 2) * 200 + (x * 7 + y * 3) % 50) as u8;
            rgb.extend_from_slice(&[v, v.wrapping_add(30), 255 - v]);
        }
    }
    Image::new_rgb8(w, h, rgb)
}

/// 段1設計 決め30（CC6）：第3章 6 の画質の点が50未満の画像は PDQ で照合しない。一色の転載の画像（点0）は、同じ PDQ の
/// 作品があっても PDQ で一致させない（前は「ほぼ一致」になった）。点の記録が50未満の作品も PDQ の比べから外し、
/// 点の記録が無い作品は外さない（core-hash の K5）。
#[test]
fn low_quality_pdq_is_not_used_for_matching() {
    let root = tempdir();
    let png = |img: &Image, name: &str| {
        let p = root.join(name);
        let b = Encoder::encode(
            img,
            Format::Png,
            &EncodeSettings::for_delivery(Format::Png),
            None,
        )
        .unwrap();
        std::fs::write(&p, b).unwrap();
        p
    };
    let flat = Image::new_rgb8(64, 64, vec![128u8; 64 * 64 * 3]);
    let fp = png(&flat, "flat.png");
    let fq = core_hash::pdq::Pdq::hash(&flat.to_pixels8()).unwrap();
    assert!(fq.quality < 50, "{}", fq.quality);
    let w = sample_work(WorkId::from_bits(9), &fp, &fq.to_hex(), "");
    let m = Matcher::match_image(&fp, std::slice::from_ref(&w), None).unwrap();
    assert_eq!(m.level, MatchLevel::Unconfirmed);
    assert!(m.pdq_unusable);
    // 手がかりも同じ決まり（決め37）：確かめた画像の点が低いので距離を出さない
    let c = Matcher::clues(&fp, &[w], None, None, &[]).unwrap();
    assert!(c.pdq_unusable);
    assert_eq!(c.pdq_distance, None);
    // 作品の側
    let tex = textured(96, 96);
    let tp = png(&tex, "tex.png");
    let tq = core_hash::pdq::Pdq::hash(&tex.to_pixels8()).unwrap();
    assert!(tq.quality >= 50, "{}", tq.quality);
    let mut low = sample_work(WorkId::from_bits(10), &tp, &tq.to_hex(), "");
    low.data.output.pdq_quality = Some(10);
    assert_eq!(
        Matcher::match_image(&tp, &[low], None).unwrap().level,
        MatchLevel::Unconfirmed
    );
    let unknown = sample_work(WorkId::from_bits(11), &tp, &tq.to_hex(), "");
    let m = Matcher::match_image(&tp, &[unknown], None).unwrap();
    assert_eq!(m.level, MatchLevel::PdqNear);
    assert!(!m.pdq_unusable);
}

/// 段1設計 決め31（CC7）：ISCC の部品の誤りで照合を止めない（台帳 IMG-002 の扱い：その画像の ISCC は無しとして続ける）。
#[test]
fn iscc_failure_does_not_stop_matching() {
    let bad = Pixels8 {
        width: 0,
        height: 0,
        rgb: vec![],
    };
    assert!(crate::matcher::repost_iscc(&bad, b"bytes").is_none());
}

#[test]
fn violations_follow_chapter5_rules() {
    let root = tempdir();
    let a = write_jpeg(&root, "a.jpg", 64, 48, 1);
    let w = sample_work(WorkId::random(), &a, &"0".repeat(64), "x");
    let paid = UserNotes {
        commercial: vec![CommercialKind::PaidDistribution],
        ..Default::default()
    };
    let v = Matcher::violations(&w, &paid, true, true, false, Some(true)).unwrap();
    assert_eq!(
        v,
        vec![
            Violation::OutOfScopePublication { a1_check: true },
            Violation::CommercialUse,
            Violation::RemovedProvenance
        ]
    );
    let v =
        Matcher::violations(&w, &UserNotes::default(), false, true, false, Some(false)).unwrap();
    assert!(v.is_empty());
    assert!(Matcher::c2pa_missing(&a));
    assert!(!Matcher::pixels_identical(&a, &w));
}

/// 出力の場所を足す訂正の行（app-client の訂正版の口が出力のフォルダーの外に訂正版を作った時と同じ形。第3章 7.2）。
fn location_correction(dir: &Path) -> core_sign::model::Correction {
    core_sign::model::Correction {
        action: "edited".into(),
        when: "2026-12-11T00:00:00Z".into(),
        software_agent: "test".into(),
        changed: vec![core_sign::model::Changed {
            field: core_sign::works::LOCATIONS_FIELD.into(),
            before: serde_json::json!(null),
            after: serde_json::json!([dir.to_string_lossy()]),
        }],
    }
}

/// 段1設計 決め44：出力の場所は訂正の後で読む。書き出しの時の場所が無く、訂正の行で足した場所に出力がある作品で、
/// 同じ画素の転載は画素まで同じと分かる（照合データの除去の候補の材料）。
#[test]
fn pixels_identical_follows_corrected_location() {
    let root = tempdir();
    let a = write_jpeg(&root, "a.jpg", 64, 48, 1);
    let moved = root.join("moved");
    std::fs::create_dir_all(&moved).unwrap();
    std::fs::copy(&a, moved.join("a.jpg")).unwrap();
    let mut w = sample_work(WorkId::random(), &a, &"0".repeat(64), "x");
    w.data.output.locations = vec![root.join("gone").to_string_lossy().into_owned()];
    w.corrections.push(location_correction(&moved));
    assert!(Matcher::pixels_identical(&a, &w));
}

/// 段1設計 決め44：証拠の束の同封文書の写しは、訂正の行で足した出力の場所からも写す（出力のフォルダーを移して、そこに
/// 訂正版を作った作品）。
#[test]
fn bundle_copies_enclosure_from_corrected_location() {
    init_messages();
    let root = tempdir();
    let id = identity_in(&root);
    let env = env_in(&id, None, Some(Arc::new(FakeWm(Mutex::new(None)))));
    let img = root.join("repost.png");
    let bytes = Encoder::encode(
        &textured(96, 72),
        Format::Png,
        &EncodeSettings::for_delivery(Format::Png),
        None,
    )
    .unwrap();
    std::fs::write(&img, bytes).unwrap();
    let pdq = core_hash::pdq::Pdq::hash(&core_image::Decoder::decode(&img).unwrap().to_pixels8())
        .unwrap()
        .to_hex();
    let moved = root.join("moved");
    std::fs::create_dir_all(&moved).unwrap();
    let name = "00_RIGHTS_ja.txt";
    std::fs::write(moved.join(name), b"rights").unwrap();
    let sha = core_common::hash::hex(&core_common::hash::sha256(b"rights"));
    let mut w = sample_work(WorkId::from_bits(31), &img, &pdq, "");
    w.data.output.locations = vec![root.join("gone").to_string_lossy().into_owned()];
    w.data.rights.enclosure_hashes = Some(vec![(name.to_string(), sha)]);
    w.corrections.push(location_correction(&moved));
    let works = vec![w];
    let refs = refs_for("http://127.0.0.1:1", None);
    let r = Registrar::new(&env)
        .register(
            &input("http://127.0.0.1:1/p", Some(img.clone()), None, true),
            &refs,
            &works,
        )
        .unwrap();
    assert_eq!(r.case.work_refs.len(), 1);
    let mut fonts = core_render::Fonts::new();
    fonts.load_bundled(&assets()).unwrap();
    let bundle = Bundle {
        env: &env,
        fonts: &fonts,
    };
    let zip = bundle
        .export_bundle(
            &r.case.case_id,
            &root.join("out"),
            &BTreeMap::new(),
            &works,
            None,
        )
        .unwrap();
    let entries = zip_read(
        &zip,
        ZipLimits {
            max_entries: 10_000,
            max_total_bytes: 1 << 30,
        },
    )
    .unwrap();
    let bag = zip.file_stem().unwrap().to_str().unwrap().to_string();
    let want = format!("{bag}/data/enclosure/{name}");
    assert!(
        entries.iter().any(|e| e.path == want),
        "{:?}",
        entries.iter().map(|e| &e.path).collect::<Vec<_>>()
    );
    // 決め56（(70)）：作品に一致した事件の報告書は、一致の度合い（①・③）と抵触の候補（⑤）を文言で書き、Rust の名を
    // 書かない
    let report = String::from_utf8(
        entries
            .iter()
            .find(|e| e.path == format!("{bag}/data/report.txt"))
            .unwrap()
            .bytes
            .clone(),
    )
    .unwrap();
    for word in [
        "Watermark",
        "PdqNear",
        "PdqSimilar",
        "Iscc",
        "OtherOwner",
        "Unconfirmed",
        "OutOfScopePublication",
        "CommercialUse",
        "RemovedProvenance",
        "a1_check",
    ] {
        assert!(!report.contains(word), "{word}: {report}");
    }
    let level = serde_json::to_value(r.case.work_refs[0].level).unwrap();
    let level = core_common::text::text(
        &format!("match_level.{}", level.as_str().unwrap()),
        &BTreeMap::new(),
        env.lang,
    );
    assert!(report.contains(&level), "{level}");
    assert!(!r.case.violations.is_empty(), "抵触の候補のある入力");
    for v in &r.case.violations {
        let w = crate::bundle::violation_text(env.lang, v);
        assert!(report.contains(&w), "{w}: {report}");
    }
}

// ---------------------------------------------------------------------------
// 登録（第6章 2.1 の段6、3.2、第1章 7.8）

/// 段1設計 決め43 (e)：事件の見え方の束ねは、一致の行を原本の SHA-256 で束ねた物（記録には書かず、読む時に作る）。
#[test]
fn case_view_groups_refs() {
    let root = tempdir();
    let id = identity_in(&root);
    let env = env_in(&id, None, Some(Arc::new(FakeWm(Mutex::new(None)))));
    let img = root.join("repost.png");
    let bytes = Encoder::encode(
        &textured(96, 72),
        Format::Png,
        &EncodeSettings::for_delivery(Format::Png),
        None,
    )
    .unwrap();
    std::fs::write(&img, bytes).unwrap();
    let pdq = core_hash::pdq::Pdq::hash(&core_image::Decoder::decode(&img).unwrap().to_pixels8())
        .unwrap()
        .to_hex();
    // 同じ原本（同じファイル）の作品2つと、別の原本の作品1つ。どれも同じ PDQ で一致する
    let other = write_jpeg(&root, "other.jpg", 64, 48, 2);
    let works = vec![
        sample_work(WorkId::from_bits(21), &img, &pdq, ""),
        sample_work(WorkId::from_bits(22), &img, &pdq, ""),
        sample_work(WorkId::from_bits(23), &other, &pdq, ""),
    ];
    let refs = refs_for("http://127.0.0.1:1", None);
    let r = Registrar::new(&env)
        .register(
            &input("http://127.0.0.1:1/p", Some(img.clone()), None, true),
            &refs,
            &works,
        )
        .unwrap();
    assert_eq!(r.case.work_refs.len(), 3);
    let v = Cases::new(&env).case(&r.case.case_id).unwrap();
    let mut sizes: Vec<usize> = v.groups.iter().map(|g| g.work_ids.len()).collect();
    sizes.sort();
    assert_eq!(sizes, vec![1, 2]);
}

#[test]
fn register_offline_then_attach_pending_timestamp() {
    let root = tempdir();
    let id = identity_in(&root);
    let env = env_in(&id, None, Some(Arc::new(FakeWm(Mutex::new(None)))));
    let img = write_jpeg(&root, "repost.jpg", 64, 48, 1);
    let shot = write_png(&root, "shot.png");
    let refs = refs_for("http://127.0.0.1:1", None);
    let reg = Registrar::new(&env);
    let r = reg
        .register(
            &input(
                "http://127.0.0.1:1/post?utm_source=x",
                Some(img),
                Some(shot),
                true,
            ),
            &refs,
            &[],
        )
        .unwrap();
    assert!(r.timestamp_pending);
    assert_eq!(r.case.fetch_outcome, FetchOutcome::Unreachable);
    assert_eq!(r.case.platform.as_deref(), Some("loop"));
    let kinds: Vec<EvidenceKind> = r.case.evidence.iter().map(|e| e.kind).collect();
    assert_eq!(
        kinds,
        vec![
            EvidenceKind::Image,
            EvidenceKind::Screenshot,
            EvidenceKind::Wacz
        ]
    );
    assert_eq!(r.case.evidence[1].date_source, Some(DateSource::FileMtime));
    assert_eq!(r.case.match_level, MatchLevel::Unconfirmed);
    assert_eq!(r.case.collection.collector_handle, "あや");
    assert_eq!(r.case.collection.evidence_hashes.len(), 3);
    assert!(env.case_dir(&r.case.case_id).join("case.jsonl").is_file());
    assert!(env.case_dir(&r.case.case_id).join("case.sig").is_file());
    assert!(!env
        .paths
        .state_dir()
        .join(format!("case-{}.json", r.case.case_id))
        .exists());
    for e in &r.case.evidence {
        assert!(env
            .case_dir(&r.case.case_id)
            .join("evidence")
            .join(e.file_name())
            .is_file());
    }
    let cases = Cases::new(&env);
    let v = cases.case(&r.case.case_id).unwrap();
    assert!(v.timestamp_pending);
    assert_eq!(v.status.len(), 1);
    assert_eq!(v.status[0].row.kind, StatusKind::Registered);
    assert_eq!(
        v.status[0].row.evidence_hashes_sha256.as_deref(),
        Some(r.case.collection.evidence_hashes_sha256.as_str())
    );
    let pending = cases.pending_timestamps();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].kind, "case");
    // 後付け（第3章 4、第6章 3.2）
    let tsa = fake_tsa();
    let http = http();
    let set = vec![tsa.credential(1)];
    let report = env
        .timestamps
        .attach_pending_timestamps(&http, &pending, &set, |t, resps| {
            cases.attach_timestamps(t, resps)
        });
    assert_eq!(report.attached, vec![r.case.case_id.clone()]);
    let v = cases.case(&r.case.case_id).unwrap();
    assert!(!v.timestamp_pending);
    let ts = v
        .status
        .iter()
        .find(|s| s.row.kind == StatusKind::Timestamped)
        .unwrap();
    assert_eq!(ts.row.timestamps.len(), 1);
    // 状況の行の推定の時刻は行の `clock` の推定（段1設計 決め50。第1章 10.7）
    for s in &v.status {
        assert_eq!(
            s.estimated_at,
            s.clock.estimated_at().map(crate::rfc3339),
            "{:?}",
            s.clock
        );
    }
    // ずれの有る行で推定の時刻が出ることは、時計が1つのアプリの試験（app-client の seq_05）で見る（この試験の環境は
    // 連鎖と時刻証明が別々の時計で、連鎖の行はずれを学ばない）
    assert!(cases.pending_timestamps().is_empty());
    // 一覧
    let list = cases.list(false);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].host, "127.0.0.1");
    assert_eq!(list[0].count, 1);
    assert!(list[0].priority);
    assert!(list[0].unconfirmed);
    // 同じドメインの件数（段1）
    let h = reg
        .normalize_and_hint("http://127.0.0.1:1/post?utm_source=y&id=2", &refs)
        .unwrap();
    assert_eq!(h.same_domain, 1);
    assert_eq!(h.same_url, 0);
    assert!(h.ip_visible);
    assert_eq!(reg.search_urls().len(), 2);
}

/// 段1設計 決め51（(40)。第13章 5.1 の「連鎖の先端の時刻証明を一般の道具で」、第6章 3.4）：証拠の束の手順書（bundle.rs の
/// `VERIFY_LINES` の「2. 時刻証明」）のとおり、状況の行の `response_b64` を戻した `response.tsr`、`evidence_hashes_sha256` の
/// 値の `data.txt`、TSA の根の PEM で、一般の道具（OpenSSL の `ts`）が時刻証明を確かめられる。
#[test]
fn verify_text_timestamp_steps_pass_openssl() {
    use base64::Engine;
    let root = tempdir();
    let id = identity_in(&root);
    let env = env_in(&id, None, Some(Arc::new(FakeWm(Mutex::new(None)))));
    let img = write_jpeg(&root, "repost.jpg", 64, 48, 1);
    let shot = write_png(&root, "shot.png");
    let refs = refs_for("http://127.0.0.1:1", None);
    let r = Registrar::new(&env)
        .register(
            &input("http://127.0.0.1:1/post", Some(img), Some(shot), true),
            &refs,
            &[],
        )
        .unwrap();
    let cases = Cases::new(&env);
    let pending = cases.pending_timestamps();
    let tsa = fake_tsa();
    let report = env.timestamps.attach_pending_timestamps(
        &http(),
        &pending,
        &[tsa.credential(1)],
        |t, resps| cases.attach_timestamps(t, resps),
    );
    assert_eq!(report.attached, vec![r.case.case_id.clone()]);
    let v = cases.case(&r.case.case_id).unwrap();
    let row = &v
        .status
        .iter()
        .find(|s| s.row.kind == StatusKind::Timestamped)
        .unwrap()
        .row;
    let dir = root.join("verify");
    std::fs::create_dir_all(&dir).unwrap();
    // 手順書の ts_decode と ts_data：response.tsr と data.txt（改行を付けない）
    let tsr = base64::engine::general_purpose::STANDARD
        .decode(&row.timestamps[0].response_b64)
        .unwrap();
    std::fs::write(dir.join("response.tsr"), &tsr).unwrap();
    std::fs::write(
        dir.join("data.txt"),
        row.evidence_hashes_sha256.as_deref().unwrap(),
    )
    .unwrap();
    std::fs::write(dir.join("root.pem"), &tsa.root_pem).unwrap();
    let run = |args: &[&str]| -> String {
        let out = std::process::Command::new("openssl")
            .args(args)
            .current_dir(&dir)
            .output()
            .expect("openssl が要る（第13章 5.1。CI の ubuntu とこの機械にある）");
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    };
    let verify = run(&[
        "ts",
        "-verify",
        "-data",
        "data.txt",
        "-in",
        "response.tsr",
        "-CAfile",
        "root.pem",
    ]);
    assert!(verify.contains("Verification: OK"), "{verify}");
    let reply = run(&["ts", "-reply", "-in", "response.tsr", "-text"]);
    assert!(reply.contains("Time stamp:"), "{reply}");
    // 改行を付けた data.txt は刻印が合わない（手順書の ts_data は「改行を付けずに」と書く）
    std::fs::write(
        dir.join("data.txt"),
        format!("{}\n", row.evidence_hashes_sha256.as_deref().unwrap()),
    )
    .unwrap();
    let with_newline = run(&[
        "ts",
        "-verify",
        "-data",
        "data.txt",
        "-in",
        "response.tsr",
        "-CAfile",
        "root.pem",
    ]);
    assert!(
        with_newline.contains("Verification: FAILED"),
        "{with_newline}"
    );
    // 手順書の文言が改行の扱いを言う（3言語）
    init_messages();
    let text = crate::bundle::verify_text();
    assert!(text.contains("printf"), "{text}");
}

#[test]
fn register_with_page_capture_whois_and_wacz_timestamp() {
    let base = serve_site();
    let tsa = fake_tsa();
    let root = tempdir();
    let id = identity_in(&root);
    let env = env_in(&id, Some(http()), None);
    let refs = refs_for(&base, Some(&tsa));
    // PDQ で一致させるので、画質の点が下限以上の画像（第3章 6。段1設計 決め30）
    let img = root.join("repost.jpg");
    let img_bytes = Encoder::encode(
        &textured(96, 64),
        Format::Jpeg,
        &EncodeSettings::for_social(),
        None,
    )
    .unwrap();
    std::fs::write(&img, img_bytes).unwrap();
    let imgd = core_image::Decoder::decode(&img).unwrap();
    let pdq = core_hash::pdq::Pdq::hash(&imgd.to_pixels8())
        .unwrap()
        .to_hex();
    let w = sample_work(WorkId::random(), &img, &pdq, "x");
    let reg = Registrar::new(&env);
    let r = reg
        .register(
            &input(&format!("{base}/post"), Some(img), None, true),
            &refs,
            std::slice::from_ref(&w),
        )
        .unwrap();
    assert!(!r.timestamp_pending);
    assert_eq!(r.case.fetch_outcome, FetchOutcome::Ok);
    assert_eq!(
        r.case.final_url.as_deref(),
        Some(format!("{base}/post").as_str())
    );
    assert_eq!(r.case.match_level, MatchLevel::PdqNear);
    assert_eq!(r.case.rights_ref.as_ref().unwrap().scope_id, "P2+A1");
    assert!(r.case.violations.contains(&Violation::CommercialUse));
    assert!(r.case.violations.contains(&Violation::RemovedProvenance));
    assert_eq!(r.case.icp.as_deref(), Some("沪ICP备12345678号-2"));
    // 段1設計 決め32：事件の形は whois・抵触・DNS・取得した画像・拡張の欄の中身まで確かめる
    let schema = Schema::new();
    let mut v = serde_json::to_value(&r.case).unwrap();
    schema.validate(crate::SCHEMA_CASE, &v).unwrap();
    let mut broken = v.clone();
    broken["violations"] = json!(["bogus"]);
    assert!(schema.validate(crate::SCHEMA_CASE, &broken).is_err());
    let mut broken = v.clone();
    broken["whois"]["ip_rdap"] = json!([{"ip": "192.0.2.1"}]);
    assert!(schema.validate(crate::SCHEMA_CASE, &broken).is_err());
    v["collection"]["extension"] = json!({"software": "nrsd-capture/1.0.0 (Firefox 140)", "wacz_version": "1.1.1", "browser": "Firefox 140", "page_ts": ["2026-10-03T00:00:00Z"]});
    schema.validate(crate::SCHEMA_CASE, &v).unwrap();
    v["collection"]["extension"] = json!({"wacz_version": "1.1.1"});
    assert!(schema.validate(crate::SCHEMA_CASE, &v).is_err());
    let imgs = &r.case.collection.fetched_images;
    assert_eq!(imgs.len(), 2);
    assert!(imgs[0].url.ends_with("/big.jpg"));
    assert_eq!(imgs[0].width, Some(128));
    let whois = r.case.whois.as_ref().unwrap();
    assert_eq!(whois.ip_rdap[0].abuse_email, vec!["abuse@loop.test"]);
    assert_eq!(r.case.collection.server_ips, vec!["127.0.0.1"]);
    let wacz = r
        .case
        .evidence
        .iter()
        .find(|e| e.kind == EvidenceKind::Wacz)
        .unwrap();
    let path = env
        .case_dir(&r.case.case_id)
        .join("evidence")
        .join(wacz.file_name());
    let entries = zip_read(
        &path,
        ZipLimits {
            max_entries: 100,
            max_total_bytes: 1 << 30,
        },
    )
    .unwrap();
    let names: Vec<&str> = entries.iter().map(|e| e.path.as_str()).collect();
    for n in [
        "archive/capture-1.warc.gz",
        "indexes/index.cdx",
        "pages/pages.jsonl",
        "datapackage.json",
        "datapackage-digest.json",
    ] {
        assert!(names.contains(&n), "{n} in {names:?}");
    }
    let digest = read_digest(&path).unwrap();
    let sd: wacz::SignedData = serde_json::from_value(digest["signedData"].clone()).unwrap();
    verify_signed_data(&sd).unwrap();
    // 段1設計 決め52：身元の JWS と、その署名に付けた時刻証明（偽の TSA）
    wacz::verify_identity(&digest).unwrap();
    let ident: wacz::IdentitySignature =
        serde_json::from_value(digest["identitySignature"].clone()).unwrap();
    assert!(ident
        .timestamp_cert
        .as_deref()
        .unwrap()
        .starts_with("-----BEGIN CERTIFICATE-----"));
    // 一般の道具（第13章 5.1）：ReplayWeb.page と同じ確かめ、py-wacz、身元の JWS を PyJWT、時刻証明を OpenSSL
    replayweb_check(&path);
    py_wacz_validate(&path);
    assert_archive_stored(&path);
    identity_check(&path);
    {
        use base64::Engine as _;
        let dir = tempdir();
        std::fs::write(
            dir.join("response.tsr"),
            base64::engine::general_purpose::STANDARD
                .decode(ident.time_signature.as_deref().unwrap())
                .unwrap(),
        )
        .unwrap();
        std::fs::write(dir.join("data.txt"), &ident.jws.signature).unwrap();
        std::fs::write(dir.join("root.pem"), &tsa.root_pem).unwrap();
        let (_, text) = run_tool(
            "openssl",
            &[
                "ts".as_ref(),
                "-verify".as_ref(),
                "-data".as_ref(),
                dir.join("data.txt").as_os_str(),
                "-in".as_ref(),
                dir.join("response.tsr").as_os_str(),
                "-CAfile".as_ref(),
                dir.join("root.pem").as_os_str(),
            ],
        );
        assert!(text.contains("Verification: OK"), "{text}");
    }
    let warc = entries
        .iter()
        .find(|e| e.path == "archive/capture-1.warc.gz")
        .unwrap();
    let tmp = root.join("x.warc.gz");
    std::fs::write(&tmp, &warc.bytes).unwrap();
    warcio_check(&tmp);
    let recs = list_records(&tmp).unwrap();
    let responses: Vec<&str> = recs
        .iter()
        .filter(|(t, _)| t == "response")
        .map(|(_, u)| u.as_str())
        .collect();
    assert!(responses.iter().any(|u| u.ends_with("/post")));
    assert!(responses.iter().any(|u| u.ends_with("/big.jpg")));
    assert!(responses.iter().any(|u| u.ends_with("/rdap/ip/127.0.0.1")));
    let cdx = entries
        .iter()
        .find(|e| e.path == "indexes/index.cdx")
        .unwrap();
    assert!(String::from_utf8_lossy(&cdx.bytes).lines().count() >= 3);
    let dp: serde_json::Value = serde_json::from_slice(
        &entries
            .iter()
            .find(|e| e.path == "datapackage.json")
            .unwrap()
            .bytes,
    )
    .unwrap();
    assert_eq!(dp["wacz_version"], "1.1.1");
    assert_eq!(dp["profile"], "data-package");
    for res in dp["resources"].as_array().unwrap() {
        let e = entries
            .iter()
            .find(|e| e.path == res["path"].as_str().unwrap())
            .unwrap();
        assert_eq!(
            res["hash"].as_str().unwrap(),
            format!("sha256:{}", hex(&sha256(&e.bytes)))
        );
    }
    // 消えたページ、ログインへの転送
    let r2 = reg
        .register(
            &input(&format!("{base}/gone"), None, None, true),
            &refs,
            &[],
        )
        .unwrap();
    assert_eq!(r2.case.fetch_outcome, FetchOutcome::Gone);
    let r3 = reg
        .register(
            &input(&format!("{base}/private"), None, None, true),
            &refs,
            &[],
        )
        .unwrap();
    assert_eq!(r3.case.fetch_outcome, FetchOutcome::LoginRedirect);
    // 「取らない」
    let r4 = reg
        .register(
            &input(&format!("{base}/post"), None, None, false),
            &refs,
            &[],
        )
        .unwrap();
    assert_eq!(r4.case.fetch_outcome, FetchOutcome::NotFetched);
    assert!(r4.case.page_capture_declined);
    assert!(r4.case.whois.as_ref().unwrap().ip_rdap.len() == 1);
}

#[test]
fn register_resumes_from_recorded_step() {
    let root = tempdir();
    let id = identity_in(&root);
    let env = env_in(&id, None, None);
    let refs = refs_for("http://127.0.0.1:1", None);
    let reg = Registrar::new(&env);
    let img = write_jpeg(&root, "repost.jpg", 64, 48, 1);
    // 途中の印だけ残して落ちた体
    let case_id = core_common::ids::misc::case_id();
    let p = Progress::new(
        &case_id,
        input("http://127.0.0.1:1/post", Some(img), None, false),
        crate::now_rfc3339(),
    );
    std::fs::write(
        env.paths.state_dir().join(format!("case-{case_id}.json")),
        serde_json::to_vec(&p).unwrap(),
    )
    .unwrap();
    assert_eq!(reg.pending_count(), 1);
    let results = reg.resume_pending(&refs, &[]);
    assert_eq!(results.len(), 1);
    let r = results.into_iter().next().unwrap().unwrap();
    assert_eq!(r.case.case_id, case_id);
    assert_eq!(reg.pending_count(), 0);
    assert!(Cases::new(&env).case(&case_id).is_ok());
}

/// 段1設計 決め26・36（CC2・CD1）：段の印は記録の読み口・書き口を通る。形の合わない印は読み口が `.bad` に退け、
/// 再開しない（前は黙って飛ばし、壊れた印が残っていた）。
#[test]
fn progress_goes_through_the_record_gateway() {
    let root = tempdir();
    let id = identity_in(&root);
    let env = env_in(&id, None, None);
    let refs = refs_for("http://127.0.0.1:1", None);
    let bad = env.paths.state_dir().join("case-X.json");
    std::fs::write(&bad, br#"{"schema":"nrsd.case_progress/1"}"#).unwrap();
    assert!(Registrar::new(&env).resume_pending(&refs, &[]).is_empty());
    assert!(!bad.exists());
    assert!(env.paths.state_dir().join("case-X.json.bad").exists());
}

/// 段1設計 決め35（CC11）：「今の状態を確かめる」も証拠の合計の上限を見る（第6章 2.4 の上限の和は再取得を含む）。
/// 超える見込みなら取得せず CAS-002 で、状況の行も WARC も増えない（前は上限を見ずに加えていた）。
#[test]
fn check_now_refuses_over_evidence_limit() {
    let root = tempdir();
    let id = identity_in(&root);
    let env = env_in(&id, None, None);
    let img = write_jpeg(&root, "repost.jpg", 64, 48, 1);
    let refs = refs_for("http://127.0.0.1:1", None);
    let r = Registrar::new(&env)
        .register(
            &input("http://127.0.0.1:1/post", Some(img), None, false),
            &refs,
            &[],
        )
        .unwrap();
    let cid = r.case.case_id.clone();
    let mut small = env_in(&id, None, None);
    small.evidence_limit = Cases::new(&env).evidence_size(&cid) + 1;
    let rows_before = Cases::new(&env).case(&cid).unwrap().status.len();
    let files_before = std::fs::read_dir(env.case_dir(&cid).join("evidence"))
        .unwrap()
        .count();
    let e = Status::new(&small).check_now(&cid, &refs).unwrap_err();
    assert_eq!(
        (e.category, e.number),
        (core_common::error::Category::CAS, 2)
    );
    assert_eq!(
        Cases::new(&env).case(&cid).unwrap().status.len(),
        rows_before
    );
    assert_eq!(
        std::fs::read_dir(env.case_dir(&cid).join("evidence"))
            .unwrap()
            .count(),
        files_before
    );
}

/// CAS-002：証拠の合計が上限を超える。
#[test]
fn register_refuses_over_evidence_limit() {
    let root = tempdir();
    let id = identity_in(&root);
    let mut env = env_in(&id, None, None);
    env.evidence_limit = 1000;
    let refs = refs_for("http://127.0.0.1:1", None);
    let img = write_jpeg(&root, "repost.jpg", 64, 48, 1);
    let e = Registrar::new(&env)
        .register(
            &input("http://127.0.0.1:1/post", Some(img), None, false),
            &refs,
            &[],
        )
        .unwrap_err();
    assert_eq!(e.number_text(), "CAS-002");
    assert!(Cases::new(&env).ids().is_empty());
    assert_eq!(Registrar::new(&env).pending_count(), 0);
    assert!(std::fs::read_dir(env.cases_dir())
        .map(|rd| rd.count() == 0)
        .unwrap_or(true));
}

// ---------------------------------------------------------------------------
// 状況（第6章 6.1・6.2・7）、一覧（8）、証拠の有無、証拠一式（3.4）

/// 第6章 3.2（段1設計 決め60）：有料の事業者を選んで登録した事件は、今の状態の確かめ（6.2）の時刻証明にもその事業者を
/// 使う。その事業者のアカウントの無い端末（同期した別の端末）では無料の事業者だけ。
#[test]
fn check_now_uses_the_case_tsa_choice() {
    let base = serve_site();
    let tsa = fake_tsa();
    let root = tempdir();
    let id = identity_in(&root);
    let env = env_in(&id, Some(http()), None);
    let mut refs = refs_for(&base, Some(&tsa));
    refs.tsa_paid = vec![core_sign::timestamps::TsaCredential {
        id: "paid1".into(),
        ..tsa.credential(2)
    }];
    let mut inp = input(&format!("{base}/post"), None, None, true);
    inp.tsa = TsaChoice::Paid("paid1".into());
    let r = Registrar::new(&env).register(&inp, &refs, &[]).unwrap();
    let cid = r.case.case_id.clone();
    // 記録に選びが残る（読み直しても）
    assert_eq!(
        Cases::new(&env).case(&cid).unwrap().case.tsa,
        TsaChoice::Paid("paid1".into())
    );
    let st = Status::new(&env);
    let row = st.check_now(&cid, &refs).unwrap();
    let ids: Vec<&str> = row.timestamps.iter().map(|t| t.tsa_id.as_str()).collect();
    assert!(ids.contains(&"paid1"), "{ids:?}");
    let mut other = refs_for(&base, Some(&tsa));
    other.tsa_paid.clear();
    let row2 = st.check_now(&cid, &other).unwrap();
    assert!(!row2.timestamps.is_empty());
    assert!(row2.timestamps.iter().all(|t| t.tsa_id != "paid1"));
}

#[test]
fn status_check_now_filing_copy_withdraw_and_bundle() {
    init_messages();
    let base = serve_site();
    let root = tempdir();
    let id = identity_in(&root);
    let env = env_in(&id, Some(http()), None);
    let refs = refs_for(&base, None);
    let reg = Registrar::new(&env);
    let r = reg
        .register(
            &input(&format!("{base}/post"), None, None, true),
            &refs,
            &[],
        )
        .unwrap();
    let cid = r.case.case_id.clone();
    let st = Status::new(&env);
    // 6.2
    let row = st.check_now(&cid, &refs).unwrap();
    let c = row.check.as_ref().unwrap();
    assert_eq!(c.outcome, FetchOutcome::Ok);
    assert!(c.has_images);
    assert!(env
        .case_dir(&cid)
        .join("evidence")
        .join(format!("{}.warc.gz", c.warc_sha256))
        .is_file());
    assert!(row.timestamps.is_empty());
    let cases = Cases::new(&env);
    let pend = cases.pending_timestamps();
    assert_eq!(pend.len(), 2);
    assert!(pend.iter().any(|p| p.kind == "case_check"));
    // 6.1 申立て済み（写しは [REDACTED] 済み）
    let mut filed = StatusRow::new(StatusKind::Filed, crate::now_rfc3339());
    filed.filing = Some(Filing {
        venue: "loop:copyright".into(),
        method: FilingMethod::Form,
        sent_at: crate::now_rfc3339(),
        receipt_no: Some("R-1".into()),
        standing: Standing::Subject,
        copy_sha256: None,
        venue_info: Some(VenueInfo {
            kind: "platform".into(),
            notice: "portrait".into(),
            country: Some("JP".into()),
            jp_article22: false,
        }),
    });
    let saved = st
        .append_status(&cid, filed, Some("Name: [REDACTED]\nURL: x"))
        .unwrap();
    let body: StatusRow = serde_json::from_value(saved.body).unwrap();
    assert_eq!(
        body.filing.unwrap().copy_sha256.as_deref(),
        Some(hex(&sha256(b"Name: [REDACTED]\nURL: x")).as_str())
    );
    let filings: Vec<_> = std::fs::read_dir(env.case_dir(&cid).join("filings"))
        .unwrap()
        .flatten()
        .collect();
    assert_eq!(filings.len(), 1);
    let v = cases.case(&cid).unwrap();
    assert_eq!(v.latest_kind, StatusKind::Filed);
    assert!(v.last_checked.is_some());
    // 決め38（2026-12-10）：窓口の写しと、窓口つきの応答の行が形の確かめを通って読み戻せる
    let mut resp = StatusRow::new(StatusKind::Response, crate::now_rfc3339());
    resp.response = Some(ResponseRec {
        responded_at: crate::now_rfc3339(),
        result: ResponseResult::CounterForwarded,
        memo: None,
        venue: Some("loop:copyright".into()),
    });
    st.append_status(&cid, resp, None).unwrap();
    let v = cases.case(&cid).unwrap();
    let info = v
        .status
        .iter()
        .find_map(|s| s.row.filing.as_ref())
        .and_then(|f| f.venue_info.clone())
        .unwrap();
    assert_eq!(info.notice, "portrait");
    assert_eq!(info.country.as_deref(), Some("JP"));
    assert_eq!(
        v.status
            .iter()
            .find_map(|s| s.row.response.as_ref())
            .and_then(|r| r.venue.as_deref()),
        Some("loop:copyright")
    );
    assert_eq!(v.latest_kind, StatusKind::Response);
    let files = cases.evidence_files(&v);
    assert_eq!(files.len(), 2);
    // 証拠一式（3.4）
    let mut fonts = core_render::Fonts::new();
    fonts.load_bundled(&assets()).unwrap();
    let bundle = Bundle {
        env: &env,
        fonts: &fonts,
    };
    let mut uf = BTreeMap::new();
    uf.insert("name".to_string(), "山田".to_string());
    let zip = bundle
        .export_bundle(&cid, &root.join("out"), &uf, &[], None)
        .unwrap();
    assert!(zip
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .starts_with(&format!("evidence-{cid}-")));
    let entries = zip_read(
        &zip,
        ZipLimits {
            max_entries: 10_000,
            max_total_bytes: 1 << 30,
        },
    )
    .unwrap();
    let bag = zip.file_stem().unwrap().to_str().unwrap().to_string();
    let get = |n: &str| {
        entries
            .iter()
            .find(|e| e.path == format!("{bag}/{n}"))
            .unwrap_or_else(|| panic!("{n}"))
    };
    assert_eq!(
        get("bagit.txt").bytes,
        b"BagIt-Version: 1.0\nTag-File-Character-Encoding: UTF-8\n"
    );
    let manifest = String::from_utf8(get("manifest-sha256.txt").bytes.clone()).unwrap();
    let data_files: Vec<&Entry> = entries
        .iter()
        .filter(|e| e.path.starts_with(&format!("{bag}/data/")))
        .collect();
    assert_eq!(manifest.lines().count(), data_files.len());
    for line in manifest.lines() {
        let (h, p) = line.split_once("  ").unwrap();
        let e = entries
            .iter()
            .find(|e| e.path == format!("{bag}/{p}"))
            .unwrap_or_else(|| panic!("{p}"));
        assert_eq!(h, hex(&sha256(&e.bytes)));
    }
    let info = String::from_utf8(get("bag-info.txt").bytes.clone()).unwrap();
    assert!(info.contains(&format!("External-Identifier: {cid}")));
    assert!(info.contains("Source-Organization: あや"));
    assert!(info.contains(&format!(
        "Payload-Oxum: {}.{}",
        data_files.iter().map(|e| e.bytes.len()).sum::<usize>(),
        data_files.len()
    )));
    // 一般の道具（bagit-python）でも bag として確かめられる（第13章 5.1。段1設計 決め52 の WZ19）
    bagit_validate(&zip);
    assert!(get("data/report.pdf").bytes.starts_with(b"%PDF"));
    let report = String::from_utf8(get("data/report.txt").bytes.clone()).unwrap();
    assert!(report.contains("山田"));
    assert!(report.contains("ERS"));
    // 決め45：種類の値は Rust の名でなく文言（画面と共通の鍵。引けない鍵は鍵の字のまま出るので、引けたことも見る）
    for key in [
        "fetch_outcome.ok",
        "status.registered",
        "status.checked",
        "status.filed",
        "status.response",
        "evidence_provenance.app_fetched",
    ] {
        let w = core_common::text::text(key, &BTreeMap::new(), env.lang);
        assert_ne!(w, key, "鍵が無い");
        assert!(report.contains(&w), "{key}");
    }
    for name in ["AppFetched", "Registered", "Filed", "Response"] {
        assert!(!report.contains(name), "{name}");
    }
    assert!(get("data/verify.txt").bytes.starts_with(b"# "));
    // 段1設計 決め25：報告書と手順書の文は文言のファイルの鍵から（引けない鍵は鍵の字句のまま出るので、残っていないことを見る）
    let verify = String::from_utf8(get("data/verify.txt").bytes.clone()).unwrap();
    assert!(!report.contains("core.case.") && !verify.contains("core.case."));
    assert!(verify.starts_with("# 検証の手順 / 验证步骤 / Verification steps\n"));
    assert!(verify.contains("certutil -hashfile <file> SHA256"));
    let rows: Vec<String> = [Lang::Ja, Lang::ZhHans, Lang::En]
        .into_iter()
        .map(|l| core_common::text::text("core.case.verify.chain_rows", &BTreeMap::new(), l))
        .collect();
    assert!(rows[2].contains("the bytes of the previous line"));
    assert!(verify.contains(&format!("- {}\n", rows.join(" / "))));
    // 決め34：時計のずれは行の時計の記録から。報告書の行と、収集の記録の添え
    let none = BTreeMap::new();
    assert!(report.contains(&core_common::text::text(
        "core.case.report.clock_skew",
        &none,
        Lang::Ja
    )));
    let collection: serde_json::Value =
        serde_json::from_slice(&get("data/collection.json").bytes).unwrap();
    assert!(collection.get("clock_skew").is_some());
    assert!(collection.get("clock_skew_ms").is_none());
    assert!(entries
        .iter()
        .any(|e| e.path == format!("{bag}/data/schemas/nrsd.case.1.json")));
    assert!(entries
        .iter()
        .any(|e| e.path == format!("{bag}/data/case.jsonl")));
    assert!(
        entries
            .iter()
            .filter(|e| e.path.starts_with(&format!("{bag}/data/evidence/")))
            .count()
            == 2
    );
    assert!(entries
        .iter()
        .any(|e| e.path.starts_with(&format!("{bag}/data/filings/"))));
    let tag = String::from_utf8(get("tagmanifest-sha256.txt").bytes.clone()).unwrap();
    assert_eq!(tag.lines().count(), 3);
    // CAS-005：証拠が無い
    let (file, _) = &files[0];
    std::fs::remove_file(env.case_dir(&cid).join("evidence").join(file)).unwrap();
    let missing = cases.verify_evidence_files();
    assert_eq!(missing.len(), 1);
    assert_eq!(missing[0].reason, "CAS-005");
    assert_eq!(missing[0].file, *file);
    // 決め49 (a)：1つの事件の証拠の有無（G-16 の印の材料。ハッシュは見ず有無だけ）
    assert_eq!(cases.missing_evidence(&cid), vec![files[0].1.clone()]);
    // 7 取り下げ → OS のごみ箱（試験は試験の場所の中のごみ箱。段1設計 決め54）、以後の追記は CAS-006、一覧から除く
    let notice = st.withdraw(&cid, WithdrawReason::Mistaken).unwrap();
    assert!(notice.evidence_trashed);
    assert!(!env.case_dir(&cid).join("evidence").exists());
    assert!(root.join("trash").join("evidence").is_dir());
    assert!(
        cases.missing_evidence(&cid).is_empty(),
        "取り下げた事件は証拠の無いのが正常"
    );
    assert_eq!(notice.message_keys.len(), 3);
    let e = st
        .append_status(
            &cid,
            StatusRow::new(StatusKind::Removed, crate::now_rfc3339()),
            None,
        )
        .unwrap_err();
    assert_eq!(e.number_text(), "CAS-006");
    assert_eq!(
        st.withdraw(&cid, WithdrawReason::Other)
            .unwrap_err()
            .number_text(),
        "CAS-006"
    );
    assert!(cases.list(false).is_empty());
    assert_eq!(cases.list(true).len(), 1);
    // 別の端末で取り下げた事件の証拠が同期で届いた後も OS のごみ箱へ（B-338。core-sync の決め26）
    let ev = env.case_dir(&cid).join("evidence");
    std::fs::create_dir_all(&ev).unwrap();
    std::fs::write(ev.join("arrived.bin"), b"synced").unwrap();
    assert_eq!(st.trash_withdrawn_evidence(), vec![cid.clone()]);
    assert!(!ev.exists());
    assert!(root
        .join("trash")
        .join("evidence.1")
        .join("arrived.bin")
        .is_file());
    assert!(st.trash_withdrawn_evidence().is_empty());
    assert!(cases.verify_evidence_files().is_empty());
    assert_eq!(cases.case("C0").unwrap_err().number_text(), "CAS-006");
    // 決め55（(67)）：移せた取り下げは残りが無い。ごみ箱へ移せない時は、片付けは何も返さず、残りの一覧に場所が出る
    assert_eq!(notice.evidence_left, None);
    assert!(st.withdrawn_evidence_left().is_empty());
    std::fs::create_dir_all(&ev).unwrap();
    std::fs::write(ev.join("again.bin"), b"synced").unwrap();
    let mut env = env;
    env.trash = Arc::new(crate::testing::FailTrash);
    let st = Status::new(&env);
    assert!(st.trash_withdrawn_evidence().is_empty());
    assert_eq!(
        st.withdrawn_evidence_left(),
        vec![(cid.clone(), ev.clone())]
    );
    assert!(ev.is_dir());
}

/// 証拠の束は事件の流れを流れの錠の下で写す：書いている途中の行（最後の改行の後ろの断片）は束に入らず、`.sig` と
/// 組で入る（段1設計 決め42。core-store の決め58 で流れは末尾に足す形）。
/// 手順書の「5. ERS」のとおり、`openssl asn1parse` の行から最初の ATS の子（深さ4）を読み、reducedHashtree（`cont [ 2 ]`）の
/// 組の OCTET STRING と timeStamp（深さ4の SEQUENCE）の位置を取り、hashlib で根を求めて timeStamp を tst.der に切り出す。
/// EvidenceRecord（深さ0）→ archiveTimeStampSequence（1）→ 連なり（2）→ ATS（3）→ その子（4）。
const ERS_STEPS: &str = r#"
import hashlib, re, subprocess, sys
path, leaf, out_path = sys.argv[1], bytes.fromhex(sys.argv[2]), sys.argv[3]
data = open(path, "rb").read()
text = subprocess.run(["openssl", "asn1parse", "-inform", "DER", "-in", path], capture_output=True, text=True, check=True).stdout
rows = []
for line in text.splitlines():
    m = re.match(r"\s*(\d+):d=(\d+)\s+hl=(\d+)\s+l=\s*(\d+)\s+(?:prim|cons):\s*(.*)$", line)
    if m:
        rows.append((int(m[1]), int(m[2]), int(m[3]), int(m[4]), m[5].strip()))
groups, in_reduced, ts = [], False, None
for off, d, hl, l, kind in rows:
    if d == 4:
        if kind.startswith("SEQUENCE"):
            ts = (off, hl, l)
            break
        in_reduced = kind.startswith("cont [ 2 ]")
    elif in_reduced and d == 5 and kind.startswith("SEQUENCE"):
        groups.append([])
    elif in_reduced and d == 6 and kind.startswith("OCTET STRING"):
        groups[-1].append(bytes.fromhex(kind.split("[HEX DUMP]:")[1]))
cur = leaf
for g in groups:
    assert cur in g, (cur.hex(), [x.hex() for x in g])
    cur = hashlib.sha256(b"".join(sorted(g))).digest()
off, hl, l = ts
open(out_path, "wb").write(data[off:off + hl + l])
print(cur.hex())
"#;

/// 段1設計 決め53（core-sign の決め61。第13章 5.1 の「連鎖の先端の ERS を一般の道具で」）：連鎖の先端の時刻証明を取ってから
/// 書き出した証拠の束の `ers/<葉>.ers` を、手順書のとおり一般の道具（OpenSSL、Python の標準の部品）で根まで求めて確かめる。
#[test]
fn bundle_ers_steps_pass_openssl() {
    init_messages();
    let base = serve_site();
    let tsa = fake_tsa();
    let root = tempdir();
    let id = identity_in(&root);
    let env = env_in(&id, Some(http()), None);
    let refs = refs_for(&base, None);
    let r = Registrar::new(&env)
        .register(
            &input(&format!("{base}/post"), None, None, true),
            &refs,
            &[],
        )
        .unwrap();
    env.timestamps
        .timestamp_chain_head(&http(), &[tsa.credential(1)])
        .unwrap();
    let mut fonts = core_render::Fonts::new();
    fonts.load_bundled(&assets()).unwrap();
    let bundle = Bundle {
        env: &env,
        fonts: &fonts,
    };
    let zip = bundle
        .export_bundle(
            &r.case.case_id,
            &root.join("out"),
            &BTreeMap::new(),
            &[],
            None,
        )
        .unwrap();
    let entries = zip_read(
        &zip,
        ZipLimits {
            max_entries: 10_000,
            max_total_bytes: 1 << 30,
        },
    )
    .unwrap();
    let ers: Vec<&Entry> = entries
        .iter()
        .filter(|e| e.path.contains("/data/ers/") && e.path.ends_with(".ers"))
        .collect();
    assert!(!ers.is_empty(), "束に ERS が無い");
    let dir = tempdir();
    std::fs::write(dir.join("root.pem"), &tsa.root_pem).unwrap();
    for e in ers {
        let name = e.path.rsplit('/').next().unwrap();
        let leaf = name.trim_end_matches(".ers");
        let file = dir.join(name);
        std::fs::write(&file, &e.bytes).unwrap();
        let tst = dir.join("tst.der");
        let (ok, text) = run_tool(
            &tools_python(),
            &[
                "-c".as_ref(),
                ERS_STEPS.as_ref(),
                file.as_os_str(),
                leaf.as_ref(),
                tst.as_os_str(),
            ],
        );
        assert!(ok, "{text}");
        let tree_root = text.trim().to_string();
        let (_, verify) = run_tool(
            "openssl",
            &[
                "ts".as_ref(),
                "-verify".as_ref(),
                "-token_in".as_ref(),
                "-in".as_ref(),
                tst.as_os_str(),
                "-digest".as_ref(),
                tree_root.as_ref(),
                "-CAfile".as_ref(),
                dir.join("root.pem").as_os_str(),
            ],
        );
        assert!(verify.contains("Verification: OK"), "{name}: {verify}");
    }
    // 手順書が根の求め方と時刻証明の確かめを書く（3言語）
    let text = crate::bundle::verify_text();
    assert!(
        text.contains("-digest") && text.contains("dd if="),
        "{text}"
    );
}

#[test]
fn bundle_copies_only_committed_stream_lines() {
    init_messages();
    let base = serve_site();
    let root = tempdir();
    let id = identity_in(&root);
    let env = env_in(&id, Some(http()), None);
    let refs = refs_for(&base, None);
    let r = Registrar::new(&env)
        .register(
            &input(&format!("{base}/post"), None, None, true),
            &refs,
            &[],
        )
        .unwrap();
    let cid = r.case.case_id.clone();
    let live = env.case_dir(&cid).join("case.jsonl");
    let committed = std::fs::read(&live).unwrap();
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(&live)
        .unwrap();
    f.write_all(b"{\"prev\":\"9a").unwrap();
    drop(f);
    let mut fonts = core_render::Fonts::new();
    fonts.load_bundled(&assets()).unwrap();
    let bundle = Bundle {
        env: &env,
        fonts: &fonts,
    };
    let zip = bundle
        .export_bundle(&cid, &root.join("out"), &BTreeMap::new(), &[], None)
        .unwrap();
    let entries = zip_read(
        &zip,
        ZipLimits {
            max_entries: 10_000,
            max_total_bytes: 1 << 30,
        },
    )
    .unwrap();
    let bag = zip.file_stem().unwrap().to_str().unwrap().to_string();
    let get = |n: &str| entries.iter().find(|e| e.path == format!("{bag}/data/{n}"));
    assert_eq!(get("case.jsonl").unwrap().bytes, committed);
    assert!(get("case.sig").is_some());
}

/// 段1設計 決め49 (b)（台帳 TSA-003「確かめは失敗として示す」）：読めない ERS は「未取得」でなく「読めないか確かめに
/// 通らない」と報告書に書く。
#[test]
fn unreadable_ers_is_reported_as_failed() {
    init_messages();
    let base = serve_site();
    let root = tempdir();
    let id = identity_in(&root);
    let env = env_in(&id, Some(http()), None);
    let refs = refs_for(&base, None);
    let r = Registrar::new(&env)
        .register(
            &input(&format!("{base}/post"), None, None, true),
            &refs,
            &[],
        )
        .unwrap();
    let cid = r.case.case_id.clone();
    std::fs::write(env.paths.state_dir().join("ers.json"), b"not json").unwrap();
    let mut fonts = core_render::Fonts::new();
    fonts.load_bundled(&assets()).unwrap();
    let zip = Bundle {
        env: &env,
        fonts: &fonts,
    }
    .export_bundle(&cid, &root.join("out"), &BTreeMap::new(), &[], None)
    .unwrap();
    let entries = zip_read(
        &zip,
        ZipLimits {
            max_entries: 10_000,
            max_total_bytes: 1 << 30,
        },
    )
    .unwrap();
    let bag = zip.file_stem().unwrap().to_str().unwrap().to_string();
    let report = entries
        .iter()
        .find(|e| e.path == format!("{bag}/data/report.txt"))
        .map(|e| String::from_utf8(e.bytes.clone()).unwrap())
        .unwrap();
    let text = |k: &str| {
        core_common::text::text(&format!("core.case.report.{k}"), &BTreeMap::new(), env.lang)
    };
    assert!(report.contains(&text("ers_failed")), "{report}");
    assert!(!report.contains(&text("ers_missing")));
}

#[test]
fn list_orders_priority_first_and_groups_by_host() {
    let root = tempdir();
    let id = identity_in(&root);
    let env = env_in(&id, None, None);
    let refs = refs_for("http://127.0.0.1:1", None);
    let reg = Registrar::new(&env);
    let mut plain = input("http://127.0.0.2:1/a", None, None, false);
    plain.notes = UserNotes::default();
    reg.register(&plain, &refs, &[]).unwrap();
    reg.register(
        &input("http://127.0.0.1:1/b", None, None, false),
        &refs,
        &[],
    )
    .unwrap();
    reg.register(
        &input("http://127.0.0.1:1/c", None, None, false),
        &refs,
        &[],
    )
    .unwrap();
    let list = Cases::new(&env).list(false);
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].host, "127.0.0.1");
    assert_eq!(list[0].count, 2);
    assert!(list[0].priority);
    assert_eq!(list[1].host, "127.0.0.2");
    assert!(!list[1].priority);
}

/// 決め40・段2設計 項5：取り込みの後で取り消すと CAS-007 で、事件の場所と再開の記録が残らず、一覧にも無い。
#[test]
fn cancelled_registration_leaves_nothing() {
    let root = tempdir();
    let id = identity_in(&root);
    let env = env_in(&id, None, None);
    let refs = refs_for("http://127.0.0.1:1", None);
    let reg = Registrar::new(&env);
    let cancel = core_common::progress::Cancel::new();
    let c2 = cancel.clone();
    let e = reg
        .register_ctl(
            &input("http://127.0.0.1:1/a", None, None, false),
            &refs,
            &[],
            &move |p| {
                if p.done == 1 {
                    c2.request()
                }
            },
            &cancel,
        )
        .unwrap_err();
    assert_eq!(
        (e.category, e.number),
        (core_common::error::Category::CAS, 7)
    );
    assert!(Cases::new(&env).list(false).is_empty());
    assert_eq!(reg.pending_count(), 0);
    let left = std::fs::read_dir(id.paths.data_dir().join("cases"))
        .map(|rd| rd.count())
        .unwrap_or(0);
    assert_eq!(left, 0, "事件の場所が残らない");
}

/// 決め40・段2設計 項5：記録の段の後（時刻証明の段）の取り消しは、事件を残し時刻証明を後付けに回す（第6章 2.1）。
#[test]
fn cancel_at_timestamp_keeps_the_case() {
    let base = serve_site();
    let tsa = fake_tsa();
    let root = tempdir();
    let id = identity_in(&root);
    let env = env_in(&id, Some(http()), None);
    let refs = refs_for(&base, Some(&tsa));
    let reg = Registrar::new(&env);
    // 取り消さなければ時刻証明が付く組み立て
    let plain = reg
        .register(&input(&format!("{base}/a"), None, None, false), &refs, &[])
        .unwrap();
    assert!(!plain.timestamp_pending);
    let cancel = core_common::progress::Cancel::new();
    let c2 = cancel.clone();
    let r = reg
        .register_ctl(
            &input(&format!("{base}/b"), None, None, false),
            &refs,
            &[],
            &move |p| {
                if p.done == 4 {
                    c2.request()
                }
            },
            &cancel,
        )
        .unwrap();
    assert!(r.timestamp_pending);
    assert_eq!(Cases::new(&env).list(false)[0].count, 2);
}

/// 決め40：取り消さなければ進みは1〜5 の順に来る（全体は5）。
#[test]
fn register_reports_five_steps() {
    let root = tempdir();
    let id = identity_in(&root);
    let env = env_in(&id, None, None);
    let refs = refs_for("http://127.0.0.1:1", None);
    let seen = std::sync::Mutex::new(Vec::new());
    Registrar::new(&env)
        .register_ctl(
            &input("http://127.0.0.1:1/a", None, None, false),
            &refs,
            &[],
            &|p| seen.lock().unwrap().push((p.done, p.total)),
            &core_common::progress::Cancel::new(),
        )
        .unwrap();
    assert_eq!(
        *seen.lock().unwrap(),
        vec![(1, 5), (2, 5), (3, 5), (4, 5), (5, 5)]
    );
}

/// 拡張（extension/）が Node で組み立てた .wacz を取り込める（P-14 段1設計 9 の相互の確かめ。Node が無ければ落ちる）。
#[test]
fn extension_wacz_from_node_imports() {
    let root = tempdir();
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let out = root.join("ext-node.wacz");
    let st = std::process::Command::new("node")
        .arg(repo.join("extension/tests/make_fixture.mjs"))
        .arg(&out)
        .status()
        .expect("node（22 以上）が要る");
    assert!(st.success(), "make_fixture.mjs");
    let id = identity_in(&root);
    let tsx = Timestamps::new(
        id.paths.clone(),
        Arc::new(Clock::open_for_test(&root.join("ts-clock"))),
        Arc::new(core_store::schema::Schema::new()),
    );
    let rs = id.store.signer();
    let signer = WaczSigner {
        record_signer: rs.as_ref(),
        http: None,
        tsa_set: &[],
        timestamps: &tsx,
        software: "c2pa4cosplayer/0.1.0".into(),
    };
    let imp = wacz::import(&out, &root.join("evidence"), "0.1.0", &signer)
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(imp.extension.browser.as_deref(), Some("Node/22"));
    assert_eq!(imp.extension.wacz_version, "1.1.1");
    assert_eq!(imp.extension.page_ts, vec!["2026-10-10T01:02:03Z"]);
    // 記録の頁の URL（`datapackage.json` の `mainPageUrl`。G-14 の URL の欄に入れる。段1設計 決め41）
    assert_eq!(
        imp.main_page_url.as_deref(),
        Some("https://site.test/p?x=1")
    );
    let paths: Vec<&str> = imp.resources.iter().map(|(p, _, _)| p.as_str()).collect();
    assert_eq!(
        paths,
        vec![
            "archive/data.warc.gz",
            "indexes/index.cdx",
            "pages/pages.jsonl",
            "screenshots/page-1.png"
        ]
    );
    let digest = read_digest(&imp.path).unwrap();
    assert!(
        digest.get("extensionSignedData").is_none(),
        "拡張の signedData は空"
    );
    let sd: wacz::SignedData = serde_json::from_value(digest["signedData"].clone()).unwrap();
    verify_signed_data(&sd).unwrap();
    // 段1設計 決め52：`created` は拡張の datapackage.json の値。付け直した物も一般の道具で確かめられる（第13章 5.1）
    assert_eq!(Some(sd.created.as_str()), imp.extension.created.as_deref());
    wacz::verify_identity(&digest).unwrap();
    replayweb_check(&imp.path);
    py_wacz_validate(&imp.path);
    assert_archive_stored(&imp.path);
    identity_check(&imp.path);
}

/// 決め39：素材の「自分の C2PA署名」は指紋で照らす（core-sign の素材の `signer_root_sha256` と同じ計算）。延ばして
/// 証明書が変わっても同じ値で、証明書の SHA-256 ではない。
#[test]
fn own_signature_in_ingredients_is_found_by_fingerprint() {
    use crate::matcher::OwnRootsHex as _;
    let id = identity_in(&tempdir());
    let root = id.store.current().unwrap().root_cert;
    let fp = hex(&core_store::jws::root_fingerprint(&root).unwrap());
    assert_eq!(id.store.signer().own_root_fingerprints(), vec![fp.clone()]);
    assert!(!id
        .store
        .signer()
        .own_root_fingerprints()
        .contains(&hex(&sha256(&root))));
    id.store
        .set_epoch(time::macros::date!(2026 - 12 - 01))
        .unwrap();
    assert_ne!(id.store.current().unwrap().root_cert, root);
    assert_eq!(id.store.signer().own_root_fingerprints(), vec![fp]);
}

/// 段1設計 決め56（(70)）：抵触の候補の文は候補ごとの文言の鍵から（第5章 2.3 の3つ。A1 を許す時は確かめの案内つき）。
#[test]
fn violation_text_names_each_candidate() {
    init_messages();
    for (v, key) in [
        (
            Violation::CommercialUse,
            "core.case.violation.commercial_use",
        ),
        (
            Violation::RemovedProvenance,
            "core.case.violation.removed_provenance",
        ),
        (
            Violation::OutOfScopePublication { a1_check: false },
            "core.case.violation.out_of_scope_publication",
        ),
        (
            Violation::OutOfScopePublication { a1_check: true },
            "core.case.violation.out_of_scope_publication_a1",
        ),
    ] {
        for lang in [Lang::Ja, Lang::ZhHans, Lang::En] {
            let w = crate::bundle::violation_text(lang, &v);
            assert_ne!(w, key, "鍵が無い");
            assert_eq!(w, core_common::text::text(key, &BTreeMap::new(), lang));
        }
    }
}

/// 段1設計 決め46・47：手がかりの一覧を単独で取り出す時の形は第6章 3.4 の報告書に合わせる（第2章 4.4）。欄の名は文言、
/// 値の真偽は「あり」「なし」、似た名前の注意も載る。JSON の字（`true`・`null`・`{`）は出ない。
#[test]
fn clue_report_is_readable() {
    init_messages();
    let cl = crate::matcher::Clues {
        watermark_id: Some("P0KT0-G82CJ-B2M".into()),
        watermark_in_works: true,
        soft_binding_mismatch: None,
        work_timestamp: Some("2026-10-03T01:02:03Z".into()),
        image_signature_time: None,
        ingredients_with_own_signature: true,
        original_sha256: None,
        pdq_distance: Some(12),
        pdq_unusable: false,
        signer_handle: Some("あや".into()),
        similar_handle: true,
        signer_accounts: vec!["https://x.com/aya".into()],
        expected_notice_code: None,
        own_notice_code: None,
        existing: "None".into(),
    };
    let t = |k: &str| {
        core_common::text::text(
            &format!("core.case.report.{k}"),
            &std::collections::BTreeMap::new(),
            Lang::Ja,
        )
    };
    let (sections, text) = crate::bundle::clue_report(&cl, Lang::Ja);
    assert!(!sections.is_empty());
    for k in [
        "clues_title",
        "clues_no_judgement",
        "clue_watermark",
        "clue_timestamps",
        "clue_ingredients",
        "clue_original",
        "clue_notice",
        "own_ingredient_yes",
        "similar_handle",
    ] {
        let w = t(k);
        assert!(!w.starts_with("core."), "文言が無い：{k}");
        assert!(text.contains(&w), "{k}「{w}」が無い：\n{text}");
    }
    for bad in ["true", "false", "null", "{"] {
        assert!(!text.contains(bad), "{bad} が出る：\n{text}");
    }
}

/// 段1設計 決め48：事件の今の状況は「確かめた」と時刻証明の行を除いた最後の種類（ホームの次にすることの一言。
/// 第10章 3.3）。最新の行（`latest_kind`）は今のまま。
#[test]
fn case_state_kind_skips_checks() {
    init_messages();
    let base = serve_site();
    let root = tempdir();
    let id = identity_in(&root);
    let env = env_in(&id, Some(http()), None);
    let refs = refs_for(&base, None);
    let r = Registrar::new(&env)
        .register(
            &input(&format!("{base}/post"), None, None, true),
            &refs,
            &[],
        )
        .unwrap();
    let cid = r.case.case_id.clone();
    let st = Status::new(&env);
    let cases = Cases::new(&env);
    assert_eq!(cases.case(&cid).unwrap().state_kind, StatusKind::Registered);
    st.append_status(
        &cid,
        StatusRow::new(StatusKind::Filed, crate::now_rfc3339()),
        None,
    )
    .unwrap();
    st.check_now(&cid, &refs).unwrap();
    let v = cases.case(&cid).unwrap();
    assert_eq!(v.latest_kind, StatusKind::Checked);
    assert_eq!(
        v.state_kind,
        StatusKind::Filed,
        "確かめた行で申立て済みが隠れない"
    );
    let s = cases
        .list(false)
        .into_iter()
        .flat_map(|d| d.cases)
        .find(|c| c.case_id == cid)
        .unwrap();
    assert_eq!(s.state_kind, StatusKind::Filed);
}
