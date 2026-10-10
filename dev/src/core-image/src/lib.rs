// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! core-image（業務）。dev/docs/jp/ブロック/core-image.md の外側。下は core-common と core-hash。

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

use core_common::error::{Category, Event};

pub(crate) fn img(n: u16) -> Event {
    Event::new(Category::IMG, n)
}

#[cfg(test)]
mod tests;
