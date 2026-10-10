// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 試験ベクトル（B-322：同じ計算と同じ試験ベクトル。第11章 8.1）。
//! `dev/schemas/vectors/notice-code.json`・`certs.json`（P-13 の置き場。第11章 7「JSON Schema と試験ベクトル `dev/schemas/`」）は固定の物（Rust の試験が値を確かめる）を写す。
//! `site/vectors/deed.json` は core-rights の `offer`・`Deed::deed` で作る（JavaScript の試験が同じ表を出すことを確かめる）。

use std::collections::BTreeMap;
use std::path::Path;

use core_common::ids::{NoticeCode, WorkId};
use core_ref::{FileEntry, Index, RefBundle};
use core_rights::{Deed, Holder, PermittedScope};
use serde_json::{json, Value};

use crate::sources::Sources;
use crate::{Output, Result, LANGS};

/// 全部の許可範囲（P1・P2 × A の部分集合）。
pub fn all_scopes() -> Vec<String> {
    let mut v = Vec::new();
    for base in ["P1", "P2"] {
        for mask in 0..8u8 {
            let mut s = base.to_string();
            for (i, a) in ["A1", "A2", "A3"].iter().enumerate() {
                if mask & (1 << i) != 0 {
                    s.push('+');
                    s.push_str(a);
                }
            }
            v.push(s);
        }
    }
    v
}

/// `scope.<言語>.md` だけを持つ包み（一時の場所）。
pub fn scope_bundle(src: &Sources) -> Result<(RefBundle, std::path::PathBuf)> {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("refbuild-scope-{}-{t}", std::process::id()));
    std::fs::create_dir_all(dir.join("texts")).map_err(|e| e.to_string())?;
    let mut files = Vec::new();
    for l in LANGS {
        let p = format!("texts/scope.{l}.md");
        let body = &src.scope_md[l];
        std::fs::write(dir.join(&p), body).map_err(|e| e.to_string())?;
        files.push(FileEntry {
            path: p,
            size_raw: body.len() as u64,
            size_zstd: body.len() as u64,
            budget: 1024 * 1024,
        });
    }
    let index = Index {
        schema: "nrsd.reference/1".into(),
        version: 1,
        issued_at: "2026-01-01T00:00:00Z".into(),
        files,
        corrections: Vec::new(),
        attestation: None,
    };
    std::fs::write(
        dir.join("index.json"),
        serde_json::to_vec(&index).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let b = RefBundle::open(&dir).map_err(|e| format!("scope bundle: {e:?}"))?;
    Ok((b, dir))
}

/// 固定の申し出る者と対象（試験ベクトル用。決定的）。
pub fn fixed_holder() -> Holder {
    Holder {
        handle: "sample_cos".into(),
        notice_code: NoticeCode::from_spki_der(b"c2pa4cosplayer deed vector"),
        accounts: vec![url::Url::parse("https://x.com/sample_cos").expect("url")],
        grantor: None,
        co_rights_holder: None,
    }
}
pub fn fixed_batch() -> uuid::Uuid {
    uuid::Uuid::parse_str("01900000-0000-7000-8000-000000000001").expect("uuid")
}
pub fn fixed_works() -> Vec<WorkId> {
    vec![WorkId::from_bits(0x1234_5678_9abc), WorkId::from_bits(42)]
}

pub fn deed_vectors(src: &Sources) -> Result<Value> {
    let (bundle, dir) = scope_bundle(src)?;
    let holder = fixed_holder();
    let batch = fixed_batch();
    let works = fixed_works();
    let mut cases = Vec::new();
    for s in all_scopes() {
        let scope = PermittedScope::parse(&s).map_err(|e| format!("{s}: {e:?}"))?;
        let offer = core_rights::odrl::offer(&scope, &batch, &holder, &works);
        let mut deed = BTreeMap::new();
        for l in LANGS {
            let t = Deed::deed(&scope, l, &bundle).map_err(|e| format!("deed {s} {l}: {e:?}"))?;
            deed.insert(
                l.to_string(),
                json!({"can": t.can, "conditions": t.conditions, "cannot": t.cannot}),
            );
        }
        cases.push(json!({"scope": s, "offer": offer, "deed": deed}));
    }
    let _ = std::fs::remove_dir_all(dir);
    Ok(json!({
        "schema": "nrsd.vectors.deed/1",
        "note": "ODRL offer (core-rights odrl::offer) and the Deed table (core-rights Deed::deed) for every permitted scope; verify.js must produce the same table from nrsd:scope and texts/scope.<lang>.md.",
        "cases": cases,
    }))
}

pub fn write_vectors(root: &Path, src: &Sources, out: &mut Output) -> Result<()> {
    for name in ["notice-code.json", "certs.json"] {
        let p = root.join("dev/schemas/vectors").join(name);
        let bytes = std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        out.insert(format!("vectors/{name}"), bytes);
    }
    let deed = deed_vectors(src)?;
    let mut text = serde_json::to_string_pretty(&deed).map_err(|e| e.to_string())?;
    text.push('\n');
    out.insert("vectors/deed.json".into(), text.into_bytes());
    Ok(())
}
