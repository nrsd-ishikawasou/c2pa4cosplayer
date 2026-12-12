// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-018：記録の検証の受け口（依存の逆転。段1設計 20）。
//! 本ブロックが定め、core-store が `Schema` で実装し、app-client が `Clock::open` に渡す。
//! core-store より下で書く記録（本ブロックの `state/clock.json`、core-net の `state/fetch-state.json`）を
//! 第1章 8.3 のとおり読み書きのたびに確かめるため（全体実装設計書 4.2）。

use std::path::Path;

use serde_json::Value;

use crate::error::{Category, Event};

pub trait RecordCheck: Send + Sync {
    /// 形の検証（第1章 8.3。`schema_id` は `nrsd.clock/2` の形）。通らなければ Event。
    fn validate(&self, schema_id: &str, json: &Value) -> Result<(), Event>;
    /// 名（`nrsd.clock` の形）について知っている最新の版。知らなければ None。
    fn latest(&self, name: &str) -> Option<u32>;
    /// 書いてよいか。偽は記録の形式の移行の失敗の後の読み取り専用（第9章 4.4。段1設計 33）。
    /// 既定の実装は置かない（実装する側が必ず決める）。
    fn writable(&self) -> bool;
}

/// 試験用：`schema` の欄の名と版だけを見る（形の中身は core-store の試験と L1 が見る）。
#[cfg(any(test, feature = "test-support"))]
#[derive(Clone, Debug)]
pub struct TestCheck {
    /// 知っている名と最新の版。
    pub known: Vec<(String, u32)>,
    /// 偽で移行の失敗の後の読み取り専用を試す。
    pub writable: bool,
}

#[cfg(any(test, feature = "test-support"))]
impl Default for TestCheck {
    fn default() -> Self {
        TestCheck {
            known: vec![("nrsd.clock".to_string(), crate::clock::CLOCK_FILE_VERSION)],
            writable: true,
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
impl RecordCheck for TestCheck {
    fn validate(&self, schema_id: &str, json: &Value) -> Result<(), Event> {
        let bad = || Event::new(crate::error::Category::STO, 2);
        let (name, ver) = schema_id.rsplit_once('/').ok_or_else(bad)?;
        let ver: u32 = ver.parse().map_err(|_| bad())?;
        if json.get("schema").and_then(Value::as_str) != Some(schema_id) {
            return Err(bad());
        }
        match self.latest(name) {
            Some(latest) if ver <= latest => Ok(()),
            _ => Err(bad()),
        }
    }
    fn latest(&self, name: &str) -> Option<u32> {
        self.known.iter().find(|(n, _)| n == name).map(|(_, v)| *v)
    }
    fn writable(&self) -> bool {
        self.writable
    }
}

/// core-store より下の記録（時計の `state/clock.json`、core-net の `state/fetch-state.json`）の読み口の結果（段1設計 37）。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LowerRead {
    /// 今の版で形に通った値。新しい版・古い版の時は確かめていない値。無い・退けた時は None。
    pub value: Option<Value>,
    /// この起動の間は書かない（新しい版、古い版、受け口の設定の誤り、読み出しの失敗、退けられなかった）。
    pub read_only: bool,
    pub newer: bool,
    pub older: bool,
}

fn sto(n: u16) -> Event {
    Event::new(Category::STO, n)
}

/// `schema` の欄の名と版。
fn name_version(v: &Value) -> Option<(&str, u32)> {
    let (n, ver) = v.get("schema")?.as_str()?.rsplit_once('/')?;
    Some((n, ver.parse().ok()?))
}

/// 読めない記録を `.bad` に退ける（第1章 8.3）。書けない間は退けず、その起動の間は書かない。
fn set_aside_or_hold(path: &Path, check: &dyn RecordCheck, why: &str) -> LowerRead {
    let hold = LowerRead {
        read_only: true,
        ..Default::default()
    };
    if !check.writable() {
        tracing::warn!(error_number = "STO-002", path = %path.display(), why, "unreadable record; not set aside while read-only");
        return hold;
    }
    match crate::atomic::set_aside(path) {
        Ok(to) => {
            tracing::warn!(error_number = "STO-002", path = %path.display(), to = %to.display(), why, "set aside an unreadable record");
            LowerRead::default()
        }
        Err(e) => {
            tracing::warn!(error_number = "STO-002", path = %path.display(), error = %e, why, "cannot set aside an unreadable record; not writing");
            hold
        }
    }
}

/// core-store より下の記録の読み口（段1設計 37）。`current` は持ち主が書く版。
pub fn read_lower(path: &Path, name: &str, current: u32, check: &dyn RecordCheck) -> LowerRead {
    let hold = LowerRead {
        read_only: true,
        ..Default::default()
    };
    match check.latest(name) {
        Some(v) if v >= current => {}
        _ => {
            // 受け口が持ち主の書く版を知らない：設定の誤り。書けば毎回検証に落ちるので書かない。
            crate::fault_here!(
                Category::STO,
                "the record check does not know the current version of the record"
            )
            .raise();
            tracing::warn!(
                name,
                current,
                "the checker does not know the current version; not writing"
            );
            return hold;
        }
    }
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return LowerRead::default(),
        Err(e) => {
            // 鍵が掛かっている等。中身を消さないため、この起動の間は書かない。
            tracing::warn!(path = %path.display(), error = %e, "cannot read the record; not writing");
            return hold;
        }
    };
    let value: Value = match serde_json::from_slice(&bytes) {
        Ok(v) => v,
        Err(_) => return set_aside_or_hold(path, check, "not JSON"),
    };
    let Some((n, ver)) = name_version(&value) else {
        return set_aside_or_hold(path, check, "no schema field");
    };
    if n != name {
        return set_aside_or_hold(path, check, "different schema name");
    }
    if ver > current {
        tracing::warn!(error_number = "STO-005", path = %path.display(), version = ver, "newer version than this app; read only, not writing");
        return LowerRead {
            value: Some(value),
            read_only: true,
            newer: true,
            older: false,
        };
    }
    if ver < current {
        tracing::info!(path = %path.display(), version = ver, "older version before migration; not writing");
        return LowerRead {
            value: Some(value),
            read_only: true,
            newer: false,
            older: true,
        };
    }
    if let Err(e) = check.validate(&format!("{name}/{current}"), &value) {
        tracing::warn!(error_number = %e.number_text(), path = %path.display(), "shape mismatch");
        return set_aside_or_hold(path, check, "does not match the current version's shape");
    }
    LowerRead {
        value: Some(value),
        ..Default::default()
    }
}

/// core-store より下の記録の書き口（段1設計 37）。書けない → STO-013、自分の出力が形に合わない → 異常検出と
/// STO-002、置く先が上の版 → STO-005、置く先が JSON でない → 退けてから書く。書くのは B-017。
pub fn write_lower(
    path: &Path,
    schema_id: &str,
    value: &Value,
    check: &dyn RecordCheck,
) -> Result<(), Event> {
    if !check.writable() {
        return Err(sto(13));
    }
    if check.validate(schema_id, value).is_err() {
        crate::fault_here!(
            Category::STO,
            "a record to write does not match its own schema"
        )
        .raise();
        return Err(sto(2));
    }
    let (name, ver) = schema_id
        .rsplit_once('/')
        .and_then(|(n, v)| Some((n, v.parse::<u32>().ok()?)))
        .ok_or_else(|| sto(2))?;
    match std::fs::read(path) {
        Ok(old) => match serde_json::from_slice::<Value>(&old) {
            Ok(old) => {
                if let Some((n, v)) = name_version(&old) {
                    if n == name && v > ver {
                        return Err(sto(5));
                    }
                }
            }
            Err(_) => {
                let to = crate::atomic::set_aside(path).map_err(|_| sto(6))?;
                tracing::warn!(error_number = "STO-002", path = %path.display(), to = %to.display(), "destination is not JSON; set aside before writing");
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err(sto(6)),
    }
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).map_err(|_| sto(6))?;
    }
    let bytes = serde_json::to_vec_pretty(value).map_err(|_| sto(2))?;
    crate::atomic::replace_file(path, &bytes).map_err(|_| sto(6))
}
