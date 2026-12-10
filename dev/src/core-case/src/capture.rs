// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! スクリプトを実行しない取得（第6章 2.2・3.3）と画面の画像の日時（2.2.2）。

use std::path::Path;

use core_common::error::Event;
use core_net::headers::Headers;
use core_net::http::{Http, Response};
use core_net::limits::Target;
use url::Url;

use crate::model::{DateSource, FetchOutcome, FetchedImage};
use crate::warc::WarcFile;
use crate::{now_rfc3339, rfc3339, sto};
use core_common::hash::{hex, sha256};

/// 取得の結果（応答は記録のために残す）。
#[derive(Clone, Debug)]
pub struct Fetched {
    pub outcome: FetchOutcome,
    pub response: Option<Response>,
    pub truncated: bool,
    /// 失敗の番号（`Unreachable` の時）。
    pub error: Option<String>,
    pub fetched_at: String,
}

pub struct Capture<'a> {
    pub http: &'a Http,
    pub user_agent: String,
    pub accept_language: String,
    /// 登録の取り消し（写真の取得の1枚ごとに見て、立っていれば残りを取らない。第1章 10.5。段1設計 決め40）。
    pub cancel: Option<&'a core_common::progress::Cancel>,
}

const LOGIN_PATHS: [&str; 7] = [
    "/login",
    "/signin",
    "/sign_in",
    "/accounts/login",
    "/i/flow/login",
    "/session",
    "/auth/",
];

/// 第6章 3.3 の表への当てはめ。
pub fn classify(resp: &Response, truncated: bool) -> FetchOutcome {
    if truncated {
        return FetchOutcome::TooLarge;
    }
    match resp.status {
        404 | 410 => FetchOutcome::Gone,
        401 | 403 => FetchOutcome::LoginRedirect,
        200..=299 => {
            let p = resp.final_url.path().to_ascii_lowercase();
            if resp.exchanges.len() > 1
                && LOGIN_PATHS
                    .iter()
                    .any(|l| p.starts_with(l) || p.contains(l))
            {
                FetchOutcome::LoginRedirect
            } else {
                FetchOutcome::Ok
            }
        }
        _ => FetchOutcome::Unreachable,
    }
}

impl Capture<'_> {
    fn headers(&self) -> Headers {
        Headers::for_page(&self.user_agent, &self.accept_language)
    }

    /// ページを1回取り、要求と応答（転送の各段）を WARC に残す。
    pub(crate) fn fetch_page(&self, url: &Url, sink: &mut WarcFile) -> Result<Fetched, Event> {
        let at = now_rfc3339();
        match self
            .http
            .fetch_recorded(Target::RepostPage, url, &self.headers())
        {
            Ok(r) => {
                sink.response(&r.response, &at, r.truncated)?;
                let mut fields = vec![
                    ("fetched-at".to_string(), at.clone()),
                    ("final-url".to_string(), r.response.final_url.to_string()),
                    ("http-status".to_string(), r.response.status.to_string()),
                ];
                if let Some(ip) = r.response.ip {
                    fields.push(("server-ip".to_string(), ip.to_string()));
                }
                if let Some(s) = &r.response.tls_subject {
                    fields.push(("tls-subject".to_string(), s.clone()));
                }
                if let Some(s) = &r.response.tls_issuer {
                    fields.push(("tls-issuer".to_string(), s.clone()));
                }
                if r.truncated {
                    fields.push(("truncated".to_string(), "length".to_string()));
                }
                sink.metadata(r.response.final_url.as_ref(), &fields, &at)?;
                Ok(Fetched {
                    outcome: classify(&r.response, r.truncated),
                    response: Some(r.response),
                    truncated: r.truncated,
                    error: None,
                    fetched_at: at,
                })
            }
            Err(e) => {
                sink.metadata(
                    url.as_str(),
                    &[
                        ("fetched-at".to_string(), at.clone()),
                        ("failure".to_string(), e.number_text()),
                    ],
                    &at,
                )?;
                Ok(Fetched {
                    outcome: FetchOutcome::Unreachable,
                    response: None,
                    truncated: false,
                    error: Some(e.number_text()),
                    fetched_at: at,
                })
            }
        }
    }

    /// 主な画像を同じ方法で取る（読めない物はハッシュだけ）。`tmp_dir` は復号のための一時の置き場。
    pub(crate) fn fetch_images(
        &self,
        urls: &[Url],
        sink: &mut WarcFile,
        tmp_dir: &Path,
    ) -> Result<Vec<FetchedImage>, Event> {
        let mut out = Vec::new();
        for u in urls {
            if self.cancel.is_some_and(|c| c.is_requested()) {
                break;
            }
            let at = now_rfc3339();
            let Ok(r) = self
                .http
                .fetch_recorded(Target::RepostPage, u, &self.headers())
            else {
                continue;
            };
            sink.response(&r.response, &at, r.truncated)?;
            if !(200..=299).contains(&r.response.status) || r.truncated {
                continue;
            }
            let mime = r
                .response
                .headers
                .iter()
                .find(|(k, _)| k == "content-type")
                .map(|(_, v)| v.split(';').next().unwrap_or("").trim().to_string());
            let mut fi = FetchedImage {
                url: u.to_string(),
                sha256: hex(&sha256(&r.response.body)),
                size: r.response.body.len() as u64,
                mime,
                width: None,
                height: None,
                pdq: None,
            };
            std::fs::create_dir_all(tmp_dir).map_err(|_| sto(6))?;
            let tmp = tmp_dir.join(format!("{}.img", fi.sha256));
            if std::fs::write(&tmp, &r.response.body).is_ok() {
                if let Ok(img) = core_image::Decoder::decode(&tmp) {
                    fi.width = Some(img.width);
                    fi.height = Some(img.height);
                    fi.pdq = core_hash::pdq::Pdq::hash(&img.to_pixels8())
                        .ok()
                        .map(|p| p.to_hex());
                }
                let _ = std::fs::remove_file(&tmp);
            }
            out.push(fi);
        }
        // 大きさの順（第6章 2.2「大きいもの上位」は取得の後に分かる）
        out.sort_by(|a, b| {
            let pa = a.width.unwrap_or(0) as u64 * a.height.unwrap_or(0) as u64;
            let pb = b.width.unwrap_or(0) as u64 * b.height.unwrap_or(0) as u64;
            pb.cmp(&pa).then(b.size.cmp(&a.size))
        });
        Ok(out)
    }

    /// 画面の画像の撮った日時（第6章 2.2.2）。
    pub(crate) fn screenshot_date(path: &Path) -> (Option<String>, DateSource) {
        if let Ok(bytes) = std::fs::read(path) {
            if let Ok(found) = core_image::metadata::find(&bytes) {
                if let Some(exif) = found.exif.as_deref().and_then(core_image::exif::parse) {
                    if let Some(d) = exif.capture.date_time_original {
                        if let Some(iso) = exif_to_rfc3339(&d) {
                            return (Some(iso), DateSource::Exif);
                        }
                    }
                }
            }
        }
        if let Ok(m) = std::fs::metadata(path) {
            if let Ok(t) = m.modified() {
                let t: time::OffsetDateTime = t.into();
                return (Some(rfc3339(t)), DateSource::FileMtime);
            }
        }
        (None, DateSource::None)
    }
}

/// `YYYY:MM:DD HH:MM:SS` → `YYYY-MM-DDTHH:MM:SSZ`（EXIF に時差は無いので UTC として扱う）。
pub(crate) fn exif_to_rfc3339(d: &str) -> Option<String> {
    let d = d.trim();
    if d.len() < 19 {
        return None;
    }
    let (date, timep) = d.split_at(10);
    let date = date.replace(':', "-");
    let timep = timep.trim();
    if date.len() != 10 || timep.len() < 8 {
        return None;
    }
    let s = format!("{date}T{}Z", &timep[..8]);
    crate::parse_rfc3339(&s).map(|_| s)
}

/// 本文のハッシュ（記録用）。
pub(crate) fn body_sha256(resp: &Response) -> String {
    hex(&sha256(&resp.body))
}
