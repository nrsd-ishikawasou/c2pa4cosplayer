// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-040・B-042：HTTP（第1章 4.2）。転送は本ブロックが1段ずつ追い、各段を記録に残す（第6章 2.2.1）。本文は流し読みして上限で切る。

use std::net::IpAddr;
use std::time::Instant;

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use core_common::error::{Category, Event};
use der::Decode;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use reqwest::redirect::Policy;
use url::Url;

use crate::headers::Headers;
use crate::limits::{Limits, Target};

/// 転送の1段（WARC の request・response の記録用）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawExchange {
    /// 要求の行と見出し（`GET /x HTTP/1.1` から空行まで）。
    pub request_head: Vec<u8>,
    /// 状態の行と見出し。
    pub response_head: Vec<u8>,
    pub url: Url,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
    /// 最終の応答の見出し（名前は小文字）。
    pub headers: Vec<(String, String)>,
    pub final_url: Url,
    pub ip: Option<IpAddr>,
    pub tls_subject: Option<String>,
    pub tls_issuer: Option<String>,
    /// 転送の各段（最終の応答を含む）。
    pub exchanges: Vec<RawExchange>,
}

/// 証拠として残す取得の結果（`fetch_recorded`）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recorded {
    pub response: Response,
    /// 本文を上限で切った（第6章 3.3 の「先頭の50MB」）。
    pub truncated: bool,
}

fn net(n: u16) -> Event {
    Event::new(Category::NET, n)
}

/// 誤りの原因の連なりに rustls の誤り（証明書の検証・ハンドシェイク）があるか（段1設計 15。文言で見分けない）。
/// tokio-rustls は rustls の誤りを `io::Error::new(InvalidData, err)` に包み、`io::Error` の `source()` は包んだ誤り
/// でなくその原因を返すので、`io::Error` は `get_ref()` の中も見る（段2設計 E1）。
fn is_tls_failure(e: &(dyn std::error::Error + 'static)) -> bool {
    let mut cur = Some(e);
    while let Some(err) = cur {
        if err.downcast_ref::<rustls::Error>().is_some() {
            return true;
        }
        if let Some(inner) = err
            .downcast_ref::<std::io::Error>()
            .and_then(std::io::Error::get_ref)
        {
            if is_tls_failure(inner) {
                return true;
            }
        }
        cur = err.source();
    }
    false
}

/// reqwest の誤りを台帳の番号に（段1設計 11）。
fn map_err(e: &reqwest::Error, started: Instant, limits: &Limits) -> Event {
    if e.is_timeout() {
        return if started.elapsed() < limits.total {
            net(1)
        } else {
            net(2)
        };
    }
    if is_tls_failure(e) {
        return net(5);
    }
    if e.is_connect() {
        return net(1);
    }
    if e.is_body() || e.is_decode() {
        return net(2);
    }
    net(1)
}

pub struct Http {
    rt: tokio::runtime::Runtime,
    app_version: String,
}

impl Http {
    pub fn new(app_version: &str) -> Result<Http, Event> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .map_err(|_| net(10))?;
        Ok(Http {
            rt,
            app_version: app_version.to_string(),
        })
    }
    fn client(limits: &Limits) -> Result<reqwest::Client, Event> {
        reqwest::Client::builder()
            .redirect(Policy::none())
            .connect_timeout(limits.connect)
            .timeout(limits.total)
            .tls_info(true)
            .build()
            .map_err(|e| {
                tracing::warn!(error = %e, "http client");
                net(10)
            })
    }

    fn header_map(h: &Headers) -> Result<HeaderMap, Event> {
        let mut m = HeaderMap::new();
        let put = |m: &mut HeaderMap, name: &'static str, value: &str| -> Result<(), Event> {
            m.insert(
                HeaderName::from_static(name),
                HeaderValue::from_str(value).map_err(|_| net(10))?,
            );
            Ok(())
        };
        put(&mut m, "user-agent", &h.user_agent)?;
        if let Some(a) = &h.accept {
            put(&mut m, "accept", a)?;
        }
        if let Some(a) = &h.accept_language {
            put(&mut m, "accept-language", a)?;
        }
        if let Some(c) = &h.content_type {
            put(&mut m, "content-type", c)?;
        }
        if let Some((u, p)) = &h.basic_auth {
            let v = format!("Basic {}", STANDARD.encode(format!("{u}:{p}")));
            put(&mut m, "authorization", &v)?;
        }
        Ok(m)
    }

    fn request_head(method: &str, url: &Url, headers: &Headers) -> Vec<u8> {
        let path = match url.query() {
            Some(q) => format!("{}?{}", url.path(), q),
            None => url.path().to_string(),
        };
        let mut s = format!(
            "{method} {path} HTTP/1.1\r\nHost: {}\r\n",
            url.host_str().unwrap_or("")
        );
        for l in headers.lines() {
            s.push_str(&l);
            s.push_str("\r\n");
        }
        s.push_str("\r\n");
        s.into_bytes()
    }

    fn response_head(resp: &reqwest::Response) -> Vec<u8> {
        let mut s = format!("HTTP/1.1 {}\r\n", resp.status());
        for (k, v) in resp.headers() {
            s.push_str(&format!(
                "{}: {}\r\n",
                k,
                v.to_str().unwrap_or("<非 ASCII>")
            ));
        }
        s.push_str("\r\n");
        s.into_bytes()
    }

    fn tls_names(resp: &reqwest::Response) -> (Option<String>, Option<String>) {
        let Some(info) = resp.extensions().get::<reqwest::tls::TlsInfo>() else {
            return (None, None);
        };
        let Some(der) = info.peer_certificate() else {
            return (None, None);
        };
        match x509_cert::Certificate::from_der(der) {
            Ok(c) => (
                Some(c.tbs_certificate().subject().to_string()),
                Some(c.tbs_certificate().issuer().to_string()),
            ),
            Err(_) => (None, None),
        }
    }

    /// 本文を流し読みして `out` に書き、上限を超えたら NET-003（全体を記憶に載せない）。戻りは書いたバイト数。
    async fn read_body(
        mut resp: reqwest::Response,
        max_bytes: u64,
        started: Instant,
        limits: &Limits,
        out: &mut dyn std::io::Write,
    ) -> Result<u64, Event> {
        let mut total: u64 = 0;
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| map_err(&e, started, limits))?
        {
            if total + chunk.len() as u64 > max_bytes {
                return Err(net(3));
            }
            out.write_all(&chunk)
                .map_err(|_| Event::new(Category::STO, 6))?;
            total += chunk.len() as u64;
        }
        Ok(total)
    }

    async fn exchange(
        &self,
        method: reqwest::Method,
        limits: Limits,
        url: Url,
        headers: &Headers,
        body: Option<Vec<u8>>,
        to_file: Option<&std::path::Path>,
    ) -> Result<Response, Event> {
        self.exchange_inner(method, limits, url, headers, body, to_file, false)
            .await
            .map(|r| r.response)
    }

    /// 証拠として残す取得（第6章 2.2・3.3）：2xx 以外も本文つきで返し、本文は上限で切って `truncated` を立てる。
    pub fn fetch_recorded(
        &self,
        target: Target,
        url: &Url,
        headers: &Headers,
    ) -> Result<Recorded, Event> {
        self.rt.block_on(self.exchange_inner(
            reqwest::Method::GET,
            Limits::for_target(target),
            url.clone(),
            headers,
            None,
            None,
            true,
        ))
    }

    #[allow(clippy::too_many_arguments)]
    async fn exchange_inner(
        &self,
        method: reqwest::Method,
        limits: Limits,
        url: Url,
        headers: &Headers,
        body: Option<Vec<u8>>,
        to_file: Option<&std::path::Path>,
        recorded: bool,
    ) -> Result<Recorded, Event> {
        let client = Self::client(&limits)?;
        let started = Instant::now();
        let mut exchanges = Vec::new();
        let mut current = url;
        let mut hops: u8 = 0;
        loop {
            let mut req = client
                .request(method.clone(), current.clone())
                .headers(Self::header_map(headers)?);
            if let Some(b) = &body {
                req = req.body(b.clone());
            }
            let req_head = Self::request_head(method.as_str(), &current, headers);
            let resp = req
                .send()
                .await
                .map_err(|e| map_err(&e, started, &limits))?;
            exchanges.push(RawExchange {
                request_head: req_head,
                response_head: Self::response_head(&resp),
                url: current.clone(),
            });
            let status = resp.status();
            if status.is_redirection() {
                let Some(loc) = resp
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|v| v.to_str().ok())
                else {
                    return Err(net(6));
                };
                if hops >= limits.max_redirects {
                    return Err(net(4));
                }
                hops += 1;
                current = current.join(loc).map_err(|_| net(6))?;
                // 303 と 301/302 の POST は GET に（RFC 9110）。TSA は転送0なのでここに来ない
                continue;
            }
            let ip = resp.remote_addr().map(|a| a.ip());
            let (tls_subject, tls_issuer) = Self::tls_names(&resp);
            let hdrs: Vec<(String, String)> = resp
                .headers()
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_str().unwrap_or("").to_string()))
                .collect();
            let final_url = resp.url().clone();
            let code = status.as_u16();
            let mut data = Vec::new();
            let mut truncated = false;
            match to_file {
                // 証拠の取得：状態を問わず本文を読み、上限で切る（第6章 3.3）
                _ if recorded => {
                    truncated = Self::read_body_truncating(
                        resp,
                        limits.max_bytes,
                        started,
                        &limits,
                        &mut data,
                    )
                    .await?;
                }
                // 2xx の本文だけファイルへ。一時の名前に書き切ってから置き換える（第1章 10.2）
                Some(dest) if status.is_success() => {
                    let tmp = core_common::atomic::temp_path(dest)
                        .map_err(|_| Event::new(Category::STO, 6))?;
                    let mut f =
                        std::fs::File::create(&tmp).map_err(|_| Event::new(Category::STO, 6))?;
                    let r = Self::read_body(resp, limits.max_bytes, started, &limits, &mut f).await;
                    if let Err(e) = r {
                        let _ = std::fs::remove_file(&tmp);
                        return Err(e);
                    }
                    f.sync_all().map_err(|_| Event::new(Category::STO, 6))?;
                    drop(f);
                    std::fs::rename(&tmp, dest).map_err(|_| Event::new(Category::STO, 6))?;
                }
                _ => {
                    Self::read_body(resp, limits.max_bytes, started, &limits, &mut data).await?;
                }
            }
            let out = Response {
                status: code,
                body: data,
                headers: hdrs,
                final_url,
                ip,
                tls_subject,
                tls_issuer,
                exchanges,
            };
            if status.is_success() || recorded {
                return Ok(Recorded {
                    response: out,
                    truncated,
                });
            }
            tracing::info!(status = code, "http status");
            return Err(net(6));
        }
    }

    /// 上限まで読んで切る（打ち切りなら真）。
    async fn read_body_truncating(
        mut resp: reqwest::Response,
        max_bytes: u64,
        started: Instant,
        limits: &Limits,
        out: &mut Vec<u8>,
    ) -> Result<bool, Event> {
        let mut total: u64 = 0;
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| map_err(&e, started, limits))?
        {
            let room = max_bytes.saturating_sub(total) as usize;
            if chunk.len() > room {
                out.extend_from_slice(&chunk[..room]);
                return Ok(true);
            }
            out.extend_from_slice(&chunk);
            total += chunk.len() as u64;
        }
        Ok(false)
    }

    /// GET。2xx 以外は NET-006（本文は捨てる）。
    pub fn fetch(&self, target: Target, url: &Url, headers: &Headers) -> Result<Response, Event> {
        self.fetch_with_limits(Limits::for_target(target), url, headers)
    }

    /// 上限を直に渡す形（試験）。
    pub(crate) fn fetch_with_limits(
        &self,
        limits: Limits,
        url: &Url,
        headers: &Headers,
    ) -> Result<Response, Event> {
        self.rt.block_on(self.exchange(
            reqwest::Method::GET,
            limits,
            url.clone(),
            headers,
            None,
            None,
        ))
    }

    /// GET の本文を `dest` へ流し書きする（配布物・参照情報の包み。記憶に載せない）。`body` は空。
    pub fn fetch_to_file(
        &self,
        target: Target,
        url: &Url,
        headers: &Headers,
        dest: &std::path::Path,
    ) -> Result<Response, Event> {
        self.rt.block_on(self.exchange(
            reqwest::Method::GET,
            Limits::for_target(target),
            url.clone(),
            headers,
            None,
            Some(dest),
        ))
    }

    /// RFC 3161 の POST（第3章 4）。転送に従わない。
    pub fn post_timestamp(
        &self,
        tsa_url: &Url,
        request_der: &[u8],
        auth: Option<(String, String)>,
    ) -> Result<Vec<u8>, Event> {
        let mut h = Headers::for_app(&self.app_version).with_accept("application/timestamp-reply");
        h.content_type = Some("application/timestamp-query".to_string());
        h.basic_auth = auth;
        self.rt
            .block_on(self.exchange(
                reqwest::Method::POST,
                Limits::for_target(Target::Tsa),
                tsa_url.clone(),
                &h,
                Some(request_der.to_vec()),
                None,
            ))
            .map(|r| r.body)
    }
}
