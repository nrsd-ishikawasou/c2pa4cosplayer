// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-013・B-014：QR の符号化・復号と画素の面の共通の型（第1章 10.10、第3章 5・6）。

use crate::error::{Category, Event};
use crate::url::AppUrl;

/// 読む QR の画像の大きさの上限（第1章 10.10「20MB」。形式は PNG・JPEG。読む口は app-client。段1設計 決め111 は app-client）。
pub const IMAGE_MAX_BYTES: u64 = 20 * 1024 * 1024;
/// 読む QR の画像の縦横の上限（第1章 10.10「縦横8,000画素まで」）。
pub const IMAGE_MAX_SIDE: u32 = 8000;

/// RGB 8ビット、行の順。core-image の Image が作り、core-hash・core-mark が受ける。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pixels8 {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

/// QR のモジュールの行列（段1設計 6）。PNG にするのは呼ぶ側。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QrCode {
    pub width: u32,
    pub modules: Vec<bool>,
}

impl QrCode {
    /// 1モジュール＝1単位、静かな領域4。
    pub fn to_svg(&self) -> String {
        let quiet = 4u32;
        let size = self.width + quiet * 2;
        let mut s = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {size} {size}\" shape-rendering=\"crispEdges\"><rect width=\"{size}\" height=\"{size}\" fill=\"#fff\"/><path fill=\"#000\" d=\""
        );
        for y in 0..self.width {
            for x in 0..self.width {
                if self.modules[(y * self.width + x) as usize] {
                    s.push_str(&format!("M{} {}h1v1h-1z", x + quiet, y + quiet));
                }
            }
        }
        s.push_str("\"/></svg>");
        s
    }
}

/// ISO/IEC 18004、誤り訂正 M、バイトモード。`Import` は拒む（INP-009）。
pub fn encode(url: &AppUrl) -> Result<QrCode, Event> {
    if matches!(url, AppUrl::Import { .. }) {
        return Err(Event::new(Category::INP, 9));
    }
    let code =
        qrcode::QrCode::with_error_correction_level(url.to_url().as_bytes(), qrcode::EcLevel::M)
            .map_err(|_| Event::new(Category::INP, 7))?;
    let modules = code
        .to_colors()
        .into_iter()
        .map(|c| c == qrcode::Color::Dark)
        .collect();
    Ok(QrCode {
        width: code.width() as u32,
        modules,
    })
}

/// 画像の読み込みと上限は呼ぶ側（core-image）。読めなければ INP-008。
pub fn decode(pixels: &Pixels8) -> Result<AppUrl, Event> {
    let (w, h) = (pixels.width as usize, pixels.height as usize);
    let mut img = rqrr::PreparedImage::prepare_from_greyscale(w, h, |x, y| {
        let i = (y * w + x) * 3;
        let (r, g, b) = (
            pixels.rgb[i] as u32,
            pixels.rgb[i + 1] as u32,
            pixels.rgb[i + 2] as u32,
        );
        ((r * 299 + g * 587 + b * 114) / 1000) as u8
    });
    let grids = img.detect_grids();
    let grid = grids.first().ok_or_else(|| Event::new(Category::INP, 8))?;
    let (_meta, content) = grid.decode().map_err(|_| Event::new(Category::INP, 8))?;
    AppUrl::parse(&content)
}
