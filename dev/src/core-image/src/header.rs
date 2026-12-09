// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-061・B-070：見出しの確かめ（第1章 10.6、第3章 2）。画素は読まない。

use std::io::BufReader;
use std::path::Path;

use core_common::error::Event;
use image::{ExtendedColorType, ImageDecoder, ImageFormat, ImageReader};

use crate::exif::{self, ExifSummary};
use crate::img;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Jpeg,
    Png,
    Tiff,
    WebP,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Format::Jpeg => "jpg",
            Format::Png => "png",
            Format::Tiff => "tif",
            Format::WebP => "webp",
        }
    }
    fn from_image(f: ImageFormat) -> Option<Format> {
        match f {
            ImageFormat::Jpeg => Some(Format::Jpeg),
            ImageFormat::Png => Some(Format::Png),
            ImageFormat::Tiff => Some(Format::Tiff),
            ImageFormat::WebP => Some(Format::WebP),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputKind {
    /// 画素を読める（JPEG・PNG・TIFF・WebP の RGB・灰色）。
    Decodable,
    /// 原本の指紋だけ（RAW・HEIC・CMYK の TIFF・その他）。
    FingerprintOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorModel {
    Rgb,
    Gray,
    Cmyk,
    Unknown,
}

/// 第3章 2 の上限（初期値）。
pub(crate) const MAX_FILE_BYTES: u64 = 200 * 1024 * 1024;
pub(crate) const MAX_PIXELS: u64 = 100_000_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub kind: InputKind,
    pub format: Option<Format>,
    pub width: u32,
    pub height: u32,
    pub bytes: u64,
    pub bit_depth: u8,
    pub color_model: ColorModel,
    pub has_alpha: bool,
    /// EXIF の DateTimeOriginal（`YYYY:MM:DD HH:MM:SS` のまま）。
    pub taken_at: Option<String>,
    pub exif: Option<ExifSummary>,
}

impl Header {
    /// 縦×横×1画素のバイト数（8ビットは4、16ビットは8。第3章 2）。
    pub fn memory_estimate(&self) -> u64 {
        let per = if self.bit_depth > 8 { 8 } else { 4 };
        self.width as u64 * self.height as u64 * per
    }
}

fn classify(ct: ExtendedColorType) -> (u8, ColorModel, bool) {
    use ExtendedColorType as E;
    match ct {
        E::L8 => (8, ColorModel::Gray, false),
        E::La8 => (8, ColorModel::Gray, true),
        E::Rgb8 | E::Bgr8 => (8, ColorModel::Rgb, false),
        E::Rgba8 | E::Bgra8 => (8, ColorModel::Rgb, true),
        E::L16 => (16, ColorModel::Gray, false),
        E::La16 => (16, ColorModel::Gray, true),
        E::Rgb16 => (16, ColorModel::Rgb, false),
        E::Rgba16 => (16, ColorModel::Rgb, true),
        E::L1 | E::L2 | E::L4 => (8, ColorModel::Gray, false),
        E::La1 | E::La2 | E::La4 => (8, ColorModel::Gray, true),
        E::Rgb1 | E::Rgb2 | E::Rgb4 => (8, ColorModel::Rgb, false),
        E::Rgba1 | E::Rgba2 | E::Rgba4 => (8, ColorModel::Rgb, true),
        E::Cmyk8 => (8, ColorModel::Cmyk, false),
        E::Rgb32F => (16, ColorModel::Rgb, false),
        E::Rgba32F => (16, ColorModel::Rgb, true),
        _ => (8, ColorModel::Unknown, false),
    }
}

/// 形式ごとの復号器（`ImageReader::into_decoder` の包みは TIFF の ICC を返さないため、形式を見て直に作る）。
pub(crate) fn decoder_for<'a, R: std::io::BufRead + std::io::Seek + 'a>(
    format: Format,
    r: R,
) -> Result<Box<dyn ImageDecoder + 'a>, Event> {
    Ok(match format {
        Format::Jpeg => Box::new(image::codecs::jpeg::JpegDecoder::new(r).map_err(|_| img(5))?),
        Format::Png => Box::new(image::codecs::png::PngDecoder::new(r).map_err(|_| img(5))?),
        Format::Tiff => Box::new(image::codecs::tiff::TiffDecoder::new(r).map_err(|_| img(5))?),
        Format::WebP => Box::new(image::codecs::webp::WebPDecoder::new(r).map_err(|_| img(5))?),
    })
}

/// 先頭のバイトから形式。
pub(crate) fn guess_format(path: &Path) -> Result<Option<Format>, Event> {
    let file = std::fs::File::open(path).map_err(|_| img(5))?;
    let reader = ImageReader::new(BufReader::new(file))
        .with_guessed_format()
        .map_err(|_| img(5))?;
    Ok(reader.format().and_then(Format::from_image))
}

/// 見出しだけ読む。形式が分からない・CMYK は `FingerprintOnly`。
pub fn probe(path: &Path) -> Result<Header, Event> {
    let bytes = std::fs::metadata(path).map_err(|_| img(5))?.len();
    if bytes > MAX_FILE_BYTES {
        return Err(img(3));
    }
    let Some(format) = guess_format(path)? else {
        return Ok(Header {
            kind: InputKind::FingerprintOnly,
            format: None,
            width: 0,
            height: 0,
            bytes,
            bit_depth: 0,
            color_model: ColorModel::Unknown,
            has_alpha: false,
            taken_at: None,
            exif: None,
        });
    };
    let file = std::fs::File::open(path).map_err(|_| img(5))?;
    let mut dec = decoder_for(format, BufReader::new(file))?;
    let (width, height) = dec.dimensions();
    if width as u64 * height as u64 > MAX_PIXELS {
        return Err(img(4));
    }
    let (bit_depth, color_model, has_alpha) = classify(dec.original_color_type());
    let exif = dec
        .exif_metadata()
        .ok()
        .flatten()
        .and_then(|b| exif::parse(&b));
    let taken_at = exif
        .as_ref()
        .and_then(|e| e.capture.date_time_original.clone());
    let kind = if matches!(color_model, ColorModel::Cmyk | ColorModel::Unknown) {
        InputKind::FingerprintOnly
    } else {
        InputKind::Decodable
    };
    Ok(Header {
        kind,
        format: Some(format),
        width,
        height,
        bytes,
        bit_depth,
        color_model,
        has_alpha,
        taken_at,
        exif,
    })
}

/// 上限が呼ぶ側の節にあるもの（画像の層：第4章 5、QR の画像：第1章 10.10）。
pub fn validate_image(
    path: &Path,
    formats: &[Format],
    max_bytes: u64,
    max_px_side: u32,
) -> Result<Header, Event> {
    let bytes = std::fs::metadata(path).map_err(|_| img(5))?.len();
    if bytes > max_bytes {
        return Err(img(3));
    }
    let h = probe(path)?;
    match h.format {
        Some(f) if formats.contains(&f) && h.kind == InputKind::Decodable => {}
        _ => return Err(img(6)),
    }
    if h.width > max_px_side || h.height > max_px_side {
        return Err(img(4));
    }
    Ok(h)
}
