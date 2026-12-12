// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! WACZ 1.1.1 の包みと WACZ Signing 0.1.0 の署名（第6章 2.2.1）、拡張の `.wacz` の取り込み（2.2.2）。

use std::path::{Path, PathBuf};

use base64::Engine as _;
use core_common::error::Event;
use core_net::http::Http;
use core_sign::timestamps::{Timestamps, TsaCredential};
use core_store::archive::{zip_read, zip_write, zip_write_paths, Entry, ZipLimits};
use core_store::jws::RecordSigner;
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

/// 身元の JWS の本文の形の名（dev/schemas の `nrsd.wacz_identity.1.json`）。
pub const IDENTITY_SCHEMA: &str = "nrsd.wacz_identity/1";

/// `datapackage-digest.json` の `signedData`：WACZ Signing 0.1.0 の anonymous の形の欄だけ（段1設計 決め52 (a)）。
/// 署名は WACZ ごとの P-384 の鍵で `hash` の字に付けた r‖s（ArchiveWeb.page と同じ形で、ReplayWeb.page が確かめる）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedData {
    pub hash: String,
    pub created: String,
    pub software: String,
    pub version: String,
    pub signature: String,
    #[serde(rename = "publicKey")]
    pub public_key: String,
}

/// flattened の JWS（RFC 7515 7.2.2。第1章 8.3）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlattenedJws {
    /// 本文（JCS の出力）の base64url。
    pub payload: String,
    pub protected: String,
    pub signature: String,
}

/// 利用者の身元と時刻（digest の根の独自の欄 `identitySignature`。段1設計 決め52 (b)）：`signedData` の `hash`・
/// `publicKey`・`created` を本文に入れた JWS と、その `signature` の字に付けた時刻証明。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdentitySignature {
    pub jws: FlattenedJws,
    /// TSA の応答（TimeStampResp）の DER の base64。時刻証明が取れなければ欄ごと無い。
    #[serde(
        rename = "timeSignature",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub time_signature: Option<String>,
    /// TSA の証明書の PEM。
    #[serde(
        rename = "timestampCert",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub timestamp_cert: Option<String>,
}

/// 署名する者（連鎖の行と同じ署名者、TSA）。
pub struct WaczSigner<'a> {
    /// 利用者の署名用の鍵と証明書で JWS を作る（連鎖の行と同じ。第1章 8.3）。
    pub record_signer: &'a dyn RecordSigner,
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

/// WACZ ごとの P-384 の鍵（段1設計 決め52 (a)。署名の後に捨てる。鍵は Drop で消える）。種は OS の乱数（他の鍵の作りと
/// 同じ。範囲の外の種は引き直す）。
fn ephemeral_p384() -> p384::ecdsa::SigningKey {
    loop {
        let mut seed = [0u8; 48];
        getrandom::fill(&mut seed).expect("OS の乱数");
        let key = p384::ecdsa::SigningKey::from_slice(&seed);
        seed.fill(0);
        if let Ok(k) = key {
            return k;
        }
    }
}

impl WaczSigner<'_> {
    /// (a) `hash` の文字列（`sha256:<16進>`）の UTF-8 に、使い捨ての P-384 の鍵で ECDSA（SHA-256）の署名をする。
    /// (b) `hash`・`publicKey`・`created` を本文にした JWS を利用者の署名者で付け、その `signature` の字に時刻証明を付ける。
    pub fn sign(
        &self,
        hash: &str,
        created: &str,
    ) -> Result<(SignedData, IdentitySignature), Event> {
        use p384::ecdsa::signature::hazmat::PrehashSigner as _;
        use p384::pkcs8::EncodePublicKey as _;
        use sha2::Digest as _;
        let (signature, public_key) = {
            let key = ephemeral_p384();
            let sig: p384::ecdsa::Signature = key
                .sign_prehash(&sha2::Sha256::digest(hash.as_bytes()))
                .expect("P-384 の署名");
            let spki = key
                .verifying_key()
                .to_public_key_der()
                .expect("P-384 の公開鍵");
            (b64(&sig.to_bytes()), b64(spki.as_bytes()))
        };
        let payload = core_store::jcs::canonicalize(&json!({
            "schema": IDENTITY_SCHEMA,
            "hash": hash,
            "publicKey": public_key,
            "created": created,
        }))
        .map_err(|_| sto(6))?;
        let jws = self.record_signer.sign(&payload)?;
        let (time_signature, timestamp_cert) = match self.http {
            Some(http) if !self.tsa_set.is_empty() => {
                match self
                    .timestamps
                    .timestamp(http, jws.signature.as_bytes(), self.tsa_set)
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
        Ok((
            SignedData {
                hash: hash.to_string(),
                created: created.to_string(),
                software: self.software.clone(),
                version: SIGNING_VERSION.to_string(),
                signature,
                public_key,
            },
            IdentitySignature {
                jws: FlattenedJws {
                    payload: base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&payload),
                    protected: jws.protected,
                    signature: jws.signature,
                },
                time_signature,
                timestamp_cert,
            },
        ))
    }
}

/// `signedData` の署名の確かめ（公開鍵は `publicKey` の P-384 の SPKI、署名は r‖s、`hash` の字の SHA-256）。
#[cfg(test)]
pub(crate) fn verify_signed_data(sd: &SignedData) -> Result<(), Event> {
    use p384::ecdsa::signature::hazmat::PrehashVerifier as _;
    use p384::pkcs8::DecodePublicKey as _;
    use sha2::Digest as _;
    let spki = base64::engine::general_purpose::STANDARD
        .decode(&sd.public_key)
        .map_err(|_| cas(4))?;
    let key = p384::ecdsa::VerifyingKey::from_public_key_der(&spki).map_err(|_| cas(4))?;
    let raw = base64::engine::general_purpose::STANDARD
        .decode(&sd.signature)
        .map_err(|_| cas(4))?;
    let sig = p384::ecdsa::Signature::from_slice(&raw).map_err(|_| cas(4))?;
    key.verify_prehash(&sha2::Sha256::digest(sd.hash.as_bytes()), &sig)
        .map_err(|_| cas(4))
}

/// digest の `identitySignature` の確かめ：JWS を連鎖の行と同じ規則（core-store の `jws::verify`）で確かめ、本文の
/// `hash`・`publicKey`・`created` が `signedData` と同じであること。戻りは JWS の見出し。
#[cfg(test)]
pub(crate) fn verify_identity(digest: &Value) -> Result<core_store::jws::ProtectedHeader, Event> {
    let sd: SignedData =
        serde_json::from_value(digest["signedData"].clone()).map_err(|_| cas(4))?;
    let id: IdentitySignature =
        serde_json::from_value(digest["identitySignature"].clone()).map_err(|_| cas(4))?;
    let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(&id.jws.payload)
        .map_err(|_| cas(4))?;
    let header = core_store::jws::verify(
        &core_store::jws::Jws {
            protected: id.jws.protected.clone(),
            signature: id.jws.signature.clone(),
        },
        &payload,
    )?;
    let body: Value = serde_json::from_slice(&payload).map_err(|_| cas(4))?;
    core_store::schema::Schema::new().validate(IDENTITY_SCHEMA, &body)?;
    let same = body["schema"] == IDENTITY_SCHEMA
        && body["hash"] == sd.hash.as_str()
        && body["publicKey"] == sd.public_key.as_str()
        && body["created"] == sd.created.as_str();
    if same {
        Ok(header)
    } else {
        Err(cas(4))
    }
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
    let (sd, identity) = signer.sign(&hash, &parts.created)?;
    let digest = json!({"path": "datapackage.json", "hash": hash, "signedData": sd, "identitySignature": identity});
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

/// 拡張の `.wacz` を確かめ、署名を付け直して `evidence/` に置く（B-182）。`signedData` の `created` は拡張の
/// `datapackage.json` の `created`（py-wacz は2つの一致を見る。受け取った時刻は身元の JWS の `iat` と時刻証明が持つ。
/// 段1設計 決め52）。
pub fn import(
    path: &Path,
    evidence_dir: &Path,
    app_version: &str,
    signer: &WaczSigner<'_>,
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
    let created = dp
        .get("created")
        .and_then(|c| c.as_str())
        .ok_or_else(|| cas(4))?;
    let (sd, identity) = signer.sign(&dp_hash, created)?;
    let mut new_digest = json!({"path": "datapackage.json", "hash": dp_hash, "signedData": sd, "identitySignature": identity});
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
