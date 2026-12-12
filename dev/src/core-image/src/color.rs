// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-064：色の変換（第4章 14.3、DD-4-12）。moxcms。lcms2 は feature で同じ trait（全体実装設計書 2.1 の差し替えの点）。

use core_common::error::Event;

use crate::component_fault;
use crate::image::{ColorSpace, IccSource, Image, Pixels};

const WHAT: &str = "color conversion";

pub trait ColorEngine: Send + Sync {
    /// 元の ICC（無い・使えない時は sRGB とみなす）から sRGB へ。sRGB の ICC を持たせる。
    fn to_srgb(&self, image: &Image) -> Result<Image, Event>;
    /// 任意の ICC へ（画面の ICC）。画面の ICC が読めなければ画面の ICC が無い時と同じく sRGB へ（段2設計 決め15）。
    fn convert_to(&self, image: &Image, icc: &[u8]) -> Result<Image, Event>;
    fn to_8bit(&self, image: &Image) -> Image {
        image.to_8bit()
    }
}

/// sRGB の ICC（moxcms の既定の形）。
pub fn srgb_icc() -> Result<Vec<u8>, Event> {
    moxcms::ColorProfile::new_srgb()
        .encode()
        .map_err(|_| component_fault(WHAT))
}
pub fn adobe_rgb_icc() -> Result<Vec<u8>, Event> {
    moxcms::ColorProfile::new_adobe_rgb()
        .encode()
        .map_err(|_| component_fault(WHAT))
}

/// 埋め込みの ICC を色の変換に使えるか：変換に使う部品（`default_engine` と同じ feature の選び方）で読め、色の空間が
/// RGB（画素は復号の時に RGB に広げている）。使えなければ `IccSource::Unusable`（段1設計 決め15・Q1）。
pub(crate) fn icc_usable(icc: &[u8]) -> bool {
    #[cfg(feature = "lcms2")]
    {
        lcms2::Profile::new_icc(icc)
            .map(|p| p.color_space() == lcms2::ColorSpaceSignature::RgbData)
            .unwrap_or(false)
    }
    #[cfg(not(feature = "lcms2"))]
    {
        moxcms::ColorProfile::new_from_slice(icc)
            .map(|p| p.color_space == moxcms::DataColorSpace::Rgb)
            .unwrap_or(false)
    }
}

/// 色の変換の元の ICC（使えない時と無い時は sRGB）。
fn source_icc(image: &Image) -> Option<&[u8]> {
    match image.icc_source {
        IccSource::Unusable => None,
        _ => image.icc.as_deref(),
    }
}

/// 既定の色の部品。feature `lcms2` の時は lcms2 と比べる試験だけが使う（選ぶのは `default_engine` の1か所）。
#[cfg_attr(feature = "lcms2", allow(dead_code))]
pub(crate) struct Moxcms;

#[cfg_attr(feature = "lcms2", allow(dead_code))]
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
            Some(b) => {
                moxcms::ColorProfile::new_from_slice(b).map_err(|_| component_fault(WHAT))?
            }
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
                    .map_err(|_| component_fault(WHAT))?;
                let mut out = vec![0u8; v.len()];
                t.transform(v, &mut out)
                    .map_err(|_| component_fault(WHAT))?;
                if image.pixels.has_alpha() {
                    Pixels::Rgba8(out)
                } else {
                    Pixels::Rgb8(out)
                }
            }
            Pixels::Rgb16(v) | Pixels::Rgba16(v) => {
                let t = src
                    .create_transform_16bit(layout, dst, layout, TransformOptions::default())
                    .map_err(|_| component_fault(WHAT))?;
                let mut out = vec![0u16; v.len()];
                t.transform(v, &mut out)
                    .map_err(|_| component_fault(WHAT))?;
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
        let icc = dst.encode().map_err(|_| component_fault(WHAT))?;
        Self::convert(image, source_icc(image), &dst, icc, ColorSpace::Srgb)
    }
    fn convert_to(&self, image: &Image, icc: &[u8]) -> Result<Image, Event> {
        if !icc_usable(icc) {
            tracing::info!("cannot use the display ICC; fall back to sRGB as with no display ICC");
            return self.to_srgb(image);
        }
        let dst = moxcms::ColorProfile::new_from_slice(icc).map_err(|_| component_fault(WHAT))?;
        let id = core_common::hash::sha256(icc);
        // 8ビットの画素も16ビットの道で変える：moxcms 0.9.1 の8ビットの道は出力の曲線の表が4096で（transform.rs 1183行）、
        // 純粋な冪の画面の曲線（colord が EDID から作る profile 等）では0の近くの8ビットの1〜4に届かない（段1設計 決め20）
        let wide = Image {
            pixels: widen16(&image.pixels),
            ..image.clone()
        };
        let out = Self::convert(
            &wide,
            source_icc(image),
            &dst,
            icc.to_vec(),
            ColorSpace::Display(u64::from_be_bytes(id[..8].try_into().unwrap())),
        )?;
        Ok(match (&image.pixels, out.pixels) {
            (Pixels::Rgb8(_), Pixels::Rgb16(v)) => Image {
                pixels: Pixels::Rgb8(v.iter().map(|x| round8(*x)).collect()),
                ..out
            },
            (Pixels::Rgba8(_), Pixels::Rgba16(v)) => Image {
                pixels: Pixels::Rgba8(v.iter().map(|x| round8(*x)).collect()),
                ..out
            },
            (_, pixels) => Image { pixels, ..out },
        })
    }
}

/// 8ビットの画素を16ビットへ（×257。0 と 255 は 0 と 65535）。16ビットはそのまま。
fn widen16(p: &Pixels) -> Pixels {
    match p {
        Pixels::Rgb8(v) => Pixels::Rgb16(v.iter().map(|x| *x as u16 * 257).collect()),
        Pixels::Rgba8(v) => Pixels::Rgba16(v.iter().map(|x| *x as u16 * 257).collect()),
        other => other.clone(),
    }
}

/// 16ビットの値を四捨五入で8ビットへ（広げた値は元の8ビットへ戻る）。
fn round8(x: u16) -> u8 {
    ((x as u32 * 255 + 32767) / 65535) as u8
}

#[cfg(feature = "lcms2")]
pub(crate) struct Lcms2;

#[cfg(feature = "lcms2")]
impl Lcms2 {
    fn convert(
        image: &Image,
        dst: &lcms2::Profile,
        dst_icc: Vec<u8>,
        tag: ColorSpace,
    ) -> Result<Image, Event> {
        use lcms2::{Intent, PixelFormat, Transform};
        let src = match source_icc(image) {
            Some(b) => lcms2::Profile::new_icc(b).map_err(|_| component_fault(WHAT))?,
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
                let t: Transform<u8, u8> = Transform::new(&src, fmt, dst, fmt, Intent::Perceptual)
                    .map_err(|_| component_fault(WHAT))?;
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
                    Transform::new(&src, fmt, dst, fmt, Intent::Perceptual)
                        .map_err(|_| component_fault(WHAT))?;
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
        if !icc_usable(icc) {
            tracing::info!("cannot use the display ICC; fall back to sRGB as with no display ICC");
            return self.to_srgb(image);
        }
        let dst = lcms2::Profile::new_icc(icc).map_err(|_| component_fault(WHAT))?;
        let id = core_common::hash::sha256(icc);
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
