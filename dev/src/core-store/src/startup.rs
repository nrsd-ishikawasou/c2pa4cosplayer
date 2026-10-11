// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-032：起動の時の検証（第8章 4）。`state/last-verify.json`（`nrsd.last_verify/1`）の検証済みの行から先端まで。全件は1日1回。

use std::collections::BTreeMap;
use std::path::Path;

use core_common::error::{Category, Event};
use time::{Duration, OffsetDateTime};

use crate::chain::{Chain, ChainReport, GENESIS_PREV};
use crate::paths::Paths;
use crate::work_index::{IndexReport, WorkIndex};
use crate::Rfc3339;

pub const SCHEMA: &str = "nrsd.last_verify/1";

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LastVerify {
    pub schema: String,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub full_at: Option<Rfc3339>,
    /// stream → 検証済みの先端。
    pub streams: BTreeMap<String, VerifiedHead>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct VerifiedHead {
    pub seq: u64,
    pub sha256: String,
}

/// 連鎖のファイル（`<stream>.jsonl`）を全部挙げる（`state/`・`migration-backup/`・隔離・衝突のフォルダーを除く）。
pub fn all_streams(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if p.is_dir() {
                if p.parent() == Some(root) && (name == "state" || name == "migration-backup") {
                    continue;
                }
                if name == "quarantine" || name == "conflict" {
                    continue;
                }
                stack.push(p);
            } else if name.ends_with(".jsonl") {
                let rel = p.strip_prefix(root).unwrap().with_extension("");
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    out.sort();
    out
}

/// 起動の時の検証の結果：連鎖の検証と、全件の時だけ行う作品の索引の照合（第8章 4）。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StartupReport {
    pub chains: ChainReport,
    /// 全件の検証の時だけ `Some`。
    pub index: Option<IndexReport>,
}

pub fn verify_all_on_startup(paths: &Paths, chain: &Chain) -> Result<StartupReport, Event> {
    let path = paths.state_dir().join("last-verify.json");
    let mut last: LastVerify = std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let now = OffsetDateTime::now_utc();
    let full = last
        .full_at
        .map(|t| now - t > Duration::days(1))
        .unwrap_or(true);
    let mut reports = Vec::new();
    for s in all_streams(paths.data_dir()) {
        let (from_seq, from_sha) = if full {
            (0, GENESIS_PREV.to_string())
        } else {
            last.streams
                .get(&s)
                .map(|v| (v.seq, v.sha256.clone()))
                .unwrap_or((0, GENESIS_PREV.to_string()))
        };
        reports.push(chain.verify_from(&s, from_seq, &from_sha)?);
        let seq = chain.read(&s)?.rows.last().map(|r| r.seq).unwrap_or(0);
        let head = chain.head(&s)?;
        last.streams.insert(
            s,
            VerifiedHead {
                seq,
                sha256: head.iter().map(|b| format!("{b:02x}")).collect(),
            },
        );
    }
    if full {
        last.full_at = Some(now);
    }
    last.schema = SCHEMA.to_string();
    std::fs::create_dir_all(paths.state_dir()).map_err(|_| Event::new(Category::STO, 6))?;
    crate::atomic::atomic_write(
        &path,
        &serde_json::to_vec_pretty(&last).map_err(|_| Event::new(Category::STO, 2))?,
    )
    .map_err(|_| Event::new(Category::STO, 6))?;
    let index = if full {
        Some(WorkIndex::open(paths.clone()).verify(chain)?)
    } else {
        None
    };
    Ok(StartupReport {
        chains: crate::chain::merge_reports(reports),
        index,
    })
}
