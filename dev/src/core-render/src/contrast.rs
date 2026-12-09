// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-114：文字の色の「自動」と読みやすさ（第4章 3.2。WCAG の相対輝度とコントラスト比）。

use core_common::qr::Pixels8;

use crate::style::Color;

/// 相対輝度の境（(1.05)/(L+0.05) = (L+0.05)/0.05 の解）。
pub(crate) const AUTO_THRESHOLD: f32 = 0.179;
/// 読みやすさの確かめの比（初期値）。
pub(crate) const MIN_CONTRAST: f32 = 3.0;

pub trait ContrastRule: Send + Sync {
    /// 背景の平均の色に対して白か黒。
    fn auto_color(&self, bg: Color) -> Color;
    fn contrast_ratio(&self, a: Color, b: Color) -> f32;
}

pub struct Wcag;

impl ContrastRule for Wcag {
    fn auto_color(&self, bg: Color) -> Color {
        if bg.luminance() >= AUTO_THRESHOLD {
            Color::BLACK
        } else {
            Color::WHITE
        }
    }
    fn contrast_ratio(&self, a: Color, b: Color) -> f32 {
        let (la, lb) = (a.luminance(), b.luminance());
        let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    }
}

/// 枠の中の画素の平均の色（枠は写真の中に収めて数える。空なら灰）。
pub(crate) fn average_color(pixels: &Pixels8, x: i32, y: i32, w: u32, h: u32) -> Color {
    let x0 = x.max(0) as u32;
    let y0 = y.max(0) as u32;
    let x1 = ((x + w as i32).max(0) as u32).min(pixels.width);
    let y1 = ((y + h as i32).max(0) as u32).min(pixels.height);
    if x1 <= x0 || y1 <= y0 {
        return Color::rgb(128, 128, 128);
    }
    let (mut r, mut g, mut b, mut n) = (0u64, 0u64, 0u64, 0u64);
    for yy in y0..y1 {
        let row = (yy * pixels.width) as usize * 3;
        for xx in x0..x1 {
            let i = row + xx as usize * 3;
            r += pixels.rgb[i] as u64;
            g += pixels.rgb[i + 1] as u64;
            b += pixels.rgb[i + 2] as u64;
            n += 1;
        }
    }
    Color::rgb((r / n) as u8, (g / n) as u8, (b / n) as u8)
}
