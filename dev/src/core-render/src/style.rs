// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 書式・置き方の型（第4章 3.2、7.1、7.4）。serde の名前は第4章 15.1 の列挙。

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "kebab-case")]
pub enum Anchor {
    TopLeft,
    Top,
    TopRight,
    Left,
    Center,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

impl Anchor {
    /// (横, 縦) の 0・0.5・1。
    pub fn factors(self) -> (f32, f32) {
        match self {
            Anchor::TopLeft => (0.0, 0.0),
            Anchor::Top => (0.5, 0.0),
            Anchor::TopRight => (1.0, 0.0),
            Anchor::Left => (0.0, 0.5),
            Anchor::Center => (0.5, 0.5),
            Anchor::Right => (1.0, 0.5),
            Anchor::BottomLeft => (0.0, 1.0),
            Anchor::Bottom => (0.5, 1.0),
            Anchor::BottomRight => (1.0, 1.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "kebab-case")]
pub enum Placement {
    #[default]
    Single,
    Tile,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "kebab-case")]
pub enum Pattern {
    Grid,
    #[default]
    Diagonal,
}

/// 敷き詰め（第4章 7.4 の表）。間隔は写真の短辺に対する割合。
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Tiling {
    pub pattern: Pattern,
    pub angle: f32,
    pub spacing: (f32, f32),
    pub opacity: f32,
}

impl Default for Tiling {
    fn default() -> Self {
        Tiling {
            pattern: Pattern::Diagonal,
            angle: -30.0,
            spacing: (0.25, 0.25),
            opacity: 0.2,
        }
    }
}

/// sRGB の色（DD-4-12）。serde は `#RRGGBB`。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Color {
    pub const WHITE: Color = Color {
        r: 255,
        g: 255,
        b: 255,
    };
    pub const BLACK: Color = Color { r: 0, g: 0, b: 0 };
    pub fn rgb(r: u8, g: u8, b: u8) -> Color {
        Color { r, g, b }
    }
    pub fn parse(s: &str) -> Option<Color> {
        let h = s.strip_prefix('#')?;
        if h.len() != 6 {
            return None;
        }
        let v = u32::from_str_radix(h, 16).ok()?;
        Some(Color {
            r: (v >> 16) as u8,
            g: (v >> 8) as u8,
            b: v as u8,
        })
    }
    pub fn hex(&self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
    /// WCAG の相対輝度。
    pub fn luminance(&self) -> f32 {
        fn lin(c: u8) -> f32 {
            let v = c as f32 / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * lin(self.r) + 0.7152 * lin(self.g) + 0.0722 * lin(self.b)
    }
    /// 「文字の色の反対」（第4章 3.2）：白↔黒、他は明るさの反対の白か黒。
    pub fn opposite(&self) -> Color {
        if *self == Color::WHITE {
            Color::BLACK
        } else if *self == Color::BLACK {
            Color::WHITE
        } else if self.luminance() >= crate::contrast::AUTO_THRESHOLD {
            Color::BLACK
        } else {
            Color::WHITE
        }
    }
}

impl Serialize for Color {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.hex())
    }
}
impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Color, D::Error> {
        let s = String::deserialize(d)?;
        Color::parse(&s).ok_or_else(|| serde::de::Error::custom("color #RRGGBB"))
    }
}

/// 文字の色：固定、または「自動（白か黒）」。serde は `#RRGGBB` または `auto`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorSpec {
    Fixed(Color),
    Auto,
}

impl Serialize for ColorSpec {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            ColorSpec::Fixed(c) => c.serialize(s),
            ColorSpec::Auto => s.serialize_str("auto"),
        }
    }
}
impl<'de> Deserialize<'de> for ColorSpec {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<ColorSpec, D::Error> {
        let s = String::deserialize(d)?;
        if s == "auto" {
            return Ok(ColorSpec::Auto);
        }
        Color::parse(&s)
            .map(ColorSpec::Fixed)
            .ok_or_else(|| serde::de::Error::custom("color #RRGGBB or auto"))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "kebab-case")]
pub enum Align {
    #[default]
    Start,
    Center,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "kebab-case")]
pub enum Direction {
    #[default]
    Horizontal,
    Vertical,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "kebab-case")]
pub enum DateFormat {
    #[default]
    Iso,
    Ja,
    En,
}

/// フォントの参照（第4章 15.1）。同梱は `sha256` を省く。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct FontRefSpec {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
}

/// 縁取り（外側のみ）。太さは字の大きさに対する割合。色が無ければ「文字の色の反対」。
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Outline {
    pub width: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
}

/// 影。角度は度（0 が右、90 が下）、距離とぼかしは字の大きさに対する割合。
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Shadow {
    pub angle: f32,
    pub distance: f32,
    pub blur: f32,
    pub color: Color,
    pub opacity: f32,
}

/// 背景の板。角の丸みと内側の余白は字の大きさに対する割合。
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Plate {
    pub color: Color,
    pub opacity: f32,
    pub radius: f32,
    pub padding: f32,
}

/// 書式（第4章 3.2 の表）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct TextStyle {
    pub fonts: Vec<FontRefSpec>,
    /// CSS の太さ（100〜900）。無ければフォントの標準。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<u16>,
    pub size_ratio: f32,
    pub color: ColorSpec,
    pub align: Align,
    pub line_height: f32,
    pub letter_spacing: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outline: Option<Outline>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow: Option<Shadow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plate: Option<Plate>,
    pub direction: Direction,
    #[serde(default)]
    pub tcy: bool,
    pub rotation: f32,
    pub opacity: f32,
}

pub const SIZE_MIN: f32 = 0.005;
pub const SIZE_MAX: f32 = 0.20;
pub const OUTLINE_DEFAULT: f32 = 0.06;

impl Default for TextStyle {
    fn default() -> Self {
        TextStyle {
            fonts: Vec::new(),
            weight: None,
            size_ratio: 0.03,
            color: ColorSpec::Auto,
            align: Align::Start,
            line_height: 1.3,
            letter_spacing: 0.0,
            outline: Some(Outline {
                width: OUTLINE_DEFAULT,
                color: None,
            }),
            shadow: None,
            plate: None,
            direction: Direction::Horizontal,
            tcy: false,
            rotation: 0.0,
            opacity: 1.0,
        }
    }
}

/// 画像の層の塗り替え（第4章 5）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "kebab-case")]
pub enum Recolor {
    #[default]
    None,
    White,
    Black,
    Color(Color),
    Auto,
}

/// 線上の形は手書きの serde と同じ文字（`#RRGGBB`、`auto`）なので、TypeScript でも `string`（2026-10-12）。
#[cfg(feature = "specta")]
impl specta::Type for Color {
    fn definition(types: &mut specta::Types) -> specta::datatype::DataType {
        <String as specta::Type>::definition(types)
    }
}
#[cfg(feature = "specta")]
impl specta::Type for ColorSpec {
    fn definition(types: &mut specta::Types) -> specta::datatype::DataType {
        <String as specta::Type>::definition(types)
    }
}
