// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! core-rights：許可範囲、同封文書、権利の記載、告知の文例（第5章、第3章 3.3・3.6、第2章 2.2）。
//! 外側はページ core-rights.md、決めは claude_plan/loop/core-rights/段1設計.md。

pub mod enclosure;
pub mod odrl;
pub mod rights_text;
pub mod scope;
pub mod texts;
pub mod verify;
pub mod violations;

#[cfg(test)]
mod tests;

pub use enclosure::{
    errata_applies, errata_name, Enclosure, EnclosureBuilder, EnclosureFile, Errata, Holder, Party,
    Regenerated, RightsRecord,
};
pub use rights_text::{Deed, DeedTable, NoticeLevel, NoticeText, RightsFields, RightsText};
pub use scope::{Addon, Base, PermittedScope};
// 作り直しの宣言の確かめとたどりは core-store の B-033（core-identity の段1設計 決め22）。今の名を保って出す。
pub use core_store::transition::{transition_path, Hop, Transition, TransitionReason};
pub use verify::{EnclosureVerifier, ErrataVerdict, VerifyReport};
pub use violations::{PlatformC2paSurvival, RepostFacts, ViolationCandidate, ViolationRules};

use core_common::error::{Category, Event};

pub(crate) fn inp(n: u16) -> Event {
    Event::new(Category::INP, n)
}
pub(crate) fn r#ref(n: u16) -> Event {
    Event::new(Category::REF, n)
}

/// 恒久の URL の根（第8章 2 の恒久の URL）。
pub const BASE_URL: &str = "https://c2pa4cosplayer.nrsd.jp/";

/// 文言の言語の符号（段1設計 2）。
pub const LANGS: [&str; 3] = ["ja", "zh", "en"];
