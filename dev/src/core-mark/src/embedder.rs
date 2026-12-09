// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-100・B-101：`Image`（8・16ビット、透過あり）への埋め込みと読み出し（第3章 5 の16ビットの扱い）。

use core_common::error::Event;
use core_common::ids::WorkId;
use core_common::qr::Pixels8;
use core_image::{Image, Pixels};

use crate::watermark::{SoftBindingValue, Watermark};

/// 16ビットの残差の倍率（第3章 5）。
pub(crate) const RESIDUAL_SCALE_16: i32 = 257;

pub struct Embedder;

impl Embedder {
    /// 8ビットはそのまま、16ビットは8ビットの写しに埋めて残差×257 を足す。透過は保つ。
    pub fn embed_image(
        wm: &dyn Watermark,
        image: &Image,
        id: WorkId,
    ) -> Result<(Image, SoftBindingValue), Event> {
        let before = image.to_pixels8();
        let (after, value) = wm.embed(&before, id)?;
        let n = (image.width * image.height) as usize;
        let pixels = match &image.pixels {
            Pixels::Rgb8(_) => Pixels::Rgb8(after.rgb),
            Pixels::Rgba8(v) => {
                let mut out = Vec::with_capacity(n * 4);
                for (i, px) in v.as_chunks::<4>().0.iter().enumerate() {
                    out.extend_from_slice(&after.rgb[i * 3..i * 3 + 3]);
                    out.push(px[3]);
                }
                Pixels::Rgba8(out)
            }
            Pixels::Rgb16(v) => Pixels::Rgb16(
                v.iter()
                    .enumerate()
                    .map(|(i, &x)| add16(x, before.rgb[i], after.rgb[i]))
                    .collect(),
            ),
            Pixels::Rgba16(v) => {
                let mut out = Vec::with_capacity(n * 4);
                for (i, px) in v.as_chunks::<4>().0.iter().enumerate() {
                    for (c, &x) in px[..3].iter().enumerate() {
                        out.push(add16(x, before.rgb[i * 3 + c], after.rgb[i * 3 + c]));
                    }
                    out.push(px[3]);
                }
                Pixels::Rgba16(out)
            }
        };
        // 欄ごとに写し、画素は写さない（`..image.clone()` は画素まで写してから捨てる。段1設計 決め16）
        Ok((
            Image {
                pixels,
                width: image.width,
                height: image.height,
                icc: image.icc.clone(),
                icc_source: image.icc_source,
                capture: image.capture.clone(),
                orientation_applied: image.orientation_applied,
                color_converted: image.color_converted,
            },
            value,
        ))
    }

    /// 読み出しは8ビットに落として行う（第3章 5）。照合は8方向、読み戻しは元の向きだけ。
    pub fn extract_image(
        wm: &dyn Watermark,
        image: &Image,
        all_orientations: bool,
    ) -> Result<Option<WorkId>, Event> {
        let p: Pixels8 = image.to_pixels8();
        wm.extract(&p, all_orientations)
    }
}

fn add16(x: u16, before8: u8, after8: u8) -> u16 {
    let r = (after8 as i32 - before8 as i32) * RESIDUAL_SCALE_16;
    (x as i32 + r).clamp(0, 65535) as u16
}
