// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! core-image（業務）。dev/docs/jp/ブロック/core-image.md の外側。下は core-common だけ（縮小の画像の名の SHA-256 も
//! core-common の B-003）。

pub mod color;
pub mod display_icc;
pub mod encode;
pub mod exif;
pub mod header;
pub mod image;
pub mod metadata;
pub mod resample;
pub mod thumbs;
pub mod xmp;

pub use header::{ColorModel, Format, Header, InputKind};
pub use image::{Decoder, IccSource, Image, Pixels};

use core_common::error::{Category, Event, Fault};

pub(crate) fn img(n: u16) -> Event {
    Event::new(Category::IMG, n)
}

/// 符号化・色の変換・区画の書き込みの部品が失敗した：台帳 IMG-007（異常検出）。検出した所で記録してから `Event` を
/// 返す（段1設計 決め14。core-hash の IMG-002 と同じ形）。
pub(crate) fn component_fault(what: &str) -> Event {
    Fault {
        category: Category::IMG,
        number: 7,
        detail: format!("image component failed: {what}"),
        location: None,
    }
    .raise();
    img(7)
}

/// 試験の手伝い（色差）。core-render の試験も使う（段1設計 決め25）。
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
#[cfg(test)]
mod tests;
