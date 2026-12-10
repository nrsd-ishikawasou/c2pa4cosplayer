// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! core-guidance（業務）。dev/docs/jp/ブロック/core-guidance.md の外側。決めは claude_plan/loop/core-guidance/段1設計.md。
//! 記録を持たない（状況の追記は app-client が core-case の B-186 で書く）。下は core-common・core-ref（行の型だけ）・
//! core-case（事件の型）・core-sign（作品データの型）。

pub mod deadlines;
pub mod drafter;
pub mod laws;
pub mod operator;
pub mod venues;

#[cfg(test)]
mod tests;

pub use core_case::model::Standing;
use core_common::text::Lang;

/// ひな形・文言のファイルの言語の名前（`templates/<種類>.<言語>.md`。第7章 3.3）。
pub fn lang_code(lang: Lang) -> &'static str {
    match lang {
        Lang::Ja => "ja",
        Lang::ZhHans => "zh",
        Lang::En => "en",
    }
}

/// 窓口の国 → 送る文の言語（第7章 3.3 の「窓口の国の言語」）。
pub(crate) fn lang_of_country(country: Option<&str>) -> Lang {
    match country {
        Some("JP") => Lang::Ja,
        Some("CN") => Lang::ZhHans,
        _ => Lang::En,
    }
}

pub(crate) fn r#ref(n: u16) -> core_common::error::Event {
    core_common::error::Event::new(core_common::error::Category::REF, n)
}
