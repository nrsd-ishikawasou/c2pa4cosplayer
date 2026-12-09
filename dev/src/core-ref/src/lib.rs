// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! core-ref：参照情報の包みと更新の案内の取得・TUF の検証（第8章 3.4、第9章 4.2・4.3、第12章 3.1）。
//! 外側は dev/docs/jp/ブロック/core-ref.md、決めは claude_plan/loop/core-ref/段1設計.md。

pub mod bundle;
pub mod consent;
pub mod fetch;
pub mod store;
pub mod tuf;
pub mod update;
pub mod writer;

pub use bundle::{Correction, FileEntry, Index, RefBundle, Text3};
pub use consent::{Consent, ConsentState};
pub use fetch::{BundleSource, Fetcher, Outcome};
pub use store::{Store, VerifiedBundle};
pub use tuf::{BundleVerifier, Loaded, Tough, TufSet, Verdict};
pub use update::Verified;
pub use writer::{BundleOut, BundleSigner, SignerKey, Writer};

use core_common::error::{Category, Event};

pub(crate) fn r#ref(n: u16) -> Event {
    Event::new(Category::REF, n)
}

pub(crate) fn sto(n: u16) -> Event {
    Event::new(Category::STO, n)
}

/// SHA-256 の16進（core-common の B-003。core-store の段1設計 決め22）。
pub(crate) fn sha256_hex(b: &[u8]) -> String {
    core_common::hash::hex(&core_common::hash::sha256(b))
}

#[cfg(any(test, feature = "test-support"))]
pub mod testing;
#[cfg(test)]
mod tests;
