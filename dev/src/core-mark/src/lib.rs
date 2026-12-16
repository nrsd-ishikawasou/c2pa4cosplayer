// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! core-mark：不可視透かし（TrustMark）と ONNX ランタイムの共有（第3章 5、第4章 14.4）。
//! 外側は dev/docs/jp/ブロック/core-mark.md、決めは claude_plan/loop/core-mark/段1設計.md。

mod codesign;
pub mod cpu;
pub mod embedder;
pub mod manifest;
pub mod onnx;
pub mod watermark;

pub use embedder::Embedder;
pub use onnx::{ModelName, Onnx, Session, Usage};
pub use watermark::{ModelInfo, SoftBindingValue, TrustMark, Variant, Watermark};

use core_common::error::{Category, Event};

pub(crate) fn sig(n: u16) -> Event {
    Event::new(Category::SIG, n)
}

#[cfg(test)]
mod tests;
