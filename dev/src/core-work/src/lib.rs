// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! core-work：テンプレート、作業、履歴、自動配置、書き出しの型（第4章）。
//! 外側はページ core-work.md、決めは claude_plan/loop/core-work/段1設計.md。

pub mod editor;
pub mod exporting;
pub mod history;
pub mod jsonpatch;
pub mod merge;
pub mod model;
pub mod presets;
pub mod saliency;
pub mod sessions;
mod sysmem;
pub mod templates;

#[cfg(test)]
mod tests;

pub use editor::{BulkOp, EditOp, Editor, PreviewFrame, RenderCtx, Target, Viewport};
pub use exporting::{ExportItem, Exporting};
pub use history::{History, HistoryStep, HistoryTarget};
pub use merge::{Merge, MergeReport};
pub use model::*;
pub use presets::{ExportPreset, PresetId};
pub use saliency::{Placer, ProbMap, SaliencyModel, SimplePlacer, U2netp};
pub use sessions::{Issue, Sessions, Version};
pub use templates::{ImportTplResult, Templates};

use core_common::error::{Category, Event};

pub(crate) fn inp(n: u16) -> Event {
    Event::new(Category::INP, n)
}
pub(crate) fn sto(n: u16) -> Event {
    Event::new(Category::STO, n)
}

/// 数の上限（第4章 4.4）。crate の中だけ（段1設計 決め33）。
pub(crate) mod limits {
    pub(crate) const MAX_BLOCKS: usize = 4;
    pub(crate) const MAX_LAYERS: usize = 20;
    pub(crate) const MAX_TEXT_CHARS: usize = 500;
    /// 画像の層（第4章 5）。
    pub(crate) const IMAGE_MAX_BYTES: u64 = 20 * 1024 * 1024;
    pub(crate) const IMAGE_MAX_SIDE: u32 = 8000;
    /// 受け渡しのファイル（第4章 8.3）。
    pub(crate) const TPL_MAX_ENTRIES: u32 = 50;
    pub(crate) const TPL_MAX_BYTES: u64 = 100 * 1024 * 1024;
    /// 版の控え（第4章 11.4）。
    pub(crate) const SESSION_VERSIONS: usize = 5;
    /// 既定の余白（第4章 7.1）。
    pub(crate) const DEFAULT_INSET: f32 = 0.03;
}

/// プレビューの見本の識別番号（第4章 3.1）。
pub const SAMPLE_WORK_ID: &str = "00000-00000-000";

pub(crate) fn now() -> time::OffsetDateTime {
    core_common::clock::now()
}

pub(crate) fn rfc3339(t: time::OffsetDateTime) -> String {
    t.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}
