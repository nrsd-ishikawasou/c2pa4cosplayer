// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-051：PDQ（第3章 6）。pdq-rs（本家 C++ の同梱）。縮小は呼ぶ側（受けた画素をそのまま）。

use core_common::error::{Category, Event};
use core_common::qr::Pixels8;

use crate::{Fingerprint, PerceptualHash, Similarity};

/// 256ビットと画質（0〜100）。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PdqHash {
    pub bits: [u8; 32],
    pub quality: u8,
}

impl PdqHash {
    /// 16進64文字（本家と同じ並び）。
    pub fn to_hex(&self) -> String {
        self.bits.iter().map(|b| format!("{b:02x}")).collect()
    }
    pub fn from_hex(hex: &str, quality: u8) -> Option<PdqHash> {
        let h = pdq_rs::PdqHash256::from_hex(hex)?;
        Some(PdqHash {
            bits: h.bits,
            quality,
        })
    }
}

/// 本家の dihedral の順。
pub const ORIENTATIONS: [&str; 8] = [
    "original",
    "rotate-90",
    "rotate-180",
    "rotate-270",
    "flipx",
    "flipy",
    "flip-plus-1",
    "flip-minus-1",
];

pub struct Pdq;

fn to_image(pixels: &Pixels8) -> Result<image::DynamicImage, Event> {
    image::RgbImage::from_raw(pixels.width, pixels.height, pixels.rgb.clone())
        .map(image::DynamicImage::ImageRgb8)
        .ok_or_else(|| Event::new(Category::IMG, 1))
}

fn quality_u8(q: i32) -> u8 {
    q.clamp(0, 100) as u8
}

impl Pdq {
    /// 元の向き。5画素未満の辺は IMG-001。
    pub fn hash(pixels: &Pixels8) -> Result<PdqHash, Event> {
        let img = to_image(pixels)?;
        let (h, q) = pdq_rs::pdq_hash_rgb_full(&img).ok_or_else(|| Event::new(Category::IMG, 1))?;
        Ok(PdqHash {
            bits: h.bits,
            quality: quality_u8(q),
        })
    }

    /// 8方向（`ORIENTATIONS` の順）。本家の dihedral の計算（1回の DCT から）。
    pub fn hash_all_orientations(pixels: &Pixels8) -> Result<[PdqHash; 8], Event> {
        let img = to_image(pixels)?;
        let (d, q) =
            pdq_rs::pdq_dihedral_hash_rgb_full(&img).ok_or_else(|| Event::new(Category::IMG, 1))?;
        let q = quality_u8(q);
        let mk = |h: &pdq_rs::PdqHash256| PdqHash {
            bits: h.bits,
            quality: q,
        };
        Ok([
            mk(&d.original),
            mk(&d.rotate90),
            mk(&d.rotate180),
            mk(&d.rotate270),
            mk(&d.flip_x),
            mk(&d.flip_y),
            mk(&d.flip_plus1),
            mk(&d.flip_minus1),
        ])
    }

    /// ハミング距離。
    pub fn distance(a: &PdqHash, b: &PdqHash) -> u32 {
        a.bits
            .iter()
            .zip(b.bits.iter())
            .map(|(x, y)| (x ^ y).count_ones())
            .sum()
    }

    pub fn quality(pixels: &Pixels8) -> Result<u8, Event> {
        Ok(Self::hash(pixels)?.quality)
    }
}

impl PerceptualHash for Pdq {
    fn fingerprint(&self, pixels: &Pixels8) -> Result<Fingerprint, Event> {
        Ok(Fingerprint::Pdq(Pdq::hash(pixels)?))
    }
    fn similarity(&self, a: &Fingerprint, b: &Fingerprint) -> Option<Similarity> {
        match (a, b) {
            (Fingerprint::Pdq(x), Fingerprint::Pdq(y)) => {
                Some(Similarity::Distance(Pdq::distance(x, y)))
            }
            _ => None,
        }
    }
}
