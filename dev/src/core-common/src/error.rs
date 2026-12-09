// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-001：エラーの分類と番号（第1章 10.3、8.2）。

use serde::{Deserialize, Serialize};

/// 台帳 `dev/errors.yaml` から build.rs が生成した表。
pub mod ledger {
    include!(concat!(env!("OUT_DIR"), "/errors_ledger.rs"));
}

/// 分類（第1章 10.3 の表）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum Category {
    IMG,
    SIG,
    TSA,
    NET,
    STO,
    REF,
    UPD,
    CAS,
    BAK,
    INP,
    SYN,
    AUT,
}

/// 文言の差し込みの値（文は画面が当てる）。
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum Arg {
    Text(String),
    Number(#[cfg_attr(feature = "specta", specta(type = crate::specta::Num64))] i64),
}

/// 正常系の事象（台帳の「正常系」の行）。
#[derive(Clone, Debug, PartialEq, thiserror::Error, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[error("{category:?}-{number:03}")]
pub struct Event {
    pub category: Category,
    pub number: u16,
    pub args: Vec<Arg>,
}

impl Event {
    pub fn new(category: Category, number: u16) -> Event {
        Event {
            category,
            number,
            args: Vec::new(),
        }
    }
    /// 番号の表記（例 `SIG-012`）。
    pub fn number_text(&self) -> String {
        format!("{:?}-{:03}", self.category, self.number)
    }
    /// 文言ファイルの鍵の幹 `err.<分類>-<番号>`（`.what` `.safe` `.next` を後ろに付ける）。
    pub fn key(&self) -> String {
        format!("err.{}", self.number_text())
    }
}

/// 異常検出（台帳の「異常検出」の行。未登録は `<分類>-000`）。
/// 境界に出さない（段1設計 29）：`detail`・`location` は記録と落ちた時の報告にだけ書く。
/// 線上は全体実装設計書 5.3 の `{number, args}` で、app-client が作る。直列化の derive は持たない。
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
#[error("{category:?}-{number:03}: {detail}")]
pub struct Fault {
    pub category: Category,
    pub number: u16,
    /// 記録にだけ書く。
    pub detail: String,
    /// 未登録（000）の時の検出した場所（ソースのファイルと行）。
    pub location: Option<&'static str>,
}

/// 未登録の異常検出を検出した場所つきで作る。
#[macro_export]
macro_rules! fault_here {
    ($cat:expr, $detail:expr) => {
        $crate::error::Fault {
            category: $cat,
            number: 0,
            detail: $detail.to_string(),
            location: Some(concat!(file!(), ":", line!())),
        }
    };
}

impl Fault {
    pub fn number_text(&self) -> String {
        format!("{:?}-{:03}", self.category, self.number)
    }
    /// 記録に書き、落ちた時の報告を子プロセスに頼む（`CrashReport::global().request`）。
    /// 付随の情報は `CrashReport` が集める。原本と記録を守る側に倒すのは呼ぶ側。
    pub fn raise(self) -> Fault {
        let number = self.number_text();
        tracing::error!(
            error_number = %number,
            detail = %self.detail,
            location = self.location.unwrap_or(""),
            "fault"
        );
        if let Some(cr) = crate::crash::CrashReport::try_global() {
            let _ = cr.request(Some(&number));
        }
        self
    }
}
