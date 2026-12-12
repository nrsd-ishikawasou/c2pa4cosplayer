// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-060・B-062：画素の読み込み（第3章 2）。向きを当て、灰色は RGB に、ICC は埋め込みか推定。

use std::io::BufReader;
use std::path::Path;

use core_common::error::Event;
use core_common::qr::Pixels8;
use image::{DynamicImage, ImageDecoder, Limits};

use crate::exif::CaptureFields;
use crate::header::{self, Header, InputKind};
use crate::img;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pixels {
    Rgb8(Vec<u8>),
    Rgba8(Vec<u8>),
    Rgb16(Vec<u16>),
    Rgba16(Vec<u16>),
}

impl Pixels {
    pub fn channels(&self) -> usize {
        match self {
            Pixels::Rgb8(_) | Pixels::Rgb16(_) => 3,
            Pixels::Rgba8(_) | Pixels::Rgba16(_) => 4,
        }
    }
    pub(crate) fn has_alpha(&self) -> bool {
        self.channels() == 4
    }
    pub fn bit_depth(&self) -> u8 {
        match self {
            Pixels::Rgb8(_) | Pixels::Rgba8(_) => 8,
            _ => 16,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IccSource {
    Embedded,
    /// EXIF の ColorSpace が Uncalibrated で InteropIndex が R03（第3章 2）。
    InferredAdobeRgb,
    AssumedSrgb,
    /// 埋め込みの ICC が読めない、または色の空間が RGB でない。バイト列は `icc` に残し（受け渡し用はそのまま写す）、
    /// 色の変換では sRGB とみなす（第3章 2。先例は Chromium の Blink の JPEG の復号器。段1設計 決め15）。
    Unusable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorSpace {
    Srgb,
    Display(u64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub pixels: Pixels,
    pub width: u32,
    pub height: u32,
    /// 埋め込み、または推定した ICC（Adobe RGB は moxcms の既定の形）。
    pub icc: Option<Vec<u8>>,
    pub icc_source: IccSource,
    pub capture: CaptureFields,
    pub orientation_applied: bool,
    pub color_converted: Option<ColorSpace>,
}

impl Image {
    pub fn bit_depth(&self) -> u8 {
        self.pixels.bit_depth()
    }
    /// 色の扱いの知らせ（処理の一覧に出す。台帳 IMG-009）：埋め込みの ICC を使えず sRGB とみなした。
    pub fn color_notice(&self) -> Option<Event> {
        (self.icc_source == IccSource::Unusable)
            .then(|| Event::new(core_common::error::Category::IMG, 9))
    }
    pub fn new_rgb8(width: u32, height: u32, rgb: Vec<u8>) -> Image {
        Image {
            pixels: Pixels::Rgb8(rgb),
            width,
            height,
            icc: None,
            icc_source: IccSource::AssumedSrgb,
            capture: CaptureFields::default(),
            orientation_applied: true,
            color_converted: None,
        }
    }
    /// 透かし・PDQ・ISCC に渡す RGB 8ビットの面（core-common B-014）。16ビットは上位バイト、透過は落とす。
    pub fn to_pixels8(&self) -> Pixels8 {
        let n = (self.width * self.height) as usize;
        let mut rgb = Vec::with_capacity(n * 3);
        match &self.pixels {
            Pixels::Rgb8(v) => rgb.extend_from_slice(v),
            Pixels::Rgba8(v) => {
                for p in v.as_chunks::<4>().0 {
                    rgb.extend_from_slice(&p[..3]);
                }
            }
            Pixels::Rgb16(v) => rgb.extend(v.iter().map(|x| (x >> 8) as u8)),
            Pixels::Rgba16(v) => {
                for p in v.as_chunks::<4>().0 {
                    rgb.extend(p[..3].iter().map(|x| (x >> 8) as u8));
                }
            }
        }
        Pixels8 {
            width: self.width,
            height: self.height,
            rgb,
        }
    }
    /// 8ビットに落とす（上位バイト）。
    pub fn to_8bit(&self) -> Image {
        let pixels = match &self.pixels {
            Pixels::Rgb16(v) => Pixels::Rgb8(v.iter().map(|x| (x >> 8) as u8).collect()),
            Pixels::Rgba16(v) => Pixels::Rgba8(v.iter().map(|x| (x >> 8) as u8).collect()),
            p => p.clone(),
        };
        Image {
            pixels,
            ..self.clone()
        }
    }
    pub(crate) fn from_dynamic(
        d: DynamicImage,
        icc: Option<Vec<u8>>,
        icc_source: IccSource,
        capture: CaptureFields,
    ) -> Image {
        let (width, height) = (d.width(), d.height());
        let pixels = match d {
            DynamicImage::ImageRgb8(b) => Pixels::Rgb8(b.into_raw()),
            DynamicImage::ImageRgba8(b) => Pixels::Rgba8(b.into_raw()),
            DynamicImage::ImageRgb16(b) => Pixels::Rgb16(b.into_raw()),
            DynamicImage::ImageRgba16(b) => Pixels::Rgba16(b.into_raw()),
            DynamicImage::ImageLuma8(b) => {
                Pixels::Rgb8(DynamicImage::ImageLuma8(b).to_rgb8().into_raw())
            }
            DynamicImage::ImageLumaA8(b) => {
                Pixels::Rgba8(DynamicImage::ImageLumaA8(b).to_rgba8().into_raw())
            }
            DynamicImage::ImageLuma16(b) => {
                Pixels::Rgb16(DynamicImage::ImageLuma16(b).to_rgb16().into_raw())
            }
            DynamicImage::ImageLumaA16(b) => {
                Pixels::Rgba16(DynamicImage::ImageLumaA16(b).to_rgba16().into_raw())
            }
            other => {
                if other.color().has_alpha() {
                    Pixels::Rgba16(other.to_rgba16().into_raw())
                } else {
                    Pixels::Rgb16(other.to_rgb16().into_raw())
                }
            }
        };
        Image {
            pixels,
            width,
            height,
            icc,
            icc_source,
            capture,
            orientation_applied: true,
            color_converted: None,
        }
    }
    pub(crate) fn to_dynamic(&self) -> DynamicImage {
        match &self.pixels {
            Pixels::Rgb8(v) => DynamicImage::ImageRgb8(
                image::RgbImage::from_raw(self.width, self.height, v.clone()).expect("size"),
            ),
            Pixels::Rgba8(v) => DynamicImage::ImageRgba8(
                image::RgbaImage::from_raw(self.width, self.height, v.clone()).expect("size"),
            ),
            Pixels::Rgb16(v) => DynamicImage::ImageRgb16(
                image::ImageBuffer::from_raw(self.width, self.height, v.clone()).expect("size"),
            ),
            Pixels::Rgba16(v) => DynamicImage::ImageRgba16(
                image::ImageBuffer::from_raw(self.width, self.height, v.clone()).expect("size"),
            ),
        }
    }
}

pub struct Decoder;

impl Decoder {
    pub fn probe(path: &Path) -> Result<Header, Event> {
        header::probe(path)
    }
    pub fn validate_image(
        path: &Path,
        formats: &[header::Format],
        max_bytes: u64,
        max_px_side: u32,
    ) -> Result<Header, Event> {
        header::validate_image(path, formats, max_bytes, max_px_side)
    }

    /// 読み込みの上限は見出しからの見積もり。画素を読めない入力は IMG-006。壊れていれば IMG-005。
    pub fn decode(path: &Path) -> Result<Image, Event> {
        let h = header::probe(path)?;
        if h.kind != InputKind::Decodable {
            return Err(img(6));
        }
        let file = std::fs::File::open(path).map_err(|_| img(5))?;
        let mut dec = header::decoder_for(h.format.ok_or_else(|| img(6))?, BufReader::new(file))?;
        // 見出しの項目（ICC・向き）は上限を掛ける前に読む（TIFF は上限が IFD の値の大きさにも効く）
        let icc = dec.icc_profile().ok().flatten();
        let orientation = dec
            .orientation()
            .unwrap_or(image::metadata::Orientation::NoTransforms);
        let mut limits = Limits::no_limits();
        limits.max_alloc = Some(h.memory_estimate().max(1 << 20));
        dec.set_limits(limits).map_err(|_| img(4))?;
        let mut d = DynamicImage::from_decoder(dec).map_err(|e| {
            tracing::info!(error = %e, "decode");
            img(5)
        })?;
        d.apply_orientation(orientation);
        let (icc, icc_source) = match icc {
            // 判定は復号の時に1度だけ（どの変換の道でも同じ判定にする。段2設計）。
            Some(p) if crate::color::icc_usable(&p) => (Some(p), IccSource::Embedded),
            Some(p) => {
                tracing::info!(
                    error_number = "IMG-009",
                    "cannot use the embedded ICC; treated as sRGB"
                );
                (Some(p), IccSource::Unusable)
            }
            None => {
                let adobe = h
                    .exif
                    .as_ref()
                    .map(|e| {
                        e.color_space == Some(0xFFFF) && e.interop_index.as_deref() == Some("R03")
                    })
                    .unwrap_or(false);
                if adobe {
                    (
                        crate::color::adobe_rgb_icc().ok(),
                        IccSource::InferredAdobeRgb,
                    )
                } else {
                    (None, IccSource::AssumedSrgb)
                }
            }
        };
        let capture = h.exif.map(|e| e.capture).unwrap_or_default();
        Ok(Image::from_dynamic(d, icc, icc_source, capture))
    }
}
