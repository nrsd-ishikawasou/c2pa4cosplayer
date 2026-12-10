// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! app-operator：運営者ツール M-01・M-02（第1章 19）。外側は dev/docs/jp/ブロック/app-operator.md、決めは claude_plan/loop/app-operator/段1設計.md。
//! この library を CLI `nrsd-operator`（src/main.rs）と Tauri の殻（dev/src/app-operator-tauri）が呼ぶ。

#[cfg(feature = "bindings")]
pub mod bindings;
pub mod builder;
pub mod commands;
pub mod config;
pub mod devbundle;
pub mod editor;
pub mod iana;
pub mod keyfile;
pub mod publisher;
pub mod release;
pub mod signer;
pub mod tuf;
pub mod workspace;

use core_common::error::{Category, Event};

/// 運営者ツールの識別子（第1章 19）。
pub const IDENTIFIER: &str = "jp.nrsd.c2pa4cosplayer.operator";
/// 手元の写しの中の原稿の場所（第1章 19）。
pub const SRC_DIR: &str = "reference/src";
/// 公開ページの源（P-6）。包み・TUF のメタデータ・更新の案内をこの下に書く（段1設計 2）。
pub const SITE_DIR: &str = "site";

pub fn r#ref(n: u16) -> Event {
    Event::new(Category::REF, n)
}

pub(crate) fn upd(n: u16) -> Event {
    Event::new(Category::UPD, n)
}

/// 今の時刻（RFC 3339）。
pub fn now_rfc3339() -> String {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests;
