// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 試験の足場（core-case の単体の試験と app-client の L1 が共有。feature `test-support` の下）。

use std::path::{Path, PathBuf};

use core_common::hash::{hex, sha256};
use core_store::archive::{zip_write, Entry, ZipLimits};
use serde_json::json;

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
