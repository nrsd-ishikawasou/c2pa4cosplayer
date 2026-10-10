// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-064：色の変換（第4章 14.3、DD-4-12）。moxcms。lcms2 は feature で同じ trait（全体実装設計書 2.1 の差し替えの点）。

use core_common::error::Event;

use crate::image::{ColorSpace, Image, Pixels};
use crate::img;

pub trait ColorEngine: Send + Sync {
    /// 元の ICC（無ければ sRGB とみなす）から sRGB へ。sRGB の ICC を持たせる。
    fn to_srgb(&self, image: &Image) -> Result<Image, Event>;
    /// 任意の ICC へ（画面の ICC）。
    fn convert_to(&self, image: &Image, icc: &[u8]) -> Result<Image, Event>;
    fn to_8bit(&self, image: &Image) -> Image {
        image.to_8bit()
    }
}

/// sRGB の ICC（moxcms の既定の形）。
pub fn srgb_icc() -> Result<Vec<u8>, Event> {
    moxcms::ColorProfile::new_srgb()
        .encode()
        .map_err(|_| img(7))
}
pub fn adobe_rgb_icc() -> Result<Vec<u8>, Event> {
    moxcms::ColorProfile::new_adobe_rgb()
        .encode()
        .map_err(|_| img(7))
}

pub struct Moxcms;

impl Moxcms {
    fn convert(
        image: &Image,
        src_icc: Option<&[u8]>,
        dst: &moxcms::ColorProfile,
        dst_icc: Vec<u8>,
        tag: ColorSpace,
    ) -> Result<Image, Event> {
        use moxcms::{Layout, TransformOptions};
        let src = match src_icc {
            Some(b) => moxcms::ColorProfile::new_from_slice(b).map_err(|_| img(7))?,
            None => moxcms::ColorProfile::new_srgb(),
        };
        let layout = if image.pixels.has_alpha() {
            Layout::Rgba
        } else {
            Layout::Rgb
        };
        let pixels = match &image.pixels {
            Pixels::Rgb8(v) | Pixels::Rgba8(v) => {
                let t = src
                    .create_transform_8bit(layout, dst, layout, TransformOptions::default())
                    .map_err(|_| img(7))?;
                let mut out = vec![0u8; v.len()];
                t.transform(v, &mut out).map_err(|_| img(7))?;
                if image.pixels.has_alpha() {
                    Pixels::Rgba8(out)
                } else {
                    Pixels::Rgb8(out)
                }
            }
            Pixels::Rgb16(v) | Pixels::Rgba16(v) => {
                let t = src
                    .create_transform_16bit(layout, dst, layout, TransformOptions::default())
                    .map_err(|_| img(7))?;
                let mut out = vec![0u16; v.len()];
                t.transform(v, &mut out).map_err(|_| img(7))?;
                if image.pixels.has_alpha() {
                    Pixels::Rgba16(out)
                } else {
                    Pixels::Rgb16(out)
                }
            }
        };
        Ok(Image {
            pixels,
            icc: Some(dst_icc),
            icc_source: crate::image::IccSource::Embedded,
            color_converted: Some(tag),
            ..image.clone()
        })
    }
}

impl ColorEngine for Moxcms {
    fn to_srgb(&self, image: &Image) -> Result<Image, Event> {
        let dst = moxcms::ColorProfile::new_srgb();
        let icc = dst.encode().map_err(|_| img(7))?;
        Self::convert(image, image.icc.as_deref(), &dst, icc, ColorSpace::Srgb)
    }
    fn convert_to(&self, image: &Image, icc: &[u8]) -> Result<Image, Event> {
        let dst = moxcms::ColorProfile::new_from_slice(icc).map_err(|_| img(7))?;
        let id = core_hash::sha256::sha256_bytes(icc);
        Self::convert(
            image,
            image.icc.as_deref(),
            &dst,
            icc.to_vec(),
            ColorSpace::Display(u64::from_be_bytes(id[..8].try_into().unwrap())),
        )
    }
}

#[cfg(feature = "lcms2")]
pub struct Lcms2;

#[cfg(feature = "lcms2")]
impl Lcms2 {
    fn convert(
        image: &Image,
        dst: &lcms2::Profile,
        dst_icc: Vec<u8>,
        tag: ColorSpace,
    ) -> Result<Image, Event> {
        use lcms2::{Intent, PixelFormat, Transform};
        let src = match image.icc.as_deref() {
            Some(b) => lcms2::Profile::new_icc(b).map_err(|_| img(7))?,
            None => lcms2::Profile::new_srgb(),
        };
        let alpha = image.pixels.has_alpha();
        let pixels = match &image.pixels {
            Pixels::Rgb8(v) | Pixels::Rgba8(v) => {
                let fmt = if alpha {
                    PixelFormat::RGBA_8
                } else {
                    PixelFormat::RGB_8
                };
                let t: Transform<u8, u8> =
                    Transform::new(&src, fmt, dst, fmt, Intent::Perceptual).map_err(|_| img(7))?;
                let mut out = vec![0u8; v.len()];
                t.transform_pixels(v, &mut out);
                if alpha {
                    Pixels::Rgba8(out)
                } else {
                    Pixels::Rgb8(out)
                }
            }
            Pixels::Rgb16(v) | Pixels::Rgba16(v) => {
                let fmt = if alpha {
                    PixelFormat::RGBA_16
                } else {
                    PixelFormat::RGB_16
                };
                let t: Transform<u16, u16> =
                    Transform::new(&src, fmt, dst, fmt, Intent::Perceptual).map_err(|_| img(7))?;
                let mut out = vec![0u16; v.len()];
                t.transform_pixels(v, &mut out);
                if alpha {
                    Pixels::Rgba16(out)
                } else {
                    Pixels::Rgb16(out)
                }
            }
        };
        Ok(Image {
            pixels,
            icc: Some(dst_icc),
            icc_source: crate::image::IccSource::Embedded,
            color_converted: Some(tag),
            ..image.clone()
        })
    }
}

#[cfg(feature = "lcms2")]
impl ColorEngine for Lcms2 {
    fn to_srgb(&self, image: &Image) -> Result<Image, Event> {
        Self::convert(
            image,
            &lcms2::Profile::new_srgb(),
            srgb_icc()?,
            ColorSpace::Srgb,
        )
    }
    fn convert_to(&self, image: &Image, icc: &[u8]) -> Result<Image, Event> {
        let dst = lcms2::Profile::new_icc(icc).map_err(|_| img(7))?;
        let id = core_hash::sha256::sha256_bytes(icc);
        Self::convert(
            image,
            &dst,
            icc.to_vec(),
            ColorSpace::Display(u64::from_be_bytes(id[..8].try_into().unwrap())),
        )
    }
}

/// ビルドの feature で選ぶ（全体実装設計書 2.1）。
pub fn default_engine() -> Box<dyn ColorEngine> {
    #[cfg(feature = "lcms2")]
    {
        Box::new(Lcms2)
    }
    #[cfg(not(feature = "lcms2"))]
    {
        Box::new(Moxcms)
    }
}
