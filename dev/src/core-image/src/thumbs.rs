// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-069：縮小の画像とプレビュー（第4章 14.3、9.4）。置き場は呼ぶ側。

use std::path::{Path, PathBuf};

use core_common::error::{Category, Event};

use crate::color::{default_engine, srgb_icc};
use crate::encode::{EncodeSettings, Encoder};
use crate::header::Format;
use crate::image::{Decoder, Image};
use crate::img;
use crate::resample::{Lanczos3, Resampler, Size};

pub const THUMB_SHORT_SIDE: u32 = 512;
pub const PREVIEW_LONG_SIDE: u32 = 2560;
pub(crate) const PREVIEW_QUALITY: u8 = 85;

/// キャッシュのフォルダー・ファイルを書けない：空き・権限の正常系（台帳 STO-006）。部品の異常（IMG-007）にしない
/// （実装の監査 R1）。
fn write_failed() -> Event {
    Event::new(Category::STO, 6)
}

pub struct Thumbs;

impl Thumbs {
    fn jpeg_srgb(image: &Image, size: Size, display_icc: Option<&[u8]>) -> Result<Vec<u8>, Event> {
        let small = Lanczos3.resize(image, size);
        let engine = default_engine();
        let converted = match display_icc {
            Some(icc) => engine.convert_to(&small, icc)?,
            None => engine.to_srgb(&small)?,
        };
        let eight = converted.to_8bit();
        let settings = EncodeSettings {
            jpeg_quality: PREVIEW_QUALITY,
            chroma_subsampling: false,
            progressive: false,
            embed_icc: Some(display_icc.map(|i| i.to_vec()).unwrap_or(srgb_icc()?)),
            tiff: crate::encode::TiffCompression::Deflate,
            webp_lossless: true,
        };
        Encoder::encode(&eight, Format::Jpeg, &settings, None)
    }

    /// 縮小の画像（短辺 `short_side`）。`cache_dir/<写真の SHA-256>.jpg` に置き、画像も返す。
    pub fn thumbnail(
        path: &Path,
        short_side: u32,
        cache_dir: &Path,
    ) -> Result<(Image, PathBuf), Event> {
        let hash = core_common::hash::sha256_file(path).map_err(|_| img(5))?;
        let dest = cache_dir.join(format!("{}.jpg", core_common::hash::hex(&hash)));
        let image = Decoder::decode(path)?;
        let size = Size::fit_short(image.width, image.height, short_side);
        let small = Lanczos3.resize(&image, size);
        if !dest.exists() {
            let bytes = Self::jpeg_srgb(&image, size, None)?;
            std::fs::create_dir_all(cache_dir).map_err(|_| write_failed())?;
            core_common::atomic::replace_file(&dest, &bytes).map_err(|_| write_failed())?;
        }
        Ok((small, dest))
    }

    /// プレビュー（長辺 `long_side`、JPEG 品質85）。画面の ICC があればそれに、無ければ sRGB に変換する。
    pub fn preview_jpeg(
        path: &Path,
        long_side: u32,
        cache_dir: &Path,
        display_icc: Option<&[u8]>,
    ) -> Result<PathBuf, Event> {
        let hash = core_common::hash::sha256_file(path).map_err(|_| img(5))?;
        let suffix = display_icc
            .map(|i| core_common::hash::hex(&core_common::hash::sha256(i))[..8].to_string())
            .unwrap_or_else(|| "srgb".to_string());
        let dest = cache_dir.join(format!(
            "{}-{long_side}-{suffix}.jpg",
            core_common::hash::hex(&hash)
        ));
        if dest.exists() {
            return Ok(dest);
        }
        let image = Decoder::decode(path)?;
        let size = Size::fit_long(image.width, image.height, long_side);
        let bytes = Self::jpeg_srgb(&image, size, display_icc)?;
        std::fs::create_dir_all(cache_dir).map_err(|_| write_failed())?;
        core_common::atomic::replace_file(&dest, &bytes).map_err(|_| write_failed())?;
        Ok(dest)
    }
}
