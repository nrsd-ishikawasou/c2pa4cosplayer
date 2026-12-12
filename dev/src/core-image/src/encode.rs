// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-065：符号化（第3章 8.5、第4章 14.3）。JPEG は jpeg-encoder、PNG・WebP は image、TIFF は tiff の部品でタグも書く。

use std::io::Cursor;

use core_common::error::Event;
use image::ImageEncoder;

use crate::header::Format;
use crate::image::{Image, Pixels};
use crate::xmp::RightsFields;
use crate::{component_fault, img};

const WHAT: &str = "encode";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TiffCompression {
    Deflate,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncodeSettings {
    pub jpeg_quality: u8,
    /// 真なら色を間引く。受け渡し用・SNS 用とも偽（4:4:4）。
    pub chroma_subsampling: bool,
    pub progressive: bool,
    pub embed_icc: Option<Vec<u8>>,
    pub tiff: TiffCompression,
    pub webp_lossless: bool,
}

impl EncodeSettings {
    /// 第3章 8.5 の表（受け渡し用）。ICC は呼ぶ側が元の ICC を入れる。
    pub fn for_delivery(_format: Format) -> EncodeSettings {
        EncodeSettings {
            jpeg_quality: 95,
            chroma_subsampling: false,
            progressive: true,
            embed_icc: None,
            tiff: TiffCompression::Deflate,
            webp_lossless: true,
        }
    }
    /// 第4章 14.3（SNS 用の JPEG）。sRGB の ICC を呼ぶ側が入れる。
    pub fn for_social() -> EncodeSettings {
        EncodeSettings {
            jpeg_quality: 92,
            chroma_subsampling: false,
            progressive: true,
            embed_icc: None,
            tiff: TiffCompression::Deflate,
            webp_lossless: true,
        }
    }
    pub fn with_icc(mut self, icc: Option<Vec<u8>>) -> EncodeSettings {
        self.embed_icc = icc;
        self
    }
}

/// TIFF のタグに書く権利の項目（第3章 3.6.1）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TiffTags {
    pub xmp: String,
    pub artist: String,
    pub copyright: String,
}

pub struct Encoder;

const TAG_XMP: u16 = 700;

impl Encoder {
    pub fn encode(
        image: &Image,
        format: Format,
        settings: &EncodeSettings,
        tiff_tags: Option<&TiffTags>,
    ) -> Result<Vec<u8>, Event> {
        match format {
            Format::Jpeg => Self::jpeg(image, settings),
            Format::Png => Self::png(image, settings),
            Format::Tiff => Self::tiff(image, settings, tiff_tags),
            Format::WebP => Self::webp(image, settings),
        }
    }

    fn jpeg(image: &Image, s: &EncodeSettings) -> Result<Vec<u8>, Event> {
        use jpeg_encoder::{ColorType, Encoder as JE, SamplingFactor};
        let img8 = image.to_8bit();
        let (data, ct): (Vec<u8>, ColorType) = match &img8.pixels {
            Pixels::Rgb8(v) => (v.clone(), ColorType::Rgb),
            Pixels::Rgba8(v) => (v.clone(), ColorType::Rgba),
            _ => unreachable!(),
        };
        let mut out = Vec::new();
        let mut enc = JE::new(&mut out, s.jpeg_quality);
        enc.set_sampling_factor(if s.chroma_subsampling {
            SamplingFactor::F_2_2
        } else {
            SamplingFactor::F_1_1
        });
        enc.set_progressive(s.progressive);
        if let Some(icc) = &s.embed_icc {
            enc.add_icc_profile(icc)
                .map_err(|_| component_fault(WHAT))?;
        }
        // jpeg-encoder の縦横は u16（JPEG の上限 65535）。黙って切り詰めない（段2設計の確かめ）。
        let w = u16::try_from(image.width).map_err(|_| component_fault(WHAT))?;
        let h = u16::try_from(image.height).map_err(|_| component_fault(WHAT))?;
        enc.encode(&data, w, h, ct)
            .map_err(|_| component_fault(WHAT))?;
        Ok(out)
    }

    fn png(image: &Image, s: &EncodeSettings) -> Result<Vec<u8>, Event> {
        use image::codecs::png::{CompressionType, FilterType, PngEncoder};
        let mut out = Cursor::new(Vec::new());
        let mut enc =
            PngEncoder::new_with_quality(&mut out, CompressionType::Default, FilterType::Adaptive);
        if let Some(icc) = &s.embed_icc {
            enc.set_icc_profile(icc.clone())
                .map_err(|_| component_fault(WHAT))?;
        }
        let d = image.to_dynamic();
        enc.write_image(d.as_bytes(), image.width, image.height, d.color().into())
            .map_err(|_| component_fault(WHAT))?;
        Ok(out.into_inner())
    }

    fn webp(image: &Image, s: &EncodeSettings) -> Result<Vec<u8>, Event> {
        use image::codecs::webp::WebPEncoder;
        let img8 = image.to_8bit();
        let d = img8.to_dynamic();
        let mut out = Cursor::new(Vec::new());
        let enc = WebPEncoder::new_lossless(&mut out);
        enc.write_image(d.as_bytes(), image.width, image.height, d.color().into())
            .map_err(|_| component_fault(WHAT))?;
        let bytes = out.into_inner();
        match &s.embed_icc {
            Some(icc) => crate::metadata::webp_set_icc(&bytes, icc),
            None => Ok(bytes),
        }
    }

    fn tiff(image: &Image, s: &EncodeSettings, tags: Option<&TiffTags>) -> Result<Vec<u8>, Event> {
        use tiff::encoder::colortype::{RGB16, RGB8, RGBA16, RGBA8};
        use tiff::encoder::compression::DeflateLevel;
        use tiff::encoder::{Compression, TiffEncoder};
        use tiff::tags::Tag;
        let mut out = Cursor::new(Vec::new());
        let mut enc = TiffEncoder::new(&mut out)
            .map_err(|_| component_fault(WHAT))?
            .with_compression(Compression::Deflate(DeflateLevel::default()));
        macro_rules! write_with {
            ($ct:ty, $data:expr) => {{
                let mut im = enc.new_image::<$ct>(image.width, image.height).map_err(|_| component_fault(WHAT))?;
                let dir = im.encoder();
                if let Some(t) = tags {
                    // 文字はバイト列（型 BYTE、末尾 NUL）で書く：tiff の str は ASCII に限られ、ハンドルネームの UTF-8 を書けない
                    let nul = |s: &str| {
                        let mut v = s.as_bytes().to_vec();
                        v.push(0);
                        v
                    };
                    dir.write_tag(Tag::Unknown(TAG_XMP), t.xmp.as_bytes()).map_err(|_| component_fault(WHAT))?;
                    dir.write_tag(Tag::Artist, &nul(&t.artist)[..]).map_err(|_| component_fault(WHAT))?;
                    dir.write_tag(Tag::Copyright, &nul(&t.copyright)[..]).map_err(|_| component_fault(WHAT))?;
                }
                if let Some(icc) = &s.embed_icc {
                    dir.write_tag(Tag::IccProfile, &icc[..]).map_err(|_| component_fault(WHAT))?;
                }
                im.write_data($data).map_err(|_| component_fault(WHAT))?;
            }};
        }
        match &image.pixels {
            Pixels::Rgb8(v) => write_with!(RGB8, v),
            Pixels::Rgba8(v) => write_with!(RGBA8, v),
            Pixels::Rgb16(v) => write_with!(RGB16, v),
            Pixels::Rgba16(v) => write_with!(RGBA16, v),
        }
        Ok(out.into_inner())
    }
}

/// （XMP、Artist、Copyright）。
pub type TiffTexts = (Option<String>, Option<String>, Option<String>);

/// TIFF の権利のタグを読む（読み戻しの検証）。
pub(crate) fn read_tiff_tags(bytes: &[u8]) -> Result<TiffTexts, Event> {
    use tiff::decoder::Decoder;
    use tiff::tags::Tag;
    let mut dec = Decoder::new(Cursor::new(bytes)).map_err(|_| img(5))?;
    let get = |dec: &mut Decoder<Cursor<&[u8]>>, tag: Tag| -> Option<String> {
        dec.get_tag_ascii_string(tag).ok().or_else(|| {
            dec.get_tag_u8_vec(tag).ok().map(|v| {
                String::from_utf8_lossy(&v)
                    .trim_end_matches('\0')
                    .to_string()
            })
        })
    };
    let xmp = get(&mut dec, Tag::Unknown(TAG_XMP));
    let artist = get(&mut dec, Tag::Artist);
    let copyright = get(&mut dec, Tag::Copyright);
    Ok((xmp, artist, copyright))
}

/// `RightsFields` から TIFF のタグに書く3つ。
pub fn tiff_tags_of(f: &RightsFields, keep: &crate::exif::CaptureFields) -> TiffTags {
    TiffTags {
        xmp: crate::xmp::build(f, keep),
        artist: f.exif_artist.clone(),
        copyright: f.exif_copyright.clone(),
    }
}
