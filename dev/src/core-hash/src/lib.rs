// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! core-hash（業務）。dev/docs/jp/ブロック/core-hash.md の外側。下は core-common だけ。

pub mod iscc;
pub mod pdq;
pub mod sha256;

use core_common::qr::Pixels8;

/// 見た目の指紋（ページの `PerceptualHash`）。両方を常に計算するのは呼ぶ側。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fingerprint {
    Pdq(pdq::PdqHash),
    Iscc(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Similarity {
    /// ハミング距離（0〜256）。
    Distance(u32),
    /// Content-Code の完全な一致。
    Match(bool),
}

pub trait PerceptualHash {
    fn fingerprint(&self, pixels: &Pixels8) -> Result<Fingerprint, core_common::error::Event>;
    fn similarity(&self, a: &Fingerprint, b: &Fingerprint) -> Option<Similarity>;
}

#[cfg(test)]
mod tests;
