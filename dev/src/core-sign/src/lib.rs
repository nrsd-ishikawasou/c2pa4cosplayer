// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! core-sign：C2PA署名、時刻証明と ERS、書き出しの流れ、作品データ（第3章）。
//! 外側はページ core-sign.md、決めは claude_plan/loop/core-sign/段1設計.md。

pub mod ers;
pub mod exporter;
pub mod fitter;
pub mod inspector;
pub mod manifest;
pub mod model;
pub mod naming;
pub mod originals;
pub mod queue;
pub mod rfc3161;
pub mod signer;
pub mod timestamps;
pub mod works;

#[cfg(test)]
mod tests;

#[cfg(any(test, feature = "test-support"))]
pub mod testing;

pub use exporter::{ExportEnv, Exporter, Stage};
pub use inspector::{ExistingSignature, Inspection, Inspector, SignerInfo};
pub use manifest::{ManifestBuilder, ManifestInput};
pub use model::*;
pub use naming::{NameFix, NameSanitizer, Naming, PlannedName};
pub use queue::ExportQueue;
pub use rfc3161::{Rfc3161, TsInfo};
pub use signer::NrsdSigner;
pub use timestamps::{PendingTarget, Timestamps, TsResponse, TsaCredential};
pub use works::{OriginalIssue, Works};

use core_common::error::{Category, Event};

pub(crate) fn sig(n: u16) -> Event {
    Event::new(Category::SIG, n)
}
pub(crate) fn tsa(n: u16) -> Event {
    Event::new(Category::TSA, n)
}
pub(crate) fn inp(n: u16) -> Event {
    Event::new(Category::INP, n)
}
pub(crate) fn sto(n: u16) -> Event {
    Event::new(Category::STO, n)
}

pub const APP_NAME: &str = "c2pa4cosplayer";
/// 採用した c2pa の版（作品データの `app`）。
pub const C2PA_VERSION: &str = c2pa::VERSION;
/// マニフェストのクレームの版（C2PA 2.x の claim v2。作る所と画面に出す所が同じ値を使う。段1設計 決め54）。
pub const CLAIM_VERSION: u8 = 2;
/// ソフトバインディングの算法の名前（第3章 3.1）。
pub const SOFT_BINDING_ALG: &str = "com.adobe.trustmark.Q";

pub(crate) fn now() -> time::OffsetDateTime {
    core_common::clock::now()
}
pub(crate) fn rfc3339(t: time::OffsetDateTime) -> String {
    t.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}
pub(crate) fn sha256_hex(b: &[u8]) -> String {
    core_common::hash::hex(&core_common::hash::sha256(b))
}
/// 個人のルートの指紋の16進（core-store の `root_fingerprint`。作品データ・調べの結果の `root_sha256`。段1設計 決め42）。
pub(crate) fn root_fingerprint_hex(cert_der: &[u8]) -> Result<String, Event> {
    Ok(core_common::hash::hex(&core_store::jws::root_fingerprint(
        cert_der,
    )?))
}
