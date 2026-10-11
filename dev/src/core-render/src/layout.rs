// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-111：配置（第4章 4.1、7.1、7.3、7.4）と組み立ての結果。

use std::sync::Arc;

use core_common::qr::Pixels8;
use core_common::text::{fill, Lang};

use crate::contrast::{average_color, ContrastRule, MIN_CONTRAST};
use crate::fonts::{FontId, Fonts};
use crate::shape::{ShapedText, Shaper};
use crate::snapshot::{Inserts, LayerKind, RgbaImage, TemplateSnapshot};
use crate::style::{Color, ColorSpec, Outline, Recolor, TextStyle, Tiling, OUTLINE_DEFAULT};

/// まとまりの上限（短辺に対する割合。第4章 7.3）。
pub const BLOCK_MAX: f32 = 0.40;
/// 字の下限（第4章 7.3）。
pub const TEXT_MIN: f32 = 0.015;
/// 既定の余白（第4章 7.1）。
pub const INSET_DEFAULT: f32 = 0.03;

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn union(self, o: Rect) -> Rect {
        if self.w <= 0.0 && self.h <= 0.0 {
            return o;
        }
        let x0 = self.x.min(o.x);
        let y0 = self.y.min(o.y);
        let x1 = (self.x + self.w).max(o.x + o.w);
        let y1 = (self.y + self.h).max(o.y + o.h);
        Rect {
            x: x0,
            y: y0,
            w: x1 - x0,
            h: y1 - y0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Issue {
    /// 字が短辺の 1.5% 未満になる（縮めない）。
    TooSmall,
    /// 3:1 未満。縁取りを自動で付けた上で印。
    LowContrast,
    MissingGlyph(Vec<char>),
    UndrawableGlyph,
    FontMissing,
}

#[derive(Clone, Debug)]
pub struct PlacedText {
    pub shaped: ShapedText,
    /// 色と縁取りを決めた後の書式。
    pub style: TextStyle,
    pub color: Color,
}

#[derive(Clone, Debug)]
pub struct PlacedImage {
    pub image: Arc<RgbaImage>,
    pub color: Option<Color>,
}

#[derive(Clone, Debug)]
pub struct PlacedLayer {
    pub layer: usize,
    pub id: String,
    /// まとまりの左上からの矩形（画素。縮める前）。
    pub rect: Rect,
    pub rotation: f32,
    pub opacity: f32,
    pub text: Option<PlacedText>,
    pub image: Option<PlacedImage>,
}

#[derive(Clone, Debug)]
pub struct PlacedBlock {
    pub block: usize,
    pub id: String,
    /// 写真の上の矩形（画素。縮めた後、回す前）。
    pub bounds_px: Rect,
    pub rotation: f32,
    pub scale: f32,
    pub tiling: Option<Tiling>,
    pub layers: Vec<PlacedLayer>,
    pub bg_avg: Option<Color>,
}

#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub blocks: Vec<PlacedBlock>,
    /// (まとまりの番号, 層の番号, 内容)。
    pub issues: Vec<(usize, Option<usize>, Issue)>,
    pub photo: (u32, u32),
}

impl Layout {
    pub fn issues_of(&self, block: usize) -> Vec<&Issue> {
        self.issues
            .iter()
            .filter(|(b, _, _)| *b == block)
            .map(|(_, _, i)| i)
            .collect()
    }
}

pub struct Layouter;

impl Layouter {
    /// `background` は文字の色の「自動」と読みやすさの確かめに使う写真の画素（無ければ白と見なす）。
    #[allow(clippy::too_many_arguments)]
    pub fn layout(
        fonts: &Fonts,
        shaper: &dyn Shaper,
        contrast: &dyn ContrastRule,
        snapshot: &TemplateSnapshot,
        photo: (u32, u32),
        inserts: &Inserts,
        background: Option<&Pixels8>,
        lang: Lang,
    ) -> Layout {
        let mut out = Layout {
            photo,
            ..Default::default()
        };
        let short = photo.0.min(photo.1) as f32;
        for (bi, block) in snapshot.blocks.iter().enumerate() {
            let mut layers = Vec::new();
            let mut bounds = Rect::default();
            let mut min_text_ratio: Option<f32> = None;
            for (li, layer) in block.layers.iter().enumerate() {
                if !layer.visible {
                    continue;
                }
                let ox = layer.offset.0 * short;
                let oy = layer.offset.1 * short;
                match &layer.kind {
                    LayerKind::Text { text: t } => {
                        let filled = fill(&t.content, &inserts.values);
                        let mut chain: Vec<FontId> = Vec::new();
                        let mut font_missing = false;
                        for f in &t.style.fonts {
                            match fonts.resolve(&f.name, f.sha256.as_deref()) {
                                Some(id) => chain.push(id),
                                None => font_missing = true,
                            }
                        }
                        if font_missing {
                            out.issues.push((bi, Some(li), Issue::FontMissing));
                        }
                        let dir = t.style.direction;
                        if chain.is_empty() {
                            chain = fonts.fallback_chain(dir, lang);
                        } else {
                            for f in fonts.fallback_chain(dir, lang) {
                                if !chain.contains(&f) {
                                    chain.push(f);
                                }
                            }
                        }
                        if dir == crate::style::Direction::Vertical {
                            // 縦書きの字形を持たないフォントは主にしない（第4章 3.3）
                            if let Some(p) = chain.iter().position(|&f| fonts.supports_vertical(f))
                            {
                                let f = chain.remove(p);
                                chain.insert(0, f);
                            }
                        }
                        let size_px = t.style.size_ratio * short;
                        let shaped = shaper.shape(fonts, &filled.text, &t.style, &chain, size_px);
                        if !shaped.missing.is_empty() {
                            out.issues.push((
                                bi,
                                Some(li),
                                Issue::MissingGlyph(shaped.missing.clone()),
                            ));
                        }
                        if crate::render::has_undrawable(fonts, &shaped) {
                            out.issues.push((bi, Some(li), Issue::UndrawableGlyph));
                        }
                        min_text_ratio = Some(
                            min_text_ratio
                                .map_or(t.style.size_ratio, |m| m.min(t.style.size_ratio)),
                        );
                        let rect = Rect {
                            x: ox,
                            y: oy,
                            w: shaped.width,
                            h: shaped.height,
                        };
                        bounds = bounds.union(rect);
                        layers.push(PlacedLayer {
                            layer: li,
                            id: layer.id.clone(),
                            rect,
                            rotation: layer.rotation + t.style.rotation,
                            opacity: layer.opacity * t.style.opacity,
                            text: Some(PlacedText {
                                shaped,
                                style: t.style.clone(),
                                color: Color::WHITE,
                            }),
                            image: None,
                        });
                    }
                    LayerKind::Image { image: im } => {
                        let Some(img) = &im.image else { continue };
                        let w = im.width * short;
                        let h = if img.width == 0 {
                            0.0
                        } else {
                            w * img.height as f32 / img.width as f32
                        };
                        let rect = Rect { x: ox, y: oy, w, h };
                        bounds = bounds.union(rect);
                        layers.push(PlacedLayer {
                            layer: li,
                            id: layer.id.clone(),
                            rect,
                            rotation: layer.rotation,
                            opacity: layer.opacity,
                            text: None,
                            image: Some(PlacedImage {
                                image: img.clone(),
                                color: match im.recolor {
                                    Recolor::None => None,
                                    Recolor::White => Some(Color::WHITE),
                                    Recolor::Black => Some(Color::BLACK),
                                    Recolor::Color(c) => Some(c),
                                    Recolor::Auto => Some(Color::WHITE),
                                },
                            }),
                        });
                    }
                }
            }
            // 層の位置をまとまりの左上を原点に
            for l in &mut layers {
                l.rect.x -= bounds.x;
                l.rect.y -= bounds.y;
            }
            // 縮み（第4章 7.3）
            let mut scale = block.scale.max(0.01);
            let long = bounds.w.max(bounds.h) * scale;
            if long > BLOCK_MAX * short {
                let s = BLOCK_MAX * short / long;
                let shrunk = min_text_ratio.map(|r| r * scale * s);
                if shrunk.is_some_and(|r| r < TEXT_MIN) {
                    out.issues.push((bi, None, Issue::TooSmall));
                } else {
                    scale *= s;
                }
            }
            let (bw, bh) = (bounds.w * scale, bounds.h * scale);
            let (fx, fy) = block.anchor.factors();
            let (ix, iy) = (block.inset.0 * short, block.inset.1 * short);
            let x = if fx == 0.0 {
                ix
            } else if fx == 1.0 {
                photo.0 as f32 - ix - bw
            } else {
                (photo.0 as f32 - bw) / 2.0
            };
            let y = if fy == 0.0 {
                iy
            } else if fy == 1.0 {
                photo.1 as f32 - iy - bh
            } else {
                (photo.1 as f32 - bh) / 2.0
            };
            let bounds_px = Rect { x, y, w: bw, h: bh };
            // 文字の色の自動と読みやすさ（第4章 3.2）
            let bg_avg = background.map(|p| {
                average_color(
                    p,
                    x.round() as i32,
                    y.round() as i32,
                    bw.ceil().max(1.0) as u32,
                    bh.ceil().max(1.0) as u32,
                )
            });
            let auto = bg_avg
                .map(|c| contrast.auto_color(c))
                .unwrap_or(Color::WHITE);
            for l in &mut layers {
                if let Some(t) = &mut l.text {
                    t.color = match t.style.color {
                        ColorSpec::Fixed(c) => c,
                        ColorSpec::Auto => auto,
                    };
                    if let Some(bg) = bg_avg {
                        if contrast.contrast_ratio(t.color, bg) < MIN_CONTRAST {
                            if t.style.outline.is_none() {
                                t.style.outline = Some(Outline {
                                    width: OUTLINE_DEFAULT,
                                    color: None,
                                });
                            }
                            out.issues.push((bi, Some(l.layer), Issue::LowContrast));
                        }
                    }
                }
                if let Some(im) = &mut l.image {
                    if matches!(
                        block.layers[l.layer].kind,
                        LayerKind::Image { image: crate::snapshot::ImageLayer {
                            recolor: Recolor::Auto,
                            ..
                        } }
                    ) {
                        im.color = Some(auto);
                    }
                }
            }
            out.blocks.push(PlacedBlock {
                block: bi,
                id: block.id.clone(),
                bounds_px,
                rotation: block.rotation,
                scale,
                tiling: (block.placement == crate::style::Placement::Tile)
                    .then(|| block.tile.unwrap_or_default()),
                layers,
                bg_avg,
            });
        }
        out
    }
}
