// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 書き出しの型（第4章 14.1。段1設計 12）。

use core_image::Format;
use serde::{Deserialize, Serialize};

/// SNS 用・自分で決めるの形式（第4章 14.1）。受け渡し用は元の形式で `None`。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "kebab-case")]
pub enum OutputFormat {
    Jpeg,
    Png,
}

impl OutputFormat {
    pub fn format(self) -> Format {
        match self {
            OutputFormat::Jpeg => Format::Jpeg,
            OutputFormat::Png => Format::Png,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "kebab-case")]
pub enum PresetId {
    X,
    Instagram,
    Weibo,
    Xiaohongshu,
    Pixiv,
    Patreon,
    Delivery,
    Custom(String),
}

impl PresetId {
    pub fn is_delivery(&self) -> bool {
        matches!(self, PresetId::Delivery)
    }
    /// 出力のフォルダーの名前（第3章 10.1 の `<型>`）。
    pub fn folder_name(&self) -> String {
        match self {
            PresetId::X => "X".into(),
            PresetId::Instagram => "Instagram".into(),
            PresetId::Weibo => "Weibo".into(),
            PresetId::Xiaohongshu => "Xiaohongshu".into(),
            PresetId::Pixiv => "pixiv".into(),
            PresetId::Patreon => "Patreon".into(),
            PresetId::Delivery => "delivery".into(),
            PresetId::Custom(n) => n.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ExportPreset {
    pub id: PresetId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub long_edge: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    /// 受け渡し用は `None`（元の形式）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<OutputFormat>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "specta", specta(type = Option<core_common::specta::Num64>))]
    pub max_bytes: Option<u64>,
    /// 縦横比の範囲（幅/高さ の最小と最大）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aspect_range: Option<(f32, f32)>,
    #[serde(default = "quality_floor")]
    pub quality_floor: u8,
}

fn quality_floor() -> u8 {
    80
}

impl ExportPreset {
    /// 第4章 14.1 の表。
    pub fn builtin() -> Vec<ExportPreset> {
        let jpeg = Some(OutputFormat::Jpeg);
        vec![
            ExportPreset {
                id: PresetId::X,
                long_edge: Some(2048),
                width: None,
                format: jpeg,
                max_bytes: Some(5 * 1024 * 1024),
                aspect_range: None,
                quality_floor: 80,
            },
            ExportPreset {
                id: PresetId::Instagram,
                long_edge: None,
                width: Some(1080),
                format: jpeg,
                max_bytes: None,
                aspect_range: Some((0.75, 1.91)),
                quality_floor: 80,
            },
            ExportPreset {
                id: PresetId::Weibo,
                long_edge: Some(2048),
                width: None,
                format: jpeg,
                max_bytes: Some(20 * 1024 * 1024 - 1),
                aspect_range: None,
                quality_floor: 80,
            },
            ExportPreset {
                id: PresetId::Xiaohongshu,
                long_edge: None,
                width: Some(1080),
                format: jpeg,
                max_bytes: None,
                aspect_range: None,
                quality_floor: 80,
            },
            ExportPreset {
                id: PresetId::Pixiv,
                long_edge: Some(2048),
                width: None,
                format: jpeg,
                max_bytes: Some(32 * 1024 * 1024),
                aspect_range: None,
                quality_floor: 80,
            },
            ExportPreset {
                id: PresetId::Patreon,
                long_edge: Some(1920),
                width: None,
                format: jpeg,
                max_bytes: None,
                aspect_range: None,
                quality_floor: 80,
            },
            ExportPreset {
                id: PresetId::Delivery,
                long_edge: None,
                width: None,
                format: None,
                max_bytes: None,
                aspect_range: None,
                quality_floor: 80,
            },
        ]
    }

    /// 出力の大きさ（受け渡し用・原寸は `None`）。
    pub(crate) fn target_size(
        &self,
        width: u32,
        height: u32,
    ) -> Option<core_image::resample::Size> {
        use core_image::resample::Size;
        if let Some(l) = self.long_edge {
            return Some(Size::fit_long(width, height, l.min(width.max(height))));
        }
        if let Some(w) = self.width {
            let w = w.min(width);
            let h = ((height as u64 * w as u64) / width.max(1) as u64).max(1) as u32;
            return Some(Size {
                width: w,
                height: h,
            });
        }
        None
    }

    pub(crate) fn aspect_ok(&self, width: u32, height: u32) -> bool {
        match self.aspect_range {
            Some((lo, hi)) => {
                let r = width as f32 / height.max(1) as f32;
                r >= lo - 1e-3 && r <= hi + 1e-3
            }
            None => true,
        }
    }
}
