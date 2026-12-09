// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-063：縮小（第4章 14.3）。fast_image_resize の Lanczos3。透過は掛けてから縮めて戻す（既定）。

use fast_image_resize::images::Image as FrImage;
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};

use crate::image::{Image, Pixels};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

impl Size {
    /// 長辺を `long` に（それ以下ならそのまま）。
    pub fn fit_long(width: u32, height: u32, long: u32) -> Size {
        let m = width.max(height);
        if m <= long {
            return Size { width, height };
        }
        let s = long as f64 / m as f64;
        Size {
            width: ((width as f64 * s).round() as u32).max(1),
            height: ((height as f64 * s).round() as u32).max(1),
        }
    }
    /// 短辺を `short` に。
    pub(crate) fn fit_short(width: u32, height: u32, short: u32) -> Size {
        let m = width.min(height);
        if m <= short {
            return Size { width, height };
        }
        let s = short as f64 / m as f64;
        Size {
            width: ((width as f64 * s).round() as u32).max(1),
            height: ((height as f64 * s).round() as u32).max(1),
        }
    }
}

pub trait Resampler: Send + Sync {
    fn resize(&self, image: &Image, target: Size) -> Image;
}

pub struct Lanczos3;

fn to_bytes_u16(v: &[u16]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_ne_bytes()).collect()
}
fn from_bytes_u16(v: &[u8]) -> Vec<u16> {
    v.as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_ne_bytes(*c))
        .collect()
}

impl Resampler for Lanczos3 {
    fn resize(&self, image: &Image, target: Size) -> Image {
        if target.width == image.width && target.height == image.height {
            return image.clone();
        }
        let (pt, buf): (PixelType, Vec<u8>) = match &image.pixels {
            Pixels::Rgb8(v) => (PixelType::U8x3, v.clone()),
            Pixels::Rgba8(v) => (PixelType::U8x4, v.clone()),
            Pixels::Rgb16(v) => (PixelType::U16x3, to_bytes_u16(v)),
            Pixels::Rgba16(v) => (PixelType::U16x4, to_bytes_u16(v)),
        };
        let src = FrImage::from_vec_u8(image.width, image.height, buf, pt).expect("source size");
        let mut dst = FrImage::new(target.width, target.height, pt);
        let opts = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::Lanczos3));
        Resizer::new()
            .resize(&src, &mut dst, &opts)
            .expect("same pixel type");
        let out = dst.into_vec();
        let pixels = match image.pixels {
            Pixels::Rgb8(_) => Pixels::Rgb8(out),
            Pixels::Rgba8(_) => Pixels::Rgba8(out),
            Pixels::Rgb16(_) => Pixels::Rgb16(from_bytes_u16(&out)),
            Pixels::Rgba16(_) => Pixels::Rgba16(from_bytes_u16(&out)),
        };
        Image {
            pixels,
            width: target.width,
            height: target.height,
            ..image.clone()
        }
    }
}
