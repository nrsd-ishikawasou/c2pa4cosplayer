// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 容量の上限に収める（第4章 14.1。段1設計 12）。

use core_common::error::Event;
use core_image::encode::{EncodeSettings, Encoder, TiffTags};
use core_image::{Format, Image};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fitted {
    pub bytes: Vec<u8>,
    pub quality: u8,
    /// 下限の品質でも上限を超えた（INP-018。知らせて出す）。
    pub over_limit: bool,
}

pub trait SizeFitter: Send + Sync {
    fn fit(
        &self,
        image: &Image,
        format: Format,
        settings: &EncodeSettings,
        max_bytes: Option<u64>,
        quality_floor: u8,
        tiff: Option<&TiffTags>,
    ) -> Result<Fitted, Event>;
}

/// 品質を2ずつ下げる（下限80）。
pub struct StepDown;

impl SizeFitter for StepDown {
    fn fit(
        &self,
        image: &Image,
        format: Format,
        settings: &EncodeSettings,
        max_bytes: Option<u64>,
        quality_floor: u8,
        tiff: Option<&TiffTags>,
    ) -> Result<Fitted, Event> {
        let mut s = settings.clone();
        loop {
            let bytes = Encoder::encode(image, format, &s, tiff)?;
            let over = max_bytes.is_some_and(|m| bytes.len() as u64 > m);
            if !over || format != Format::Jpeg || s.jpeg_quality <= quality_floor {
                if over {
                    tracing::info!(
                        error_number = "INP-018",
                        bytes = bytes.len(),
                        "over size limit at quality floor"
                    );
                }
                return Ok(Fitted {
                    bytes,
                    quality: s.jpeg_quality,
                    over_limit: over,
                });
            }
            s.jpeg_quality = s.jpeg_quality.saturating_sub(2).max(quality_floor);
        }
    }
}
