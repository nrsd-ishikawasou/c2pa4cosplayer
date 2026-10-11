// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 組み立てに要るテンプレートの写し（第4章 4.1、15.1）。core-work が作り、本ブロックが受ける（段1設計 1）。

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::style::{Anchor, DateFormat, Placement, Recolor, TextStyle, Tiling};

/// 描いた面：straight α の RGBA 8ビット、行の順。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl RgbaImage {
    pub fn new(width: u32, height: u32) -> RgbaImage {
        RgbaImage {
            width,
            height,
            rgba: vec![0; (width as usize) * (height as usize) * 4],
        }
    }
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.width + x) * 4) as usize;
        [
            self.rgba[i],
            self.rgba[i + 1],
            self.rgba[i + 2],
            self.rgba[i + 3],
        ]
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TemplateSnapshot {
    pub blocks: Vec<Block>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Block {
    pub id: String,
    pub name: String,
    pub anchor: Anchor,
    /// 基準点からの余白（横・縦。短辺に対する割合）。
    pub inset: (f32, f32),
    pub rotation: f32,
    pub auto_place: bool,
    pub placement: Placement,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tile: Option<Tiling>,
    /// 手前から奥の順。
    pub layers: Vec<Layer>,
    /// 写真ごとの手直しの倍率（無ければ1）。
    #[serde(default = "one")]
    pub scale: f32,
}

fn one() -> f32 {
    1.0
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Layer {
    pub id: String,
    pub name: String,
    pub visible: bool,
    pub locked: bool,
    pub opacity: f32,
    /// まとまりの左上からの位置（短辺に対する割合）。
    pub offset: (f32, f32),
    pub rotation: f32,
    #[serde(flatten)]
    pub kind: LayerKind,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum LayerKind {
    /// JSON は `kind: "text"` と `TextLayer` の欄が同じ段に並ぶ（flatten。2026-10-12：newtype の変種だと specta が外付けの形に誤って写すため struct の変種に）。
    Text {
        #[serde(flatten)]
        text: TextLayer,
    },
    Image {
        #[serde(flatten)]
        image: ImageLayer,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct TextLayer {
    /// `{差し込み}` を含む。中括弧そのものは `{{` `}}`。
    pub content: String,
    pub style: TextStyle,
    #[serde(default)]
    pub date_format: DateFormat,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ImageLayer {
    /// 素材の SHA-256（第4章 5）。
    pub asset: String,
    /// 幅（短辺に対する割合）。
    pub width: f32,
    #[serde(default)]
    pub recolor: Recolor,
    /// 素材の画素（core-work が読んで入れる。記録には出さない）。
    #[serde(skip)]
    pub image: Option<Arc<RgbaImage>>,
}

/// 差し込みの値。無い値は None（その行を描かない。第4章 3.1）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inserts {
    pub values: BTreeMap<String, Option<String>>,
}

impl Inserts {
    pub fn set(&mut self, name: &str, value: Option<&str>) {
        self.values
            .insert(name.to_string(), value.map(str::to_string));
    }
}

/// 線上の形：`kind` の印と `TextLayer`／`ImageLayer` の欄が同じ段に並ぶ（flatten）。specta-serde 0.0.12 は変種の中の flatten を写せないので、
/// TypeScript の形を文字で書く（第17稿 5.1。2026-10-12）。`T` は生成物の根の名前空間。
#[cfg(feature = "specta")]
impl specta::Type for LayerKind {
    fn definition(types: &mut specta::Types) -> specta::datatype::DataType {
        // 参照先の型を集めておく（名前空間に出すため）
        let _ = <TextLayer as specta::Type>::definition(types);
        let _ = <ImageLayer as specta::Type>::definition(types);
        specta::datatype::DataType::Reference(specta_typescript::define(
            "(({ kind: \"text\" } & T.core_render.snapshot.TextLayer) | ({ kind: \"image\" } & T.core_render.snapshot.ImageLayer))",
        ))
    }
}
