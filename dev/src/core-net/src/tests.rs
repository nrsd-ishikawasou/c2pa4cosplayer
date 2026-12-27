// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 手順9：テストのコード。台帳 dev/errors.yaml の test の欄と名前を合わせる。
//! HTTP と DNS は試験の中でローカルのサーバーを立てる（外の網に出ない）。

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

use core_common::error::{Category, Event};
use url::Url;

use crate::headers::Headers;
use crate::http::Http;
use crate::limits::{Limits, Target};

fn is(e: &Event, cat: Category, n: u16) -> bool {
    e.category == cat && e.number == n
}

fn tempdir() -> std::path::PathBuf {
    core_common::testing::tempdir("net-test")
}

/// 要求を1本ずつ読み、経路で応答を変える小さな HTTP サーバー。
struct TestServer {
    addr: SocketAddr,
    seen: Arc<std::sync::Mutex<Vec<String>>>,
}

fn read_request(s: &mut TcpStream) -> String {
    let mut buf = Vec::new();
    let mut b = [0u8; 1024];
    loop {
        let n = s.read(&mut b).unwrap_or(0);
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&b[..n]);
        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    let text = String::from_utf8_lossy(&buf).into_owned();
    // POST の本文（Content-Length）
    if let Some(cl) = text
        .lines()
        .find_map(|l| l.strip_prefix("Content-Length: "))
        .and_then(|v| v.trim().parse::<usize>().ok())
    {
        let have = buf.len() - (text.find("\r\n\r\n").unwrap() + 4);
        let mut rest = vec![0u8; cl.saturating_sub(have)];
        if !rest.is_empty() {
            s.read_exact(&mut rest).unwrap();
        }
    }
    text
}

fn respond(s: &mut TcpStream, status: &str, headers: &[(&str, &str)], body: &[u8]) {
    let mut out = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in headers {
        out.push_str(&format!("{k}: {v}\r\n"));
    }
    out.push_str("\r\n");
    let _ = s.write_all(out.as_bytes());
    let _ = s.write_all(body);
}

impl TestServer {
    fn start() -> TestServer {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen2 = seen.clone();
        std::thread::spawn(move || {
            for s in listener.incoming().flatten() {
                let seen = seen2.clone();
                std::thread::spawn(move || {
                    let mut s = s;
                    let req = read_request(&mut s);
                    seen.lock().unwrap().push(req.clone());
                    let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
                    match path.as_str() {
                        "/ok" => respond(
                            &mut s,
                            "200 OK",
                            &[("Content-Type", "text/plain")],
                            b"hello",
                        ),
                        "/r1" => respond(&mut s, "302 Found", &[("Location", "/r2")], b""),
                        "/r2" => {
                            respond(&mut s, "301 Moved Permanently", &[("Location", "/ok")], b"")
                        }
                        "/loop" => respond(&mut s, "302 Found", &[("Location", "/loop")], b""),
                        "/big" => respond(&mut s, "200 OK", &[], &vec![b'x'; 3000]),
                        "/slow" => {
                            std::thread::sleep(Duration::from_millis(1500));
                            respond(&mut s, "200 OK", &[], b"late");
                        }
                        "/err" => respond(&mut s, "500 Internal Server Error", &[], b"boom"),
                        "/tsa" => {
                            let low = req.to_ascii_lowercase();
                            let ok = low.contains("content-type: application/timestamp-query")
                                && low.contains("accept: application/timestamp-reply");
                            if ok {
                                respond(
                                    &mut s,
                                    "200 OK",
                                    &[("Content-Type", "application/timestamp-reply")],
                                    b"\x30\x03\x02\x01\x00",
                                );
                            } else {
                                respond(&mut s, "400 Bad Request", &[], b"");
                            }
                        }
                        _ => respond(&mut s, "404 Not Found", &[], b""),
                    }
                });
            }
        });
        TestServer { addr, seen }
    }
    fn url(&self, path: &str) -> Url {
        Url::parse(&format!("http://{}{}", self.addr, path)).unwrap()
    }
}

/// 試験用の短い上限（本番の表は `Limits::for_target`）。
fn short_limits() -> Limits {
    Limits {
        connect: Duration::from_millis(800),
        total: Duration::from_millis(800),
        max_bytes: 2048,
        max_redirects: 5,
    }
}

pub mod limits {
    use super::*;

    /// 第1章 4.2 の表の値。
    #[test]
    fn table_values_match_spec() {
        let m = Limits::for_target(Target::Manifest);
        assert_eq!(
            (
                m.connect.as_secs(),
                m.total.as_secs(),
                m.max_bytes,
                m.max_redirects
            ),
            (10, 120, 1024 * 1024, 5)
        );
        let r = Limits::for_target(Target::Reference);
        assert_eq!((r.total.as_secs(), r.max_bytes), (120, 16 * 1024 * 1024));
        let d = Limits::for_target(Target::Distributable);
        assert_eq!((d.total.as_secs(), d.max_bytes), (1800, 500 * 1024 * 1024));
        let t = Limits::for_target(Target::Tsa);
        assert_eq!(
            (
                t.connect.as_secs(),
                t.total.as_secs(),
                t.max_bytes,
                t.max_redirects
            ),
            (10, 30, 1024 * 1024, 0)
        );
        let p = Limits::for_target(Target::RepostPage);
        assert_eq!(
            (p.total.as_secs(), p.max_bytes, p.max_redirects),
            (60, 50 * 1024 * 1024, 5)
        );
        let n = Limits::for_target(Target::Dns);
        assert_eq!((n.connect.as_secs(), n.total.as_secs()), (5, 10));
        assert_eq!(Limits::for_target(Target::Dht).total.as_secs(), 30);
        assert_eq!(Limits::for_target(Target::Direct).connect.as_secs(), 10);
    }
}

pub mod headers {
    use super::*;

    #[test]
    fn page_headers_follow_webview_and_app_names_itself() {
        let h = Headers::for_page("Mozilla/5.0 (X11) WebKit", "ja,en;q=0.8");
        let lines = h.lines().join("\n");
        assert!(lines.contains("User-Agent: Mozilla/5.0 (X11) WebKit"));
        assert!(lines.contains("Accept-Language: ja,en;q=0.8"));
        assert!(
            !lines.to_ascii_lowercase().contains("cookie")
                && !lines.to_ascii_lowercase().contains("referer")
        );
        let a = Headers::for_app("1.2.3");
        assert_eq!(a.user_agent, "c2pa4cosplayer/1.2.3");
        assert!(a.accept_language.is_none());
    }
}

pub mod http {
    use super::*;

    fn http() -> Http {
        Http::new("0.0.0").unwrap()
    }

    #[test]
    fn fetch_follows_redirects_and_records_each_hop() {
        let srv = TestServer::start();
        let r = http()
            .fetch(Target::Rdap, &srv.url("/r1"), &Headers::for_app("0.0.0"))
            .unwrap();
        assert_eq!(r.status, 200);
        assert_eq!(r.body, b"hello");
        assert_eq!(r.final_url, srv.url("/ok"));
        assert_eq!(r.exchanges.len(), 3);
        assert!(
            String::from_utf8_lossy(&r.exchanges[0].request_head).starts_with("GET /r1 HTTP/1.1")
        );
        assert!(String::from_utf8_lossy(&r.exchanges[1].response_head).starts_with("HTTP/1.1 301"));
        assert_eq!(r.ip, Some(srv.addr.ip()));
        assert!(r.tls_subject.is_none());
        let seen = srv.seen.lock().unwrap().join("\n").to_ascii_lowercase();
        assert!(seen.contains("user-agent: c2pa4cosplayer/0.0.0"));
        assert!(!seen.contains("cookie:") && !seen.contains("referer:"));
    }

    /// 転送の回数の上限（NET-004）。
    #[test]
    fn fetch_rejects_redirect_loop() {
        let srv = TestServer::start();
        let e = http()
            .fetch(Target::Rdap, &srv.url("/loop"), &Headers::for_app("0"))
            .unwrap_err();
        assert!(is(&e, Category::NET, 4));
        assert_eq!(srv.seen.lock().unwrap().len(), 6);
    }

    /// 2xx でない状態（NET-006）。
    #[test]
    fn fetch_rejects_error_status() {
        let srv = TestServer::start();
        let e = http()
            .fetch(Target::Rdap, &srv.url("/err"), &Headers::for_app("0"))
            .unwrap_err();
        assert!(is(&e, Category::NET, 6));
    }

    /// 配布物はファイルへ流し書き（第1章 4.2「全体を記憶に載せない」、10.2 の置き換え）。
    #[test]
    fn fetch_to_file_streams_body_and_replaces_atomically() {
        let srv = TestServer::start();
        let dir = tempdir();
        let dest = dir.join("bundle.bin");
        let r = http()
            .fetch_to_file(
                Target::Distributable,
                &srv.url("/big"),
                &Headers::for_app("0"),
                &dest,
            )
            .unwrap();
        assert!(r.body.is_empty());
        assert_eq!(std::fs::metadata(&dest).unwrap().len(), 3000);
        assert!(std::fs::read_dir(&dir).unwrap().count() == 1);
        // 上限を超えたら一時のファイルも残さない
        let dest2 = dir.join("too-big.bin");
        let e = http()
            .fetch_to_file(
                Target::Dht,
                &srv.url("/big"),
                &Headers::for_app("0"),
                &dest2,
            )
            .unwrap_err();
        assert!(is(&e, Category::NET, 3));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    }

    /// 大きさの上限で切る（NET-003）。
    #[test]
    fn fetch_cuts_body_over_limit() {
        let srv = TestServer::start();
        let h = http();
        let e = h
            .fetch_with_limits(short_limits(), &srv.url("/big"), &Headers::for_app("0"))
            .unwrap_err();
        assert!(is(&e, Category::NET, 3));
    }

    /// 全体の時間切れ（NET-002）。
    #[test]
    fn fetch_times_out_on_slow_server() {
        let srv = TestServer::start();
        let e = http()
            .fetch_with_limits(short_limits(), &srv.url("/slow"), &Headers::for_app("0"))
            .unwrap_err();
        assert!(is(&e, Category::NET, 2));
    }

    /// 接続できない（NET-001）：閉じたポート。
    #[test]
    fn fetch_reports_connect_failure() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        drop(l);
        let url = Url::parse(&format!("http://{addr}/ok")).unwrap();
        let e = http()
            .fetch_with_limits(short_limits(), &url, &Headers::for_app("0"))
            .unwrap_err();
        assert!(is(&e, Category::NET, 1));
    }

    /// NET-005：OS の検証器が認めない証明書（自己署名）の TLS のサーバーを試験の中に立て、誤りの原因の連なりの
    /// rustls の誤りで見分ける（段1設計 15。文言で見分けない）。
    #[test]
    fn fetch_reports_tls_failure() {
        let ck = rcgen::generate_simple_self_signed(vec!["127.0.0.1".to_string()]).unwrap();
        let key = rustls::pki_types::PrivateKeyDer::from(
            rustls::pki_types::PrivatePkcs8KeyDer::from(ck.signing_key.serialize_der()),
        );
        let config = Arc::new(
            rustls::ServerConfig::builder_with_provider(Arc::new(
                rustls::crypto::aws_lc_rs::default_provider(),
            ))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![ck.cert.der().clone()], key)
            .unwrap(),
        );
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            if let Ok((tcp, _)) = l.accept() {
                let conn = rustls::ServerConnection::new(config).unwrap();
                let mut tls = rustls::StreamOwned::new(conn, tcp);
                let mut b = [0u8; 64];
                // 相手は証明書を認めずに切る（読みは誤りか 0 で終わる）。
                let _ = tls.read(&mut b);
            }
        });
        let url = Url::parse(&format!("https://{addr}/x")).unwrap();
        let e = http()
            .fetch(Target::Manifest, &url, &Headers::for_app("0"))
            .unwrap_err();
        assert!(is(&e, Category::NET, 5), "{}", e.number_text());
        server.join().unwrap();
    }

    /// RFC 3161 の POST：見出しと Basic。転送に従わない。
    #[test]
    fn post_timestamp_sets_headers_and_basic_auth() {
        let srv = TestServer::start();
        let body = http()
            .post_timestamp(
                &srv.url("/tsa"),
                b"\x30\x00",
                Some(("u".into(), "p".into())),
            )
            .unwrap();
        assert_eq!(body, b"\x30\x03\x02\x01\x00");
        let seen = srv.seen.lock().unwrap().join("\n");
        assert!(seen
            .to_ascii_lowercase()
            .contains("authorization: basic dtpw"));
        assert!(seen.starts_with("POST /tsa HTTP/1.1"));
        let e = http()
            .post_timestamp(&srv.url("/r1"), b"\x30\x00", None)
            .unwrap_err();
        assert!(is(&e, Category::NET, 4));
    }
}

pub mod dns {
    use super::*;
    use crate::dns::Dns;
    use hickory_proto::op::{Message, MessageType, OpCode, ResponseCode};
    use hickory_proto::rr::rdata::{A, PTR};
    use hickory_proto::rr::{Name, RData, Record, RecordType};

    /// 決まった応答を返す UDP の DNS サーバー。`answer` が None なら NXDOMAIN、`silent` なら答えない。
    fn dns_server(mode: &'static str) -> SocketAddr {
        let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = sock.local_addr().unwrap();
        std::thread::spawn(move || {
            let mut buf = [0u8; 512];
            while let Ok((n, from)) = sock.recv_from(&mut buf) {
                if mode == "silent" {
                    continue;
                }
                let q = Message::from_vec(&buf[..n]).unwrap();
                let mut r = Message::new(q.metadata.id, MessageType::Response, OpCode::Query);
                r.metadata.recursion_available = true;
                r.queries = q.queries.clone();
                let query = &q.queries[0];
                match (mode, query.query_type()) {
                    ("nx", _) => r.metadata.response_code = ResponseCode::NXDomain,
                    (_, RecordType::A) => {
                        r.answers.push(Record::from_rdata(
                            query.name().clone(),
                            60,
                            RData::A(A::new(1, 2, 3, 4)),
                        ));
                    }
                    (_, RecordType::PTR) => {
                        r.answers.push(Record::from_rdata(
                            query.name().clone(),
                            60,
                            RData::PTR(PTR(Name::from_utf8("host.example.").unwrap())),
                        ));
                    }
                    _ => {}
                }
                let _ = sock.send_to(&r.to_vec().unwrap(), from);
            }
        });
        addr
    }

    #[test]
    fn resolve_returns_addresses_and_raw_bytes() {
        let srv = dns_server("ok");
        let d = Dns::with_servers(vec![srv]);
        let a = d.resolve("example.test").unwrap();
        assert_eq!(a.a, vec!["1.2.3.4".parse::<std::net::IpAddr>().unwrap()]);
        assert!(a.aaaa.is_empty());
        assert_eq!(a.raw.len(), 2);
        assert!(Message::from_vec(&a.raw[0]).is_ok());
        let p = d.reverse("1.2.3.4".parse().unwrap()).unwrap();
        assert_eq!(p.ptr, vec!["host.example".to_string()]);
    }

    /// 結果なし（NET-007）。
    #[test]
    fn resolve_reports_no_answer() {
        let d = Dns::with_servers(vec![dns_server("nx")]);
        assert!(is(&d.resolve("nope.test").unwrap_err(), Category::NET, 7));
    }

    /// 時間切れ（NET-008）。
    #[test]
    fn resolve_times_out() {
        let d = Dns::with_servers(vec![dns_server("silent")])
            .with_timeouts(Duration::from_millis(200), Duration::from_millis(500));
        assert!(is(&d.resolve("slow.test").unwrap_err(), Category::NET, 8));
    }

    /// OS の設定が読める（この端末）。
    #[test]
    fn system_servers_are_read() {
        let _ = Dns::system();
    }
}

pub mod sources {
    use super::*;
    use crate::sources::{CheckKind, Sources, SCHEMA};

    fn urls() -> Vec<Url> {
        vec![
            Url::parse("https://nrsd-ishikawasou.github.io/c2pa4cosplayer/").unwrap(),
            Url::parse("https://mirror.example.hk/c2pa4cosplayer/").unwrap(),
        ]
    }

    fn schema() -> Arc<core_store::schema::Schema> {
        Arc::new(core_store::schema::Schema::new())
    }

    #[test]
    fn failed_source_moves_back_and_state_persists() {
        let dir = tempdir();
        let s = Sources::open(&dir, &urls(), schema());
        assert_eq!(s.ordered()[0].base, urls()[0]);
        s.report_failure(&urls()[0]).unwrap();
        assert_eq!(s.ordered()[0].base, urls()[1]);
        assert_eq!(s.ordered()[1].failures, 1);
        s.mark_checked(&urls()[1], CheckKind::Ref).unwrap();
        assert!(s.checked_within(CheckKind::Ref, time::Duration::hours(24)));
        assert!(!s.checked_within(CheckKind::Update, time::Duration::hours(24)));
        let again = Sources::open(&dir, &urls(), schema());
        assert_eq!(again.ordered()[0].base, urls()[1]);
        assert!(again.ordered()[0].last_checked.is_some());
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("fetch-state.json")).unwrap())
                .unwrap();
        schema().validate(SCHEMA, &v).unwrap();
    }

    /// 取得の状態は core-store より下の記録の口で読み書きする（段1設計 13）：読めない物は `.bad` に退けて初期の
    /// 並びで書ける、新しい版の上には書かない（STO-005）、移行の失敗の後の読み取り専用の間は書かない（STO-013）。
    #[test]
    fn fetch_state_read_write_follows_gateway() {
        // 読めない物
        let dir = tempdir();
        std::fs::write(dir.join("fetch-state.json"), b"{not json").unwrap();
        let s = Sources::open(&dir, &urls(), schema());
        assert!(dir.join("fetch-state.json.bad").exists());
        assert_eq!(s.ordered()[0].base, urls()[0]);
        s.report_failure(&urls()[0]).unwrap();
        let v: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("fetch-state.json")).unwrap()).unwrap();
        schema().validate(SCHEMA, &v).unwrap();

        // 新しい版
        let dir = tempdir();
        let newer = br#"{"schema":"nrsd.fetch_state/2","sources":[],"extra":1}"#;
        std::fs::write(dir.join("fetch-state.json"), newer).unwrap();
        let s = Sources::open(&dir, &urls(), schema());
        assert_eq!(s.ordered().len(), 2);
        let e = s.report_failure(&urls()[0]).unwrap_err();
        assert!(is(&e, Category::STO, 5), "{}", e.number_text());
        assert_eq!(std::fs::read(dir.join("fetch-state.json")).unwrap(), newer);

        // 移行の失敗の後の読み取り専用
        let dir = tempdir();
        let ro = core_common::record_check::TestCheck {
            known: vec![("nrsd.fetch_state".to_string(), 1)],
            writable: false,
        };
        let s = Sources::open(&dir, &urls(), Arc::new(ro));
        let e = s.mark_checked(&urls()[0], CheckKind::Ref).unwrap_err();
        assert!(is(&e, Category::STO, 13), "{}", e.number_text());
        assert!(!dir.join("fetch-state.json").exists());
        // 記憶の上では進む
        assert!(s.checked_within(CheckKind::Ref, time::Duration::hours(24)));
    }
}

pub mod reach {
    use super::*;
    use crate::reach::{nm_metered_is_metered, nm_state_is_online, Reachability};

    #[test]
    fn nm_values_map_to_online_and_metered() {
        assert!(nm_state_is_online(70));
        assert!(!nm_state_is_online(60) && !nm_state_is_online(20));
        assert!(nm_metered_is_metered(1) && nm_metered_is_metered(3));
        assert!(
            !nm_metered_is_metered(2) && !nm_metered_is_metered(4) && !nm_metered_is_metered(0)
        );
    }

    #[test]
    fn online_callbacks_fire_on_transition_only() {
        let r = Reachability::new();
        let n = Arc::new(AtomicU32::new(0));
        let n2 = n.clone();
        r.on_online(Box::new(move || {
            n2.fetch_add(1, Ordering::SeqCst);
        }));
        r.notify_state(false);
        r.notify_state(true);
        r.notify_state(true);
        r.notify_state(false);
        r.notify_state(true);
        assert_eq!(n.load(Ordering::SeqCst), 2);
        assert!(r.is_online());
    }

    /// 監視の事象は回線の有無と従量の両方を覚え、通じるかだけの知らせは従量を変えない（OS に聞けない時の
    /// `is_metered` の値。決め19）。`is_metered` は機械の OS に聞くので、試験は覚えた値を見る。
    #[test]
    fn metered_follows_watch() {
        let r = Reachability::new();
        r.notify(true, true);
        assert_eq!(r.known_metered(), Some(true));
        r.notify(true, false);
        assert_eq!(r.known_metered(), Some(false));
        r.notify(true, true);
        r.notify_state(false);
        assert_eq!(r.known_metered(), Some(true));
        assert!(!r.is_online());
    }

    /// Flatpak の版は NetworkMonitor の portal に聞く：接続の段4 だけが回線あり（3 の captive portal は無し）、従量は
    /// `GetMetered`（段1設計 決め23）。本物の portal の代わりに p2p の繋ぎの偽を置く。
    #[cfg(target_os = "linux")]
    #[test]
    fn flatpak_reads_the_network_monitor_portal() {
        use std::os::unix::net::UnixStream;
        struct FakeMonitor {
            level: u32,
            metered: bool,
        }
        #[zbus::interface(name = "org.freedesktop.portal.NetworkMonitor")]
        impl FakeMonitor {
            fn get_connectivity(&self) -> u32 {
                self.level
            }
            fn get_metered(&self) -> bool {
                self.metered
            }
        }
        for (level, metered, online) in [(4u32, true, true), (3, false, false), (1, false, false)] {
            let (a, b) = UnixStream::pair().unwrap();
            let guid = zbus::Guid::generate();
            let server = std::thread::spawn(move || {
                zbus::blocking::connection::Builder::async_io_unix_stream(b)
                    .server(guid)
                    .unwrap()
                    .p2p()
                    .serve_at(
                        "/org/freedesktop/portal/desktop",
                        FakeMonitor { level, metered },
                    )
                    .unwrap()
                    .build()
                    .unwrap()
            });
            let client = zbus::blocking::connection::Builder::async_io_unix_stream(a)
                .p2p()
                .build()
                .unwrap();
            let _server = server.join().unwrap();
            assert_eq!(
                crate::reach::portal::online(&client),
                Ok(Some(online)),
                "段 {level}"
            );
            assert_eq!(crate::reach::portal::metered(&client), Ok(Some(metered)));
        }
    }

    /// 知らない見出しの欄の番号と知らない旗を持つ文を受けても、D-Bus の繋ぎが読み続ける（P-10 の段1設計 決め118。
    /// RUSTSEC-2026-0724：zbus 5.19.0 の読みの糸は文の読みの誤りで止まるので、system bus では別の利用者の signal で
    /// 私たちの繋ぎが切られ得た）。文は GLib 2.88.0 の GDBus が作り GLib 自身が読み戻したバイト（signal、LE、
    /// `/org/example/T`、`org.example.T`）：S1 は知らない欄（番号10、値 "x"）、S2 は知らない旗 0x80、S3 は普通の文。
    /// 相手は試験の中の生の socket で、SASL の握手（D-Bus の仕様の Authentication Protocol）の後にバイトをそのまま書く。
    #[cfg(target_os = "linux")]
    #[test]
    fn dbus_connection_reads_on_after_unknown_header_field_and_flag() {
        use std::io::{Read, Write};
        use std::os::unix::net::UnixStream;
        use std::sync::mpsc;
        use std::time::Duration;
        const S1: &str = concat!(
            "6c04010100000000010000004a00000001016f000e0000002f6f72672f6578616d706c652f540000020173000d",
            "0000006f72672e6578616d706c652e54000000030173000200000053310000000000000a01730001000000780000",
            "0000000000"
        );
        const S2: &str = concat!(
            "6c04800100000000020000003b00000001016f000e0000002f6f72672f6578616d706c652f540000020173000d",
            "0000006f72672e6578616d706c652e5400000003017300020000005332000000000000"
        );
        const S3: &str = concat!(
            "6c04010100000000030000003b00000001016f000e0000002f6f72672f6578616d706c652f540000020173000d",
            "0000006f72672e6578616d706c652e5400000003017300020000005333000000000000"
        );
        // 相手に文の並びを書かせ、客が受けた文の member（または読みの誤り）を受けた順に返す
        fn deliver(msgs: &[&'static str]) -> Vec<Result<String, String>> {
            let (a, mut b) = UnixStream::pair().unwrap();
            b.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            let (go, wait) = mpsc::channel::<()>();
            let n = msgs.len();
            let msgs = msgs.to_vec();
            let peer = std::thread::spawn(move || {
                // 客は NUL の1バイトの後に行を送る。BEGIN のほかの行に1行ずつ答える
                let mut line = Vec::new();
                let mut byte = [0u8; 1];
                loop {
                    b.read_exact(&mut byte).unwrap();
                    line.push(byte[0]);
                    if !line.ends_with(b"\r\n") {
                        continue;
                    }
                    let text = String::from_utf8_lossy(&line)
                        .trim_start_matches('\0')
                        .trim_end()
                        .to_string();
                    line.clear();
                    if text.starts_with("AUTH ") {
                        b.write_all(b"OK 0123456789abcdef0123456789abcdef\r\n")
                            .unwrap();
                    } else if text == "NEGOTIATE_UNIX_FD" {
                        b.write_all(b"AGREE_UNIX_FD\r\n").unwrap();
                    } else if text == "BEGIN" {
                        break;
                    } else {
                        panic!("handshake line {text:?}");
                    }
                }
                // 客が受けの流れを作ってから書く（放送の流れは作った後の文だけを受ける）
                wait.recv_timeout(Duration::from_secs(10)).unwrap();
                for m in msgs {
                    let bytes: Vec<u8> = (0..m.len())
                        .step_by(2)
                        .map(|i| u8::from_str_radix(&m[i..i + 2], 16).unwrap())
                        .collect();
                    // 直す前は客が読みを止めて閉じるので、書けなくなれば止める
                    if b.write_all(&bytes).is_err() {
                        break;
                    }
                }
                // 返して join まで閉じない（閉じると客の読みが EOF で止まり、別の訳の赤になる）
                b
            });
            let conn = zbus::blocking::connection::Builder::async_io_unix_stream(a)
                .p2p()
                .build()
                .unwrap();
            let it = zbus::blocking::MessageIterator::from(&conn);
            go.send(()).unwrap();
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                for m in it {
                    let got = m
                        .map(|m| {
                            m.header()
                                .member()
                                .map(|x| x.to_string())
                                .unwrap_or_default()
                        })
                        .map_err(|e| e.to_string());
                    if tx.send(got).is_err() {
                        break;
                    }
                }
            });
            let mut got = Vec::new();
            while got.len() < n {
                match rx.recv_timeout(Duration::from_secs(10)) {
                    Ok(r) => {
                        let stop = r.is_err();
                        got.push(r);
                        if stop {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
            drop(peer.join().unwrap());
            got
        }
        let ok = |s: &str| Ok::<String, String>(s.to_string());
        // 相手の握手と文の枠の確かめ（直す前も通る）
        assert_eq!(deliver(&[S3]), [ok("S3")]);
        assert_eq!(deliver(&[S1, S3]), [ok("S1"), ok("S3")], "知らない欄");
        assert_eq!(deliver(&[S2, S3]), [ok("S2"), ok("S3")], "知らない旗");
    }

    /// Windows（`INetworkListManager` の事象と `GetConnectionCost`）と macOS（`NWPathMonitor`）の口が、その OS で答える
    /// （段1設計 14・決め22。CI の pixels の job の Windows・macOS の段で流す。Linux の CI の容器には NetworkManager が
    /// 無いので除く）。回線の有無と従量の値は runner の網で決まるので、答えの形だけを見る。
    #[cfg(not(target_os = "linux"))]
    #[test]
    fn platform_watch_and_state_on_this_os() {
        let r = Reachability::new();
        r.start_watch().unwrap();
        let (online, metered) = crate::reach::ask_os();
        #[cfg(windows)]
        {
            // 使う時に聞く同期の口が答える（決め19）
            assert!(matches!(online, Ok(Some(_))), "{online:?}");
            assert!(matches!(metered, Ok(Some(_))), "{metered:?}");
        }
        #[cfg(target_os = "macos")]
        {
            // 同期の口は無く、始めた見張りが今の経路を知らせて従量の値を覚える
            assert!(matches!(online, Ok(None)), "{online:?}");
            assert!(matches!(metered, Ok(None)), "{metered:?}");
            let until = std::time::Instant::now() + Duration::from_secs(5);
            while r.known_metered().is_none() {
                assert!(
                    std::time::Instant::now() < until,
                    "NWPathMonitor の最初の知らせが来ない"
                );
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

pub mod scheduler {
    use super::*;
    use crate::reach::Reachability;
    use crate::retry::RetryPolicy;
    use crate::scheduler::{Job, JobKind, Scheduler};

    struct NoWait;
    impl RetryPolicy for NoWait {
        fn delays(&self, t: Target) -> Vec<Duration> {
            let n = if t == Target::RepostPage { 1 } else { 3 };
            vec![Duration::from_millis(1); n]
        }
        fn long_interval(&self) -> Duration {
            Duration::from_secs(3600)
        }
        fn keeps_waiting(&self, t: Target) -> bool {
            t != Target::RepostPage
        }
    }

    fn counter_job(n: Arc<AtomicU32>, fail_times: u32) -> Job {
        Arc::new(move || {
            let c = n.fetch_add(1, Ordering::SeqCst);
            if c < fail_times {
                Err(Event::new(Category::NET, 1))
            } else {
                Ok(())
            }
        })
    }

    #[test]
    fn runs_in_priority_order() {
        let s = Scheduler::new();
        let order = Arc::new(std::sync::Mutex::new(Vec::new()));
        for kind in [
            JobKind::Backup,
            JobKind::CleanupAfterCrash,
            JobKind::RefAndUpdate,
            JobKind::VerifyChains,
        ] {
            let o = order.clone();
            s.schedule(
                kind,
                Target::Manifest,
                Arc::new(move || {
                    o.lock().unwrap().push(kind);
                    Ok(())
                }),
            );
        }
        assert_eq!(s.run_pending(), 4);
        assert_eq!(
            *order.lock().unwrap(),
            vec![
                JobKind::CleanupAfterCrash,
                JobKind::VerifyChains,
                JobKind::RefAndUpdate,
                JobKind::Backup
            ]
        );
    }

    /// 3回まで再び試し、その後は回線の復帰で戻る（第1章 4.2 末尾）。
    #[test]
    fn retries_then_waits_for_online() {
        let s = Scheduler::with_policy(Arc::new(NoWait));
        let reach = Arc::new(Reachability::new());
        s.attach(&reach);
        reach.notify_state(true);
        let n = Arc::new(AtomicU32::new(0));
        s.schedule(
            JobKind::RefAndUpdate,
            Target::Manifest,
            counter_job(n.clone(), 10),
        );
        for _ in 0..8 {
            s.run_pending();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(n.load(Ordering::SeqCst), 4); // 最初＋3回
        assert_eq!(s.pending_count(), 1);
        reach.notify_state(false);
        reach.notify_state(true);
        s.run_pending();
        assert_eq!(n.load(Ordering::SeqCst), 5);
    }

    /// 長い刻みを短くした方針（回線待ちから戻す試みを試験の中で起こす）。
    struct ShortLong;
    impl RetryPolicy for ShortLong {
        fn delays(&self, _t: Target) -> Vec<Duration> {
            vec![Duration::from_millis(1); 3]
        }
        fn long_interval(&self) -> Duration {
            Duration::from_millis(10)
        }
        fn keeps_waiting(&self, _t: Target) -> bool {
            true
        }
    }

    /// 回線待ちから長い刻みで戻した試みは、OS が切断と言っても走る（OS の判定の誤りで止まらない。D1・決め20）。
    #[test]
    fn hourly_tick_runs_even_if_offline() {
        let s = Scheduler::with_policy(Arc::new(ShortLong));
        let reach = Arc::new(Reachability::new());
        s.attach(&reach);
        reach.notify_state(false);
        let n = Arc::new(AtomicU32::new(0));
        s.schedule(
            JobKind::RefAndUpdate,
            Target::Reference,
            counter_job(n.clone(), 0),
        );
        s.run_pending();
        assert_eq!(n.load(Ordering::SeqCst), 0);
        assert_eq!(s.pending_count(), 1);
        std::thread::sleep(Duration::from_millis(20));
        s.run_pending();
        assert_eq!(n.load(Ordering::SeqCst), 1);
        assert_eq!(s.pending_count(), 0);
    }

    /// 切断の間、同じ刻みの処理は回線待ちに重ねない（決め20）。
    #[test]
    fn same_periodic_job_waits_once() {
        let s = Scheduler::with_policy(Arc::new(NoWait));
        let reach = Arc::new(Reachability::new());
        s.attach(&reach);
        reach.notify_state(false);
        let n = Arc::new(AtomicU32::new(0));
        s.every(
            Duration::from_millis(10),
            JobKind::RefAndUpdate,
            Target::Reference,
            counter_job(n.clone(), 0),
        );
        s.run_pending();
        assert_eq!(s.pending_count(), 1);
        for _ in 0..3 {
            std::thread::sleep(Duration::from_millis(15));
            s.run_pending();
        }
        assert_eq!(n.load(Ordering::SeqCst), 0);
        assert_eq!(s.pending_count(), 1);
    }

    /// NET-009：OS が切断と言う間は、網を要する処理の積んですぐ（刻みの処理の実行を含む）と 1・4・16 秒の試みを
    /// 走らせずに回線待ちへ（段1設計 16・決め20）。網を要しない処理は走る。回線の復帰で戻る。
    #[test]
    fn offline_holds_network_jobs() {
        let s = Scheduler::with_policy(Arc::new(NoWait));
        let reach = Arc::new(Reachability::new());
        s.attach(&reach);
        reach.notify_state(false);
        let net = Arc::new(AtomicU32::new(0));
        let local = Arc::new(AtomicU32::new(0));
        s.schedule(
            JobKind::RefAndUpdate,
            Target::Manifest,
            counter_job(net.clone(), 0),
        );
        s.schedule(
            JobKind::Retention,
            Target::Manifest,
            counter_job(local.clone(), 0),
        );
        s.run_pending();
        assert_eq!(net.load(Ordering::SeqCst), 0);
        assert_eq!(local.load(Ordering::SeqCst), 1);
        assert_eq!(s.pending_count(), 1);
        let periodic = Arc::new(AtomicU32::new(0));
        s.every(
            Duration::from_secs(3600),
            JobKind::PendingTimestamps,
            Target::Tsa,
            counter_job(periodic.clone(), 0),
        );
        s.run_pending();
        assert_eq!(periodic.load(Ordering::SeqCst), 0);
        assert_eq!(net.load(Ordering::SeqCst), 0);
        assert_eq!(s.pending_count(), 2);
        reach.notify_state(true);
        s.run_pending();
        assert_eq!(net.load(Ordering::SeqCst), 1);
        assert_eq!(periodic.load(Ordering::SeqCst), 1);
        assert_eq!(s.pending_count(), 0);

        // 再試行（1・4・16 秒の側）も切断の間は走らせない
        let retry = Arc::new(AtomicU32::new(0));
        s.schedule(
            JobKind::DeviceSync,
            Target::Manifest,
            counter_job(retry.clone(), 1),
        );
        s.run_pending();
        assert_eq!(retry.load(Ordering::SeqCst), 1);
        reach.notify_state(false);
        std::thread::sleep(Duration::from_millis(5));
        s.run_pending();
        assert_eq!(retry.load(Ordering::SeqCst), 1);
        assert_eq!(s.pending_count(), 1);
        reach.notify_state(true);
        s.run_pending();
        assert_eq!(retry.load(Ordering::SeqCst), 2);
        assert_eq!(s.pending_count(), 0);
    }

    /// 時刻証明・転載ページは本ブロックでは再び試さない（呼ぶ側の事柄）。
    #[test]
    fn tsa_is_not_retried_and_repost_once() {
        let s = Scheduler::new();
        let n = Arc::new(AtomicU32::new(0));
        s.schedule(
            JobKind::PendingTimestamps,
            Target::Tsa,
            counter_job(n.clone(), 10),
        );
        s.run_pending();
        std::thread::sleep(Duration::from_millis(5));
        s.run_pending();
        assert_eq!(n.load(Ordering::SeqCst), 1);
        assert_eq!(s.pending_count(), 0);
        // 転載ページは1回だけ再び試し、回線待ちには置かない
        let s = Scheduler::with_policy(Arc::new(NoWait));
        let m = Arc::new(AtomicU32::new(0));
        s.schedule(
            JobKind::VerifyEvidence,
            Target::RepostPage,
            counter_job(m.clone(), 10),
        );
        for _ in 0..6 {
            s.run_pending();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(m.load(Ordering::SeqCst), 2);
        assert_eq!(s.pending_count(), 0);
    }

    #[test]
    fn every_reschedules_after_interval() {
        let s = Scheduler::new();
        let n = Arc::new(AtomicU32::new(0));
        s.every(
            Duration::from_millis(20),
            JobKind::Alarms,
            Target::Manifest,
            counter_job(n.clone(), 0),
        );
        s.run_pending();
        assert_eq!(n.load(Ordering::SeqCst), 1);
        s.run_pending();
        assert_eq!(n.load(Ordering::SeqCst), 1);
        std::thread::sleep(Duration::from_millis(30));
        s.run_pending();
        assert_eq!(n.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn background_thread_runs_jobs() {
        let s = Scheduler::new();
        s.start();
        let n = Arc::new(AtomicU32::new(0));
        s.schedule(
            JobKind::Retention,
            Target::Manifest,
            counter_job(n.clone(), 0),
        );
        for _ in 0..50 {
            if n.load(Ordering::SeqCst) == 1 {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(n.load(Ordering::SeqCst), 1);
        s.stop();
    }
}
