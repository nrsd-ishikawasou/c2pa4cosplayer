// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! core-render：フォント、文字の組み立て、描画、配置、合成、PDF（第4章 3・6・7、第1章 10.11）。
//! 外側は dev/docs/jp/ブロック/core-render.md、決めは claude_plan/loop/core-render/段1設計.md。

pub mod contrast;
pub mod fonts;
pub mod layout;
pub mod pdf;
pub mod render;
pub mod shape;
pub mod snapshot;
pub mod style;

pub use contrast::{ContrastRule, Wcag};
pub use fonts::{FontId, Fonts};
pub use layout::{Issue, Layout, Layouter, PlacedBlock};
pub use pdf::{Krilla, PdfDocument, PdfWriter};
pub use render::{Rendered, Renderer};
pub use shape::{HarfRustShaper, ShapedText, Shaper};
pub use snapshot::{
    Block, ImageLayer, Inserts, Layer, LayerKind, RgbaImage, TemplateSnapshot, TextLayer,
};
pub use style::{Anchor, Color, ColorSpec, Direction, Placement, Recolor, TextStyle, Tiling};

use core_common::error::{Category, Event};

pub(crate) fn inp(n: u16) -> Event {
    Event::new(Category::INP, n)
}

#[cfg(test)]
mod tests;
