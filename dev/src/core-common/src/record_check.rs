// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-018：記録の検証の受け口（依存の逆転。段1設計 20）。
//! 本ブロックが定め、core-store が `Schema` で実装し、app-client が `Clock::open` に渡す。
//! core-store より下で書く記録（本ブロックの `state/clock.json`、core-net の `state/fetch-state.json`）を
//! 第1章 8.3 のとおり読み書きのたびに確かめるため（全体実装設計書 4.2）。

use serde_json::Value;

use crate::error::Event;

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
