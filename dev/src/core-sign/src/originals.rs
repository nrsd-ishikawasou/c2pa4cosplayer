// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 原本の確かめの端末の記録（第2章 4.2。段1設計 決め50 (c)）：`state/originals_check.json`（形 `nrsd.originals_check/1`。
//! 端末ごとの観察なので同期も控えもしない。第8章 2.1）。前に確かめた時の大きさと更新の日時が同じなら読まず（第8章 5.5 の
//! 控えの見分けと同じ。git の索引の stat の比べ）、更新の日時が全部を読んだ時刻に近い物（git の racy-git）と、全部を
//! 読んでから30日を過ぎた物（NDSA Fixity Guidance Report の「決まった間隔」）は読み直す。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_store::chain::Chain;
use serde::{Deserialize, Serialize};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use crate::model::OriginalFile;
use crate::works::IssueKind;

pub const SCHEMA: &str = "nrsd.originals_check/1";
const NAME: &str = "nrsd.originals_check";
/// 全部を読み直す間隔（日。初期値。第8章 5.5 の月1の確かめと揃える）。
pub const RECHECK_DAYS: i64 = 30;
/// 更新の日時が全部を読んだ時刻からこの幅より近ければ読み直す（git の racy-git。FAT の更新の日時は2秒の刻み）。
const RACY_NS: i128 = 2_000_000_000;

/// 確かめの状態。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckState {
    Ok,
    Missing,
    Changed,
    Unreadable,
}

impl CheckState {
    pub fn issue(self) -> Option<IssueKind> {
        match self {
            CheckState::Ok => None,
            CheckState::Missing => Some(IssueKind::Missing),
            CheckState::Changed => Some(IssueKind::Changed),
            CheckState::Unreadable => Some(IssueKind::Unreadable),
        }
    }
}

/// 1つの原本のファイル（SHA-256）の確かめの記録。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckEntry {
    /// 確かめた場所。
    pub path: String,
    /// 確かめた時の大きさ（無い時は0）。
    pub size: u64,
    /// 確かめた時の更新の日時（1970年からの ns。無い時は0）。
    pub mtime_ns: i64,
    /// 確かめた時刻（RFC 3339。`ok` なら全部を読んだ時刻）。
    pub checked_at: String,
    pub state: CheckState,
}

#[derive(Default, Serialize, Deserialize)]
struct CheckFile {
    schema: String,
    #[serde(default)]
    files: BTreeMap<String, CheckEntry>,
}

/// 端末の記録の読み書き（記録の口 B-024 を通す）。
pub struct Checks {
    chain: Arc<Chain>,
}

impl Checks {
    pub fn new(chain: Arc<Chain>) -> Checks {
        Checks { chain }
    }
    fn path(&self) -> PathBuf {
        self.chain.paths().state_dir().join("originals_check.json")
    }
    /// 記録（SHA-256 → 記録）。無い・読めない時は空（全部を一度読む。段2設計 SO7）。
    pub fn read(&self) -> BTreeMap<String, CheckEntry> {
        match self.chain.schema().read_record(&self.path(), NAME) {
            Ok(Some(r)) => serde_json::from_value::<CheckFile>(r.value)
                .map(|f| f.files)
                .unwrap_or_default(),
            _ => BTreeMap::new(),
        }
    }
    /// 書き直す。書けなくても確かめの結果は返す（次の確かめで読み直すだけ）。
    pub fn write(&self, files: &BTreeMap<String, CheckEntry>) {
        let value = serde_json::json!({"schema": SCHEMA, "files": files});
        if let Err(e) = self
            .chain
            .schema()
            .write_record(&self.path(), SCHEMA, &value)
        {
            tracing::warn!(error_number = %e.number_text(), "continue without writing state/originals_check.json");
        }
    }
}

fn entry(f: &OriginalFile, size: u64, mtime_ns: i64, at: &str, state: CheckState) -> CheckEntry {
    CheckEntry {
        path: f.path.clone(),
        size,
        mtime_ns,
        checked_at: at.to_string(),
        state,
    }
}

/// 1つの原本のファイルを確かめる（段1設計 決め50 (c)）。前の記録が「問題なし」で、場所・大きさ・更新の日時が同じで、
/// 更新の日時が全部を読んだ時刻より2秒以上前で、全部を読んでから30日未満なら読まずに前の記録を返す。ほかは SHA-256 を
/// 計算する。
pub fn check_one(f: &OriginalFile, prev: Option<&CheckEntry>, now: OffsetDateTime) -> CheckEntry {
    let at = crate::rfc3339(now);
    // 「無い」でも同じ場所の前の記録の大きさを残す（探す時に大きさで候補を絞る。段1設計 決め51）
    let last_size = prev
        .filter(|p| p.path == f.path)
        .map(|p| p.size)
        .unwrap_or(0);
    let meta = match std::fs::metadata(&f.path) {
        Ok(m) if m.is_file() => m,
        Ok(_) => return entry(f, last_size, 0, &at, CheckState::Missing),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return entry(f, last_size, 0, &at, CheckState::Missing)
        }
        Err(_) => return entry(f, last_size, 0, &at, CheckState::Unreadable),
    };
    let size = meta.len();
    let mtime_ns = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as i64)
        .unwrap_or(0);
    if let Some(p) = prev {
        if let Ok(hashed) = OffsetDateTime::parse(&p.checked_at, &Rfc3339) {
            let fresh = p.state == CheckState::Ok
                && p.path == f.path
                && p.size == size
                && p.mtime_ns == mtime_ns
                && hashed.unix_timestamp_nanos() - i128::from(mtime_ns) >= RACY_NS
                && now - hashed < time::Duration::days(RECHECK_DAYS);
            if fresh {
                return p.clone();
            }
        }
    }
    let state = match core_common::hash::sha256_file(Path::new(&f.path)) {
        Ok(h) if core_common::hash::hex(&h) == f.sha256 => CheckState::Ok,
        Ok(_) => CheckState::Changed,
        Err(_) => CheckState::Unreadable,
    };
    entry(f, size, mtime_ns, &at, state)
}
