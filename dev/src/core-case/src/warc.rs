// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! WARC 1.1 の書き出し（第6章 2.2.1、DD-6-7）。記録ごとに gzip のメンバー（ISO 28500 附属書 D）、CDXJ の索引。

use std::io::Write;
use std::path::{Path, PathBuf};

use core_common::error::Event;
use core_common::Hash;
use core_net::http::{RawExchange, Response};
use flate2::write::GzEncoder;
use flate2::Compression;
use url::Url;
use warc::{BufferedBody, Record, RecordType, WarcHeader, WarcWriter};

use crate::sto;
use core_common::hash::{hex, sha256};

/// CDXJ の1行の材料（response の記録）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CdxEntry {
    pub url: String,
    pub ts14: String,
    pub mime: String,
    pub status: u16,
    pub digest: String,
    pub offset: u64,
    pub length: u64,
}

pub struct WarcFile {
    file: std::fs::File,
    path: PathBuf,
    pub filename: String,
    offset: u64,
    warcinfo_id: String,
    pub cdx: Vec<CdxEntry>,
    hasher: sha2::Sha256,
}

fn record(
    ty: RecordType,
    date: &str,
    content_type: &str,
    body: Vec<u8>,
    headers: &[(WarcHeader, String)],
) -> Result<Record<BufferedBody>, Event> {
    let digest = format!("sha256:{}", hex(&sha256(&body)));
    let mut r = Record::<BufferedBody>::with_body(body);
    r.set_warc_type(ty);
    r.set_header(WarcHeader::Date, date).map_err(|_| sto(6))?;
    r.set_header(
        WarcHeader::RecordID,
        format!("<urn:uuid:{}>", uuid::Uuid::now_v7()),
    )
    .map_err(|_| sto(6))?;
    r.set_header(WarcHeader::ContentType, content_type)
        .map_err(|_| sto(6))?;
    r.set_header(WarcHeader::BlockDigest, digest)
        .map_err(|_| sto(6))?;
    for (h, v) in headers {
        r.set_header(h.clone(), v.clone()).map_err(|_| sto(6))?;
    }
    Ok(r)
}

/// 14桁の時刻（CDXJ）。
pub(crate) fn ts14(rfc3339: &str) -> String {
    rfc3339
        .chars()
        .filter(|c| c.is_ascii_digit())
        .take(14)
        .collect()
}

/// SURT（Sort-friendly URI Reordering Transform）。`com,example)/path?q`。
pub(crate) fn surt(url: &Url) -> String {
    let host = url.host_str().unwrap_or("").to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    let mut parts: Vec<&str> = host.split('.').collect();
    parts.reverse();
    let mut s = parts.join(",");
    if let Some(p) = url.port() {
        s.push_str(&format!(":{p}"));
    }
    s.push(')');
    s.push_str(url.path());
    if let Some(q) = url.query() {
        s.push('?');
        s.push_str(q);
    }
    s
}

impl WarcFile {
    /// warcinfo を書いて始める。
    pub fn begin(
        path: &Path,
        filename: &str,
        software: &str,
        date: &str,
    ) -> Result<WarcFile, Event> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|_| sto(6))?;
        }
        let file = std::fs::File::create(path).map_err(|_| sto(6))?;
        let mut w = WarcFile {
            file,
            path: path.to_path_buf(),
            filename: filename.to_string(),
            offset: 0,
            warcinfo_id: String::new(),
            cdx: Vec::new(),
            hasher: Default::default(),
        };
        let fields = format!(
            "software: {software}\r\nformat: WARC File Format 1.1\r\nconformsTo: http://iipc.github.io/warc-specifications/specifications/warc-format/warc-1.1/\r\n"
        );
        let rec = record(
            RecordType::WarcInfo,
            date,
            "application/warc-fields",
            fields.into_bytes(),
            &[(WarcHeader::Filename, filename.to_string())],
        )?;
        w.warcinfo_id = rec.warc_id().to_string();
        w.write_record(&rec)?;
        Ok(w)
    }

    /// 1記録を1つの gzip のメンバーに。戻りは（offset、length）。
    fn write_record(&mut self, rec: &Record<BufferedBody>) -> Result<(u64, u64), Event> {
        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        {
            let mut w = WarcWriter::new(&mut enc);
            w.write(rec).map_err(|_| sto(6))?;
        }
        let bytes = enc.finish().map_err(|_| sto(6))?;
        use sha2::Digest as _;
        self.hasher.update(&bytes);
        self.file.write_all(&bytes).map_err(|_| sto(6))?;
        let off = self.offset;
        self.offset += bytes.len() as u64;
        Ok((off, bytes.len() as u64))
    }

    fn with_info(&self, mut h: Vec<(WarcHeader, String)>) -> Vec<(WarcHeader, String)> {
        h.push((WarcHeader::WarcInfoID, self.warcinfo_id.clone()));
        h
    }

    /// 要求と応答の組（転送の各段も）。`body` は最終の応答にだけ。
    #[allow(clippy::too_many_arguments)]
    pub fn exchange(
        &mut self,
        ex: &RawExchange,
        body: Option<&[u8]>,
        status: u16,
        ip: Option<std::net::IpAddr>,
        mime: &str,
        date: &str,
        truncated: bool,
    ) -> Result<(), Event> {
        let req = record(
            RecordType::Request,
            date,
            "application/http; msgtype=request",
            ex.request_head.clone(),
            &self.with_info(vec![(WarcHeader::TargetURI, ex.url.to_string())]),
        )?;
        let req_id = req.warc_id().to_string();
        self.write_record(&req)?;
        let mut resp_body = ex.response_head.clone();
        let payload_digest = body.map(|b| format!("sha256:{}", hex(&sha256(b))));
        if let Some(b) = body {
            resp_body.extend_from_slice(b);
        }
        let mut headers = vec![
            (WarcHeader::TargetURI, ex.url.to_string()),
            (WarcHeader::ConcurrentTo, req_id),
        ];
        if let Some(ip) = ip {
            headers.push((WarcHeader::IPAddress, ip.to_string()));
        }
        if let Some(d) = &payload_digest {
            headers.push((WarcHeader::PayloadDigest, d.clone()));
        }
        if truncated {
            headers.push((WarcHeader::Truncated, "length".to_string()));
        }
        let resp = record(
            RecordType::Response,
            date,
            "application/http; msgtype=response",
            resp_body,
            &self.with_info(headers),
        )?;
        let (offset, length) = self.write_record(&resp)?;
        self.cdx.push(CdxEntry {
            url: ex.url.to_string(),
            ts14: ts14(date),
            mime: mime.to_string(),
            status,
            digest: payload_digest.unwrap_or_default(),
            offset,
            length,
        });
        Ok(())
    }

    /// core-net の応答（転送の各段を含む）をまとめて書く。
    pub fn response(&mut self, resp: &Response, date: &str, truncated: bool) -> Result<(), Event> {
        let n = resp.exchanges.len();
        let mime = resp
            .headers
            .iter()
            .find(|(k, _)| k == "content-type")
            .map(|(_, v)| v.split(';').next().unwrap_or("").trim().to_string())
            .unwrap_or_else(|| "application/octet-stream".to_string());
        for (i, ex) in resp.exchanges.iter().enumerate() {
            let last = i + 1 == n;
            let status = if last {
                resp.status
            } else {
                status_of_head(&ex.response_head)
            };
            self.exchange(
                ex,
                if last { Some(&resp.body) } else { None },
                status,
                if last { resp.ip } else { None },
                if last { &mime } else { "" },
                date,
                last && truncated,
            )?;
        }
        Ok(())
    }

    /// metadata の記録（`application/warc-fields`）。
    pub fn metadata(
        &mut self,
        target: &str,
        fields: &[(String, String)],
        date: &str,
    ) -> Result<(), Event> {
        let mut body = String::new();
        for (k, v) in fields {
            body.push_str(&format!("{k}: {v}\r\n"));
        }
        let rec = record(
            RecordType::Metadata,
            date,
            "application/warc-fields",
            body.into_bytes(),
            &self.with_info(vec![(WarcHeader::TargetURI, target.to_string())]),
        )?;
        self.write_record(&rec)?;
        Ok(())
    }

    /// resource の記録（DNS の生の応答、拡張の DOM の写し）。
    pub fn resource(
        &mut self,
        uri: &str,
        content_type: &str,
        bytes: Vec<u8>,
        date: &str,
    ) -> Result<(), Event> {
        let rec = record(
            RecordType::Resource,
            date,
            content_type,
            bytes,
            &self.with_info(vec![(WarcHeader::TargetURI, uri.to_string())]),
        )?;
        self.write_record(&rec)?;
        Ok(())
    }

    /// CDXJ（行は鍵の順）。
    pub fn cdxj(&self) -> String {
        let mut lines: Vec<String> = self
            .cdx
            .iter()
            .map(|e| {
                let key = Url::parse(&e.url)
                    .map(|u| surt(&u))
                    .unwrap_or_else(|_| e.url.clone());
                let v = serde_json::json!({
                    "url": e.url,
                    "mime": e.mime,
                    "status": e.status.to_string(),
                    "digest": e.digest,
                    "length": e.length.to_string(),
                    "offset": e.offset.to_string(),
                    "filename": self.filename,
                });
                format!("{key} {} {v}", e.ts14)
            })
            .collect();
        lines.sort();
        let mut s = lines.join("\n");
        if !s.is_empty() {
            s.push('\n');
        }
        s
    }

    /// 閉じる。戻りは（パス、SHA-256、大きさ）。
    pub fn finish(mut self) -> Result<(PathBuf, Hash, u64), Event> {
        use sha2::Digest as _;
        self.file.flush().map_err(|_| sto(6))?;
        self.file.sync_all().map_err(|_| sto(6))?;
        let h: [u8; 32] = self.hasher.finalize().into();
        Ok((self.path, h, self.offset))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

fn status_of_head(head: &[u8]) -> u16 {
    let s = String::from_utf8_lossy(head);
    s.lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse().ok())
        .unwrap_or(0)
}

/// 試験と取り込みの確かめ：gzip のメンバーを順に解いて記録の見出しを返す（`WARC-Type`、`WARC-Target-URI`）。
#[cfg(test)]
pub(crate) fn list_records(path: &Path) -> Result<Vec<(String, String)>, Event> {
    use std::io::Read as _;
    let bytes = std::fs::read(path).map_err(|_| sto(7))?;
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < bytes.len() {
        // 1メンバーずつ（bufread の GzDecoder は読み終えた所で止まる）
        let mut single = flate2::bufread::GzDecoder::new(&bytes[pos..]);
        let mut member = Vec::new();
        single.read_to_end(&mut member).map_err(|_| sto(7))?;
        let consumed = bytes.len() - pos - single.into_inner().len();
        let text = String::from_utf8_lossy(&member);
        let ty = text
            .lines()
            .find_map(|l| {
                l.strip_prefix("warc-type: ")
                    .or(l.strip_prefix("WARC-Type: "))
            })
            .unwrap_or("")
            .to_string();
        let uri = text
            .lines()
            .find_map(|l| {
                l.strip_prefix("warc-target-uri: ")
                    .or(l.strip_prefix("WARC-Target-URI: "))
            })
            .unwrap_or("")
            .to_string();
        out.push((ty, uri));
        if consumed == 0 {
            break;
        }
        pos += consumed;
    }
    Ok(out)
}
