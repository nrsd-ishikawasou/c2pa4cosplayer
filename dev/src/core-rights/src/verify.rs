// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-122：同封文書の書き換えの検出（第5章 3.4。段1設計 11）。

use std::path::Path;

use core_common::Hash;
use core_store::jws::{self, CertDer, Jws};

use crate::enclosure::{parse_errata, PREFIX};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErrataVerdict {
    /// 署名が正しく、個人のルートが画像の `x5chain` のルートと一致し、元のハッシュが一覧にある。
    Legitimate,
    /// 理由つき。
    NotLegitimate(Vec<String>),
    Unsigned,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VerifyReport {
    pub matched: Vec<String>,
    pub mismatched: Vec<String>,
    /// 一覧にあって無い。
    pub missing: Vec<String>,
    /// 一覧に無い（訂正版を除く）。
    pub extra: Vec<String>,
    pub errata: Vec<(String, ErrataVerdict)>,
}

pub struct EnclosureVerifier;

impl EnclosureVerifier {
    pub fn verify(
        folder: &Path,
        manifest_hashes: &[(String, Hash)],
        image_root: Option<&CertDer>,
    ) -> VerifyReport {
        let mut report = VerifyReport::default();
        let mut names: Vec<String> = std::fs::read_dir(folder)
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .filter(|e| e.path().is_file())
                    .filter_map(|e| e.file_name().to_str().map(|s| s.to_string()))
                    .filter(|n| n.starts_with(PREFIX))
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        for (name, h) in manifest_hashes {
            match std::fs::read(folder.join(name)) {
                Ok(b) if core_hash::sha256::sha256_bytes(&b) == *h => {
                    report.matched.push(name.clone())
                }
                Ok(_) => report.mismatched.push(name.clone()),
                Err(_) => report.missing.push(name.clone()),
            }
        }
        for name in names {
            if manifest_hashes.iter().any(|(n, _)| *n == name) {
                continue;
            }
            if name.ends_with(".sig") {
                continue;
            }
            if name.starts_with("00_RIGHTS_ERRATA") && name.ends_with(".txt") {
                let verdict = Self::errata_verdict(folder, &name, manifest_hashes, image_root);
                report.errata.push((name, verdict));
            } else {
                report.extra.push(name);
            }
        }
        report
    }

    fn errata_verdict(
        folder: &Path,
        name: &str,
        manifest_hashes: &[(String, Hash)],
        image_root: Option<&CertDer>,
    ) -> ErrataVerdict {
        let Ok(text) = std::fs::read(folder.join(name)) else {
            return ErrataVerdict::NotLegitimate(vec!["unreadable".into()]);
        };
        let Ok(sig) = std::fs::read(folder.join(format!("{name}.sig"))) else {
            return ErrataVerdict::Unsigned;
        };
        let mut reasons = Vec::new();
        let jws: Option<Jws> = serde_json::from_slice(&sig).ok();
        let header = jws.as_ref().and_then(|j| jws::verify(j, &text).ok());
        match &header {
            None => reasons.push("signature".to_string()),
            Some(h) => match (jws::x5c_der(h).ok(), image_root) {
                (Some(certs), Some(root)) if certs.len() >= 2 && &certs[1] == root => {}
                (_, None) => reasons.push("no image root".to_string()),
                _ => reasons.push("root".to_string()),
            },
        }
        let parsed = parse_errata(&String::from_utf8_lossy(&text));
        if parsed.originals.is_empty() {
            reasons.push("no original hash".to_string());
        }
        for (file, hex) in &parsed.originals {
            let ok = manifest_hashes
                .iter()
                .any(|(n, h)| n == file && core_hash::sha256::hex(h) == *hex);
            if !ok {
                reasons.push(format!("original {file}"));
            }
        }
        if reasons.is_empty() {
            ErrataVerdict::Legitimate
        } else {
            ErrataVerdict::NotLegitimate(reasons)
        }
    }
}
