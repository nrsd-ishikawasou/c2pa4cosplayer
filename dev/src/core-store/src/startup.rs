// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-032：起動の時の検証（第8章 4）。`state/last-verify.json`（`nrsd.last_verify/1`）の検証済みの行から先端まで。全件は1日1回。

use std::collections::BTreeMap;

use core_common::error::Event;
use time::Duration;

use crate::chain::{all_streams, Chain, ChainReport, GENESIS_PREV};
use crate::paths::Paths;
use crate::work_index::{IndexReport, WorkIndex};
use crate::Rfc3339;

pub const SCHEMA: &str = "nrsd.last_verify/1";
const NAME: &str = "nrsd.last_verify";

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct LastVerify {
    pub schema: String,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub full_at: Option<Rfc3339>,
    /// stream → 検証済みの先端。
    pub streams: BTreeMap<String, VerifiedHead>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct VerifiedHead {
    pub seq: u64,
    pub sha256: String,
}

/// 起動の時の検証の結果：連鎖の検証と、全件の時だけ行う作品の索引の照合（第8章 4）。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StartupReport {
    pub chains: ChainReport,
    /// 全件の検証の時だけ `Some`。
    pub index: Option<IndexReport>,
}

/// `index` は呼び手が持つ索引（app-client はアプリの索引、控えの確かめは一時の写しの索引。段1設計 決め45）。
pub fn verify_all_on_startup(
    paths: &Paths,
    chain: &Chain,
    index: &WorkIndex,
) -> Result<StartupReport, Event> {
    let path = paths.state_dir().join("last-verify.json");
    // 読み口（段1設計 17）：無い・読めない（`.bad` に退いた）・新しい版で読めない時は全件から
    let mut last: LastVerify = match chain.schema().read_record(&path, NAME) {
        Ok(Some(r)) => serde_json::from_value(r.value).unwrap_or_default(),
        Ok(None) | Err(_) => LastVerify::default(),
    };
    let now = core_common::clock::now();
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
                sha256: core_common::hash::hex(&head),
            },
        );
    }
    if full {
        last.full_at = Some(now);
    }
    last.schema = SCHEMA.to_string();
    // 書き口：移行の失敗の後（STO-013）や新しい版の上（STO-005）は書かずに続ける（次の起動でもう一度確かめるだけ）
    let value = serde_json::to_value(&last)
        .map_err(|_| Event::new(core_common::error::Category::STO, 2))?;
    if let Err(e) = chain.schema().write_record(&path, SCHEMA, &value) {
        tracing::warn!(error_number = %e.number_text(), "state/last-verify.json を書かずに続ける");
    }
    let index = if full {
        Some(index.verify()?)
    } else {
        None
    };
    Ok(StartupReport {
        chains: crate::chain::merge_reports(reports),
        index,
    })
}
