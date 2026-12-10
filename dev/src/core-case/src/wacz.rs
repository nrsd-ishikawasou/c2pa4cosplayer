// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! WACZ 1.1.1 の包みと WACZ Signing 0.1.0 の署名（第6章 2.2.1）、拡張の `.wacz` の取り込み（2.2.2）。

use std::path::{Path, PathBuf};

use base64::Engine as _;
use core_common::error::Event;
use core_identity::keystore::Keystore;
use core_net::http::Http;
use core_sign::timestamps::{Timestamps, TsaCredential};
use core_store::archive::{zip_read, zip_write, zip_write_paths, Entry, ZipLimits};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::model::ExtensionInfo;
use crate::{cas, sto, COMPAT_YAML, WACZ_MAX_BYTES, WACZ_MAX_ENTRIES};
use core_common::hash::{hex, sha256};

pub const WACZ_VERSION: &str = "1.1.1";
pub const SIGNING_VERSION: &str = "0.1.0";

fn b64(b: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(b)
}

/// `datapackage-digest.json` の `signedData`（anonymous の形に時刻証明を足したもの）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedData {
    pub hash: String,
    pub created: String,
    pub software: String,
    pub version: String,
    pub signature: String,
    #[serde(rename = "publicKey")]
    pub public_key: String,
    #[serde(
        rename = "timeSignature",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub time_signature: Option<String>,
    #[serde(
        rename = "timestampCert",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub timestamp_cert: Option<String>,
}

/// 署名する者（署名用の鍵と証明書、TSA）。
pub struct WaczSigner<'a> {
    pub keystore: &'a Keystore,
    pub signing_cert_der: &'a [u8],
    pub http: Option<&'a Http>,
    pub tsa_set: &'a [TsaCredential],
    /// 時計を持つ時刻証明の口（core-sign の段1設計 決め25）。
    pub timestamps: &'a Timestamps,
    pub software: String,
}

fn pem(label: &str, der: &[u8]) -> String {
    let b = b64(der);
    let mut s = format!("-----BEGIN {label}-----\n");
    for chunk in b.as_bytes().chunks(64) {
        s.push_str(std::str::from_utf8(chunk).unwrap_or(""));
        s.push('\n');
    }
    s.push_str(&format!("-----END {label}-----\n"));
    s
}

impl WaczSigner<'_> {
    /// `hash` の文字列（`sha256:<16進>`）に ECDSA P-256・SHA-256 で署名し、署名の文字列に時刻証明を付ける。
    pub fn sign(&self, hash: &str, created: &str) -> Result<SignedData, Event> {
        use p256::ecdsa::signature::Signer as _;
        use p256::pkcs8::DecodePrivateKey as _;
        let signature = self.keystore.with_signing_key(|k| {
            let key = p256::ecdsa::SigningKey::from_pkcs8_der(k)
                .map_err(|_| Event::new(core_common::error::Category::AUT, 2))?;
            let sig: p256::ecdsa::Signature = key.sign(hash.as_bytes());
            Ok(b64(sig.to_der().as_bytes()))
        })?;
        let public_key = b64(&core_store::jws::spki_der_of(self.signing_cert_der)?);
        let (time_signature, timestamp_cert) = match self.http {
            Some(http) if !self.tsa_set.is_empty() => {
                match self
                    .timestamps
                    .timestamp(http, signature.as_bytes(), self.tsa_set)
                {
                    Ok(resps) => {
                        let r = &resps[0];
                        (
                            Some(b64(&r.response_der)),
                            Some(pem("CERTIFICATE", &r.info.tsa_cert)),
                        )
                    }
                    Err(_) => (None, None),
                }
            }
            _ => (None, None),
        };
        Ok(SignedData {
            hash: hash.to_string(),
            created: created.to_string(),
            software: self.software.clone(),
            version: SIGNING_VERSION.to_string(),
            signature,
            public_key,
            time_signature,
            timestamp_cert,
        })
    }
}

/// 署名の確かめ（公開鍵は `publicKey`）。
#[cfg(test)]
pub(crate) fn verify_signed_data(sd: &SignedData) -> Result<(), Event> {
    use p256::ecdsa::signature::Verifier as _;
    let spki = base64::engine::general_purpose::STANDARD
        .decode(&sd.public_key)
        .map_err(|_| cas(4))?;
    let key = {
        use p256::pkcs8::DecodePublicKey as _;
        p256::ecdsa::VerifyingKey::from_public_key_der(&spki).map_err(|_| cas(4))?
    };
    let sig_der = base64::engine::general_purpose::STANDARD
        .decode(&sd.signature)
        .map_err(|_| cas(4))?;
    let sig = p256::ecdsa::Signature::from_der(&sig_der).map_err(|_| cas(4))?;
    key.verify(sd.hash.as_bytes(), &sig).map_err(|_| cas(4))
}

/// 包みの材料。
pub struct WaczParts {
    /// 一時の WARC（`archive/<warc_name>` に入る）。
    pub warc_path: PathBuf,
    pub warc_name: String,
    pub cdxj: String,
    /// `pages/pages.jsonl` の行（`url`、`ts`、`title`）。
    pub pages: Vec<(String, String, Option<String>)>,
    /// `screenshots/<名前>` に入れるファイル。
    pub screenshots: Vec<(String, PathBuf)>,
    pub main_url: String,
    pub created: String,
}

/// 包みの結果。
#[derive(Clone, Debug)]
pub struct Packed {
    pub path: PathBuf,
    pub sha256: String,
    pub size: u64,
    /// `resources[]` の（path、sha256、bytes）。
    pub resources: Vec<(String, String, u64)>,
}

fn resource(path: &str, bytes: &[u8]) -> Value {
    let name = path.rsplit('/').next().unwrap_or(path);
    json!({"name": name, "path": path, "hash": format!("sha256:{}", hex(&sha256(bytes))), "bytes": bytes.len()})
}

/// 第6章 2.2.1 の WACZ を `evidence/` に作る。`work_dir` は一時の置き場（中を消す）。
pub fn pack(
    parts: &WaczParts,
    work_dir: &Path,
    evidence_dir: &Path,
    software: &str,
    signer: &WaczSigner<'_>,
) -> Result<Packed, Event> {
    std::fs::create_dir_all(work_dir).map_err(|_| sto(6))?;
    let mut sources: Vec<(String, PathBuf)> = Vec::new();
    let mut resources: Vec<Value> = Vec::new();
    let mut res_list: Vec<(String, String, u64)> = Vec::new();
    // archive
    let warc_bytes_sha = core_common::hash::sha256_file(&parts.warc_path).map_err(|_| sto(7))?;
    let warc_len = std::fs::metadata(&parts.warc_path)
        .map_err(|_| sto(7))?
        .len();
    let archive_path = format!("archive/{}", parts.warc_name);
    resources.push(json!({"name": parts.warc_name, "path": archive_path, "hash": format!("sha256:{}", hex(&warc_bytes_sha)), "bytes": warc_len}));
    res_list.push((archive_path.clone(), hex(&warc_bytes_sha), warc_len));
    sources.push((archive_path, parts.warc_path.clone()));
    // indexes
    let idx = work_dir.join("index.cdx");
    std::fs::write(&idx, parts.cdxj.as_bytes()).map_err(|_| sto(6))?;
    resources.push(resource("indexes/index.cdx", parts.cdxj.as_bytes()));
    res_list.push((
        "indexes/index.cdx".into(),
        hex(&sha256(parts.cdxj.as_bytes())),
        parts.cdxj.len() as u64,
    ));
    sources.push(("indexes/index.cdx".into(), idx));
    // pages
    let mut pages =
        String::from(r#"{"format": "json-pages-1.0", "id": "pages", "title": "All Pages"}"#);
    pages.push('\n');
    for (url, ts, title) in &parts.pages {
        let mut v = json!({"id": uuid::Uuid::now_v7().to_string(), "url": url, "ts": ts});
        if let Some(t) = title {
            v["title"] = Value::String(t.clone());
        }
        pages.push_str(&v.to_string());
        pages.push('\n');
    }
    let pp = work_dir.join("pages.jsonl");
    std::fs::write(&pp, pages.as_bytes()).map_err(|_| sto(6))?;
    resources.push(resource("pages/pages.jsonl", pages.as_bytes()));
    res_list.push((
        "pages/pages.jsonl".into(),
        hex(&sha256(pages.as_bytes())),
        pages.len() as u64,
    ));
    sources.push(("pages/pages.jsonl".into(), pp));
    // screenshots
    for (name, p) in &parts.screenshots {
        let h = core_common::hash::sha256_file(p).map_err(|_| sto(7))?;
        let len = std::fs::metadata(p).map_err(|_| sto(7))?.len();
        let path = format!("screenshots/{name}");
        resources.push(json!({"name": name, "path": path, "hash": format!("sha256:{}", hex(&h)), "bytes": len}));
        res_list.push((path.clone(), hex(&h), len));
        sources.push((path, p.clone()));
    }
    let dp = json!({
        "profile": "data-package",
        "wacz_version": WACZ_VERSION,
        "title": parts.main_url,
        "created": parts.created,
        "modified": parts.created,
        "software": software,
        "mainPageUrl": parts.main_url,
        "mainPageDate": parts.created,
        "resources": resources,
    });
    let dp_bytes = serde_json::to_vec_pretty(&dp).map_err(|_| sto(6))?;
    let dp_path = work_dir.join("datapackage.json");
    std::fs::write(&dp_path, &dp_bytes).map_err(|_| sto(6))?;
    sources.push(("datapackage.json".into(), dp_path));
    let hash = format!("sha256:{}", hex(&sha256(&dp_bytes)));
    let sd = signer.sign(&hash, &parts.created)?;
    let digest = json!({"path": "datapackage.json", "hash": hash, "signedData": sd});
    let dg_path = work_dir.join("datapackage-digest.json");
    std::fs::write(
        &dg_path,
        serde_json::to_vec_pretty(&digest).map_err(|_| sto(6))?,
    )
    .map_err(|_| sto(6))?;
    sources.push(("datapackage-digest.json".into(), dg_path));
    std::fs::create_dir_all(evidence_dir).map_err(|_| sto(6))?;
    let tmp_out = evidence_dir.join(format!(".{}.wacz.tmp", uuid::Uuid::now_v7()));
    zip_write_paths(
        &tmp_out,
        &sources,
        ZipLimits {
            max_entries: 1000,
            max_total_bytes: crate::EVIDENCE_LIMIT,
        },
    )?;
    let sha = hex(&core_common::hash::sha256_file(&tmp_out).map_err(|_| sto(7))?);
    let size = std::fs::metadata(&tmp_out).map_err(|_| sto(7))?.len();
    let final_path = evidence_dir.join(format!("{sha}.wacz"));
    std::fs::rename(&tmp_out, &final_path).map_err(|_| sto(6))?;
    let _ = std::fs::remove_dir_all(work_dir);
    Ok(Packed {
        path: final_path,
        sha256: sha,
        size,
        resources: res_list,
    })
}

/// `dev/compat.yaml` の1行。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompatRow {
    pub extension_major: u32,
    pub app_min: String,
    pub wacz_version: String,
    pub software: String,
}

/// 小さな YAML（`- key: value` の列挙）を読む。
pub(crate) fn compat_rows(text: &str) -> Vec<CompatRow> {
    let mut rows = Vec::new();
    let mut cur: Option<CompatRow> = None;
    for line in text.lines() {
        let l = line.trim_end();
        if l.trim_start().starts_with('#') || l.trim().is_empty() {
            continue;
        }
        let (is_new, rest) = match l.trim_start().strip_prefix("- ") {
            Some(r) => (true, r),
            None => (false, l.trim_start()),
        };
        if is_new {
            if let Some(c) = cur.take() {
                rows.push(c);
            }
            cur = Some(CompatRow {
                extension_major: 0,
                app_min: String::new(),
                wacz_version: String::new(),
                software: String::new(),
            });
        }
        let Some((k, v)) = rest.split_once(':') else {
            continue;
        };
        let v = v.trim().trim_matches('"').to_string();
        if let Some(c) = cur.as_mut() {
            match k.trim() {
                "extension_major" => c.extension_major = v.parse().unwrap_or(0),
                "app_min" => c.app_min = v,
                "wacz_version" => c.wacz_version = v,
                "software" => c.software = v,
                _ => {}
            }
        }
    }
    if let Some(c) = cur {
        rows.push(c);
    }
    rows
}

fn semver_le(a: &str, b: &str) -> bool {
    let p = |s: &str| -> Vec<u64> {
        s.split('-')
            .next()
            .unwrap_or("")
            .split('.')
            .map(|x| x.parse().unwrap_or(0))
            .collect()
    };
    p(a) <= p(b)
}

/// `software`（`nrsd-capture/<版>[ (<ブラウザー>)]`）と `wacz_version` を表に当てる。通れば（拡張の主の版、ブラウザー）。
pub(crate) fn check_compat(
    software: &str,
    wacz_version: &str,
    app_version: &str,
    rows: &[CompatRow],
) -> Result<(u32, Option<String>), Event> {
    let (name_ver, browser) = match software.split_once(" (") {
        Some((a, b)) => (a.trim(), Some(b.trim_end_matches(')').to_string())),
        None => (software.trim(), None),
    };
    let Some((name, ver)) = name_ver.split_once('/') else {
        return Err(cas(4));
    };
    let major: u32 = ver
        .split('.')
        .next()
        .and_then(|m| m.parse().ok())
        .unwrap_or(0);
    let ok = rows.iter().any(|r| {
        r.software == name
            && r.extension_major == major
            && r.wacz_version == wacz_version
            && semver_le(&r.app_min, app_version)
    });
    if ok {
        Ok((major, browser))
    } else if rows.iter().any(|r| r.software == name) {
        Err(cas(3))
    } else {
        Err(cas(4))
    }
}

/// 取り込みの結果。
#[derive(Clone, Debug)]
pub struct Imported {
    pub path: PathBuf,
    pub sha256: String,
    pub size: u64,
    pub extension: ExtensionInfo,
    pub resources: Vec<(String, String, u64)>,
    /// 記録の頁の URL（`datapackage.json` の `mainPageUrl`。WACZ 1.1.1 の任意の欄。記録には書かない。段1設計 決め41）。
    pub main_page_url: Option<String>,
}

/// 拡張の `.wacz` を確かめ、署名を付け直して `evidence/` に置く（B-182）。
pub fn import(
    path: &Path,
    evidence_dir: &Path,
    app_version: &str,
    signer: &WaczSigner<'_>,
    created: &str,
) -> Result<Imported, Event> {
    let entries = zip_read(
        path,
        ZipLimits {
            max_entries: WACZ_MAX_ENTRIES,
            max_total_bytes: WACZ_MAX_BYTES,
        },
    )?;
    let find = |p: &str| entries.iter().find(|e| e.path == p);
    let dp_entry = find("datapackage.json").ok_or_else(|| cas(4))?;
    let dp: Value = serde_json::from_slice(&dp_entry.bytes).map_err(|_| cas(4))?;
    let digest_entry = find("datapackage-digest.json").ok_or_else(|| cas(4))?;
    let digest: Value = serde_json::from_slice(&digest_entry.bytes).map_err(|_| cas(4))?;
    let dp_hash = format!("sha256:{}", hex(&sha256(&dp_entry.bytes)));
    if digest.get("hash").and_then(|h| h.as_str()) != Some(dp_hash.as_str()) {
        return Err(cas(4));
    }
    let software = dp.get("software").and_then(|s| s.as_str()).unwrap_or("");
    let wacz_version = dp
        .get("wacz_version")
        .and_then(|s| s.as_str())
        .unwrap_or("");
    let (_, browser) = check_compat(
        software,
        wacz_version,
        app_version,
        &compat_rows(COMPAT_YAML),
    )?;
    let mut resources = Vec::new();
    let mut page_ts = Vec::new();
    for r in dp
        .get("resources")
        .and_then(|r| r.as_array())
        .ok_or_else(|| cas(4))?
    {
        let p = r
            .get("path")
            .and_then(|p| p.as_str())
            .ok_or_else(|| cas(4))?;
        let h = r
            .get("hash")
            .and_then(|h| h.as_str())
            .ok_or_else(|| cas(4))?;
        let e = find(p).ok_or_else(|| cas(4))?;
        let actual = format!("sha256:{}", hex(&sha256(&e.bytes)));
        if actual != h {
            return Err(cas(4));
        }
        resources.push((p.to_string(), actual[7..].to_string(), e.bytes.len() as u64));
        if p == "pages/pages.jsonl" {
            for line in String::from_utf8_lossy(&e.bytes).lines().skip(1) {
                if let Ok(v) = serde_json::from_str::<Value>(line) {
                    if let Some(ts) = v.get("ts").and_then(|t| t.as_str()) {
                        page_ts.push(ts.to_string());
                    }
                }
            }
        }
    }
    if !resources.iter().any(|(p, _, _)| p.starts_with("archive/")) {
        return Err(cas(4));
    }
    // 署名を付け直す
    let sd = signer.sign(&dp_hash, created)?;
    let mut new_digest = json!({"path": "datapackage.json", "hash": dp_hash, "signedData": sd});
    if let Some(old) = digest.get("signedData") {
        if old.as_object().is_some_and(|o| !o.is_empty()) {
            new_digest["extensionSignedData"] = old.clone();
        }
    }
    let mut out_entries: Vec<Entry> = entries
        .iter()
        .filter(|e| e.path != "datapackage-digest.json")
        .cloned()
        .collect();
    out_entries.push(Entry {
        path: "datapackage-digest.json".into(),
        bytes: serde_json::to_vec_pretty(&new_digest).map_err(|_| sto(6))?,
    });
    std::fs::create_dir_all(evidence_dir).map_err(|_| sto(6))?;
    let tmp_out = evidence_dir.join(format!(".{}.wacz.tmp", uuid::Uuid::now_v7()));
    zip_write(
        &tmp_out,
        &out_entries,
        ZipLimits {
            max_entries: WACZ_MAX_ENTRIES + 1,
            max_total_bytes: WACZ_MAX_BYTES + 1024 * 1024,
        },
    )?;
    let sha = hex(&core_common::hash::sha256_file(&tmp_out).map_err(|_| sto(7))?);
    let size = std::fs::metadata(&tmp_out).map_err(|_| sto(7))?.len();
    let final_path = evidence_dir.join(format!("{sha}.wacz"));
    std::fs::rename(&tmp_out, &final_path).map_err(|_| sto(6))?;
    Ok(Imported {
        path: final_path,
        sha256: sha,
        size,
        extension: ExtensionInfo {
            software: software.to_string(),
            wacz_version: wacz_version.to_string(),
            browser,
            created: dp
                .get("created")
                .and_then(|c| c.as_str())
                .map(|s| s.to_string()),
            page_ts,
        },
        resources,
        main_page_url: dp
            .get("mainPageUrl")
            .and_then(|u| u.as_str())
            .map(|s| s.to_string()),
    })
}

/// 包みの中の `datapackage-digest.json` を読む（試験と確かめ）。
#[cfg(test)]
pub(crate) fn read_digest(path: &Path) -> Result<Value, Event> {
    let entries = zip_read(
        path,
        ZipLimits {
            max_entries: 2000,
            max_total_bytes: crate::EVIDENCE_LIMIT,
        },
    )?;
    let e = entries
        .iter()
        .find(|e| e.path == "datapackage-digest.json")
        .ok_or_else(|| cas(4))?;
    serde_json::from_slice(&e.bytes).map_err(|_| cas(4))
}
