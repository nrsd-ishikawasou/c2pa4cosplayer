// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 試験の足場（core-case の単体の試験と app-client の L1 が共有。feature `test-support` の下）。

use std::path::{Path, PathBuf};

use core_common::hash::{hex, sha256};
use core_store::archive::{zip_write, Entry, ZipLimits};
use serde_json::json;

/// 試験のごみ箱：試験の場所の中のフォルダーへ移す（利用者の本物のごみ箱に触らない。段1設計 決め54）。同じ名があれば
/// 後ろに番号を付ける。
pub struct DirTrash(pub PathBuf);

impl crate::TrashBin for DirTrash {
    fn trash(&self, path: &Path) -> Result<(), String> {
        std::fs::create_dir_all(&self.0).map_err(|e| e.to_string())?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "trashed".into());
        let mut dest = self.0.join(&name);
        let mut n = 1;
        while dest.exists() {
            dest = self.0.join(format!("{name}.{n}"));
            n += 1;
        }
        std::fs::rename(path, &dest).map_err(|e| e.to_string())
    }
}

/// 試験のごみ箱：いつも移せない（ごみ箱の無い環境の代わり。段1設計 決め55）。
pub struct FailTrash;

impl crate::TrashBin for FailTrash {
    fn trash(&self, _path: &Path) -> Result<(), String> {
        Err("no trash in this test".into())
    }
}

pub fn fake_extension_wacz(dir: &Path, software: &str, tamper: bool) -> PathBuf {
    let warc = b"WARC/1.1\r\nWARC-Type: warcinfo\r\n\r\n".to_vec();
    let pages = "{\"format\": \"json-pages-1.0\", \"id\": \"pages\", \"title\": \"All Pages\"}\n{\"url\": \"https://site.test/p\", \"ts\": \"2026-10-03T00:00:00Z\"}\n".to_string();
    let res = |p: &str, b: &[u8]| json!({"name": p.rsplit('/').next().unwrap(), "path": p, "hash": format!("sha256:{}", hex(&sha256(b))), "bytes": b.len()});
    let dp = json!({"profile": "data-package", "wacz_version": "1.1.1", "software": software, "created": "2026-10-03T00:00:00Z",
        "resources": [res("archive/data.warc.gz", &warc), res("pages/pages.jsonl", pages.as_bytes())]});
    let dp_bytes = serde_json::to_vec(&dp).unwrap();
    let mut hash = format!("sha256:{}", hex(&sha256(&dp_bytes)));
    if tamper {
        hash = format!("sha256:{}", "0".repeat(64));
    }
    let digest = json!({"path": "datapackage.json", "hash": hash, "signedData": {}});
    let p = dir.join("ext.wacz");
    zip_write(
        &p,
        &[
            Entry {
                path: "archive/data.warc.gz".into(),
                bytes: warc,
            },
            Entry {
                path: "pages/pages.jsonl".into(),
                bytes: pages.into_bytes(),
            },
            Entry {
                path: "datapackage.json".into(),
                bytes: dp_bytes,
            },
            Entry {
                path: "datapackage-digest.json".into(),
                bytes: serde_json::to_vec(&digest).unwrap(),
            },
        ],
        ZipLimits {
            max_entries: 10,
            max_total_bytes: 1 << 20,
        },
    )
    .unwrap();
    p
}
