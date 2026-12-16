// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-112・B-113：描画と合成（第4章 3.5、5、6.3、7.4）。tiny-skia と skrifa。

use std::sync::Arc;

use core_common::error::{Category, Event, Fault};
use core_image::color::ColorEngine;
use core_image::{IccSource, Image, Pixels};
use skrifa::color::{Brush, ColorPainter, CompositeMode, Transform as ColrTransform};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::raw::types::{BoundingBox, GlyphId};
use skrifa::raw::TableProvider;
use skrifa::MetadataProvider;
use tiny_skia::{
    BlendMode, Color as SkColor, FillRule, GradientStop, LineCap, LineJoin, Mask, Paint, Path,
    PathBuilder, Pixmap, PixmapPaint, Point, Rect as SkRect, Shader, SpreadMode, Stroke, Transform,
};

use crate::fonts::{FontId, Fonts};
use crate::layout::{Layout, PlacedBlock, PlacedLayer, Rect, MIN_ROTATION};
use crate::shape::{ShapedGlyph, ShapedText};
use crate::snapshot::RgbaImage;
use crate::style::{Color, Tiling};

/// 描画の面の1辺の上限（画素）。
pub(crate) const MAX_SIDE: u32 = 16384;

pub struct Rendered {
    pub image: RgbaImage,
    /// 写真の上の左上。
    pub pos: (i32, i32),
}

pub type Placed = (Arc<RgbaImage>, (i32, i32));

fn img_fault(detail: String) -> Fault {
    Fault {
        category: Category::IMG,
        number: 8,
        detail,
        location: None,
    }
}

fn pixmap(w: u32, h: u32) -> Result<Pixmap, Event> {
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE {
        let f = img_fault(format!("pixmap {w}x{h}")).raise();
        return Err(Event::new(f.category, f.number));
    }
    Pixmap::new(w, h).ok_or_else(|| {
        let f = img_fault(format!("pixmap alloc {w}x{h}")).raise();
        Event::new(f.category, f.number)
    })
}

fn sk(c: Color, a: f32) -> SkColor {
    SkColor::from_rgba(
        c.r as f32 / 255.0,
        c.g as f32 / 255.0,
        c.b as f32 / 255.0,
        a.clamp(0.0, 1.0),
    )
    .unwrap()
}

/// skrifa の輪郭を tiny-skia の経路に（y は反転）。
struct PenBuilder {
    pb: PathBuilder,
}

impl OutlinePen for PenBuilder {
    fn move_to(&mut self, x: f32, y: f32) {
        self.pb.move_to(x, -y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.pb.line_to(x, -y);
    }
    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.pb.quad_to(cx0, -cy0, x, -y);
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.pb.cubic_to(cx0, -cy0, cx1, -cy1, x, -y);
    }
    fn close(&mut self) {
        self.pb.close();
    }
}

/// 字の輪郭（画素の大きさ、原点は字の原点、y 下向き）。字形の番号 0（.notdef。どのフォントにも無い字が当たる）は
/// 描かない（第4章 3.4「四角のまま書き出さない」、6.3 の描けない字と同じ扱い。送りの幅は残る。段1設計 決め19）。
fn glyph_path(
    fonts: &Fonts,
    font: FontId,
    gid: u32,
    size_px: f32,
    weight: Option<u16>,
) -> Option<Path> {
    if gid == 0 {
        return None;
    }
    let fref = fonts.font_ref(font);
    let coords = fonts.location(font, weight);
    let outline = fref.outline_glyphs().get(GlyphId::new(gid))?;
    let mut pen = PenBuilder {
        pb: PathBuilder::new(),
    };
    outline
        .draw(
            DrawSettings::unhinted(Size::new(size_px), LocationRef::new(&coords)),
            &mut pen,
        )
        .ok()?;
    pen.pb.finish()
}

/// 描く位置を1/4画素の単位に合わせる（第4章 3.5。段1設計 決め15）。
pub(crate) fn quarter(v: f32) -> f32 {
    (v * 4.0).round() / 4.0
}

pub(crate) fn glyph_transform(g: &ShapedGlyph, scale: f32, offset: (f32, f32)) -> Transform {
    let t = Transform::from_translate(
        quarter(g.x * scale + offset.0),
        quarter(g.y * scale + offset.1),
    );
    if g.rotate90 {
        t.pre_concat(Transform::from_rotate(90.0))
    } else {
        t
    }
}

fn rounded_rect(r: SkRect, radius: f32) -> Option<Path> {
    let k = 0.5522848;
    let rr = radius.min(r.width() / 2.0).min(r.height() / 2.0).max(0.0);
    let (l, t, rt, b) = (r.left(), r.top(), r.right(), r.bottom());
    let mut pb = PathBuilder::new();
    pb.move_to(l + rr, t);
    pb.line_to(rt - rr, t);
    pb.cubic_to(rt - rr + rr * k, t, rt, t + rr - rr * k, rt, t + rr);
    pb.line_to(rt, b - rr);
    pb.cubic_to(rt, b - rr + rr * k, rt - rr + rr * k, b, rt - rr, b);
    pb.line_to(l + rr, b);
    pb.cubic_to(l + rr - rr * k, b, l, b - rr + rr * k, l, b - rr);
    pb.line_to(l, t + rr);
    pb.cubic_to(l, t + rr - rr * k, l + rr - rr * k, t, l + rr, t);
    pb.close();
    pb.finish()
}

/// ガウスのぼかし（分離の畳み込み。premultiplied の4チャンネル）。
pub(crate) fn gaussian_blur(pm: &mut Pixmap, sigma: f32) {
    if sigma <= 0.1 {
        return;
    }
    let radius = (sigma * 3.0).ceil() as i32;
    let kernel: Vec<f32> = (-radius..=radius)
        .map(|i| (-(i * i) as f32 / (2.0 * sigma * sigma)).exp())
        .collect();
    let sum: f32 = kernel.iter().sum();
    let kernel: Vec<f32> = kernel.iter().map(|k| k / sum).collect();
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    let src: Vec<f32> = pm.data().iter().map(|&b| b as f32).collect();
    let mut tmp = vec![0f32; src.len()];
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0f32; 4];
            for (ki, k) in kernel.iter().enumerate() {
                let sx = (x + ki as i32 - radius).clamp(0, w - 1);
                let i = ((y * w + sx) * 4) as usize;
                for c in 0..4 {
                    acc[c] += src[i + c] * k;
                }
            }
            let o = ((y * w + x) * 4) as usize;
            tmp[o..o + 4].copy_from_slice(&acc);
        }
    }
    let data = pm.data_mut();
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0f32; 4];
            for (ki, k) in kernel.iter().enumerate() {
                let sy = (y + ki as i32 - radius).clamp(0, h - 1);
                let i = ((sy * w + x) * 4) as usize;
                for c in 0..4 {
                    acc[c] += tmp[i + c] * k;
                }
            }
            let o = ((y * w + x) * 4) as usize;
            for c in 0..4 {
                data[o + c] = acc[c].round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

/// 色つきの字形（COLRv1）を tiny-skia で描く painter（段1設計 5）。
struct ColrPainter<'a> {
    fonts: &'a Fonts,
    font: FontId,
    /// 字の座標（font unit、y 上向き）→ 面の座標。
    base: Transform,
    transforms: Vec<Transform>,
    clips: Vec<Mask>,
    layers: Vec<(Pixmap, CompositeMode)>,
    target: Pixmap,
    palette: Vec<[u8; 4]>,
    size: (u32, u32),
    unsupported: bool,
}

impl<'a> ColrPainter<'a> {
    fn current(&self) -> Transform {
        self.transforms.last().copied().unwrap_or(self.base)
    }
    fn surface(&mut self) -> &mut Pixmap {
        match self.layers.last_mut() {
            Some((p, _)) => p,
            None => &mut self.target,
        }
    }
    fn color(&self, index: u16, alpha: f32) -> SkColor {
        let c = self
            .palette
            .get(index as usize)
            .copied()
            .unwrap_or([0, 0, 0, 255]);
        SkColor::from_rgba8(
            c[0],
            c[1],
            c[2],
            (c[3] as f32 * alpha.clamp(0.0, 1.0)).round() as u8,
        )
    }
    fn push_clip_path(&mut self, path: Option<Path>) {
        let mut m = Mask::new(self.size.0, self.size.1).expect("mask");
        if let Some(p) = path {
            m.fill_path(&p, FillRule::Winding, true, self.current());
        }
        if let Some(prev) = self.clips.last() {
            let pd = prev.data().to_vec();
            for (a, b) in m.data_mut().iter_mut().zip(pd) {
                *a = ((*a as u16 * b as u16) / 255) as u8;
            }
        }
        self.clips.push(m);
    }
}

fn spread(e: skrifa::raw::tables::colr::Extend) -> SpreadMode {
    use skrifa::raw::tables::colr::Extend;
    match e {
        Extend::Repeat => SpreadMode::Repeat,
        Extend::Reflect => SpreadMode::Reflect,
        _ => SpreadMode::Pad,
    }
}

/// COLRv1 の塗りの形（段1設計 決め26）。
pub(crate) enum Shade {
    /// 塗る。
    Paint(Shader<'static>),
    /// 仕様が何も塗らないと定める形（OpenType の COLR の円形の手順「c₀＝c₁ かつ r₀＝r₁ なら何も塗らない」、色の点の無い色の線）。
    Nothing,
    /// tiny-skia が組み立てない形（長さが有限でない、変換が逆にできない＝平たく潰れた、負の半径等）。描けない塗りとし、字を
    /// 描かずに「描けない字」とする（第4章 3.4・6.3）。前は黒で塗っていた。
    Unbuildable,
}

/// 塗りを tiny-skia の shader に。`color` は色の番号と不透明度から色を作る（描く時は CPAL、探査では使わない）。
pub(crate) fn shade(brush: Brush<'_>, ts: Transform, color: &dyn Fn(u16, f32) -> SkColor) -> Shade {
    let stops = |s: &[skrifa::color::ColorStop]| -> Vec<GradientStop> {
        s.iter()
            .map(|s| GradientStop::new(s.offset.clamp(0.0, 1.0), color(s.palette_index, s.alpha)))
            .collect()
    };
    let built = match brush {
        Brush::Solid {
            palette_index,
            alpha,
        } => return Shade::Paint(Shader::SolidColor(color(palette_index, alpha))),
        Brush::LinearGradient { color_stops, .. }
        | Brush::RadialGradient { color_stops, .. }
        | Brush::SweepGradient { color_stops, .. }
            if color_stops.is_empty() =>
        {
            return Shade::Nothing
        }
        Brush::RadialGradient { c0, r0, c1, r1, .. } if c0 == c1 && r0 == r1 => {
            return Shade::Nothing
        }
        // 平たく潰す変換（行列式が0）の中のグラデーションは degenerate で描かない（OpenType の COLR。近さの閾は実装が決める：
        // ここでは0だけ）。tiny-skia の逆の計算は拡大縮小だけの変換で0を割って無限を返し、None にならない（tiny-skia-path
        // 0.12.0 transform.rs 309〜320行）ので、ここで見る。行列式が有限でなければ描けない塗り
        _ if (ts.sx * ts.sy - ts.kx * ts.ky) == 0.0 => return Shade::Nothing,
        _ if !(ts.sx * ts.sy - ts.kx * ts.ky).is_finite() => return Shade::Unbuildable,
        Brush::LinearGradient {
            p0,
            p1,
            color_stops,
            extend,
        } => tiny_skia::LinearGradient::new(
            Point::from_xy(p0.x, p0.y),
            Point::from_xy(p1.x, p1.y),
            stops(color_stops),
            spread(extend),
            ts,
        ),
        Brush::RadialGradient {
            c0,
            r0,
            c1,
            r1,
            color_stops,
            extend,
        } => tiny_skia::RadialGradient::new(
            Point::from_xy(c0.x, c0.y),
            r0,
            Point::from_xy(c1.x, c1.y),
            r1,
            stops(color_stops),
            spread(extend),
            ts,
        ),
        Brush::SweepGradient {
            c0,
            start_angle,
            end_angle,
            color_stops,
            extend,
        } => {
            let (s, e) = if start_angle <= end_angle {
                (start_angle, end_angle)
            } else {
                (end_angle, start_angle)
            };
            tiny_skia::SweepGradient::new(
                Point::from_xy(c0.x, c0.y),
                s,
                e,
                stops(color_stops),
                spread(extend),
                ts,
            )
        }
    };
    built.map_or(Shade::Unbuildable, Shade::Paint)
}

fn blend(m: CompositeMode) -> Option<BlendMode> {
    Some(match m {
        CompositeMode::Clear => BlendMode::Clear,
        CompositeMode::Src => BlendMode::Source,
        CompositeMode::Dest => BlendMode::Destination,
        CompositeMode::SrcOver => BlendMode::SourceOver,
        CompositeMode::DestOver => BlendMode::DestinationOver,
        CompositeMode::SrcIn => BlendMode::SourceIn,
        CompositeMode::DestIn => BlendMode::DestinationIn,
        CompositeMode::SrcOut => BlendMode::SourceOut,
        CompositeMode::DestOut => BlendMode::DestinationOut,
        CompositeMode::SrcAtop => BlendMode::SourceAtop,
        CompositeMode::DestAtop => BlendMode::DestinationAtop,
        CompositeMode::Xor => BlendMode::Xor,
        CompositeMode::Plus => BlendMode::Plus,
        CompositeMode::Screen => BlendMode::Screen,
        CompositeMode::Overlay => BlendMode::Overlay,
        CompositeMode::Darken => BlendMode::Darken,
        CompositeMode::Lighten => BlendMode::Lighten,
        CompositeMode::ColorDodge => BlendMode::ColorDodge,
        CompositeMode::ColorBurn => BlendMode::ColorBurn,
        CompositeMode::HardLight => BlendMode::HardLight,
        CompositeMode::SoftLight => BlendMode::SoftLight,
        CompositeMode::Difference => BlendMode::Difference,
        CompositeMode::Exclusion => BlendMode::Exclusion,
        CompositeMode::Multiply => BlendMode::Multiply,
        CompositeMode::HslHue => BlendMode::Hue,
        CompositeMode::HslSaturation => BlendMode::Saturation,
        CompositeMode::HslColor => BlendMode::Color,
        CompositeMode::HslLuminosity => BlendMode::Luminosity,
        _ => return None,
    })
}

impl ColorPainter for ColrPainter<'_> {
    fn push_transform(&mut self, t: ColrTransform) {
        let cur = self.current();
        self.transforms
            .push(cur.pre_concat(Transform::from_row(t.xx, t.yx, t.xy, t.yy, t.dx, t.dy)));
    }
    fn pop_transform(&mut self) {
        self.transforms.pop();
    }
    fn push_clip_glyph(&mut self, glyph_id: GlyphId) {
        let fref = self.fonts.font_ref(self.font);
        let path = fref.outline_glyphs().get(glyph_id).and_then(|o| {
            let mut pen = PenBuilder {
                pb: PathBuilder::new(),
            };
            // font unit のまま（y 上向きのまま。base で反転する）
            struct Raw<'p>(&'p mut PathBuilder);
            impl OutlinePen for Raw<'_> {
                fn move_to(&mut self, x: f32, y: f32) {
                    self.0.move_to(x, y);
                }
                fn line_to(&mut self, x: f32, y: f32) {
                    self.0.line_to(x, y);
                }
                fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
                    self.0.quad_to(cx0, cy0, x, y);
                }
                fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
                    self.0.cubic_to(cx0, cy0, cx1, cy1, x, y);
                }
                fn close(&mut self) {
                    self.0.close();
                }
            }
            o.draw(
                DrawSettings::unhinted(Size::unscaled(), LocationRef::default()),
                &mut Raw(&mut pen.pb),
            )
            .ok()?;
            pen.pb.finish()
        });
        self.push_clip_path(path);
    }
    fn push_clip_box(&mut self, b: BoundingBox<f32>) {
        let path =
            SkRect::from_ltrb(b.x_min, b.y_min, b.x_max, b.y_max).map(PathBuilder::from_rect);
        self.push_clip_path(path);
    }
    fn pop_clip(&mut self) {
        self.clips.pop();
    }
    fn fill(&mut self, brush: Brush<'_>) {
        let ts = self.current();
        // 仕様が何も塗らない形は塗らず、組み立てられない形は描けない塗り（段1設計 決め26）
        let shader = match shade(brush, ts, &|i, a| self.color(i, a)) {
            Shade::Paint(s) => s,
            Shade::Nothing => return,
            Shade::Unbuildable => {
                self.unsupported = true;
                return;
            }
        };
        let paint = Paint {
            shader,
            anti_alias: true,
            ..Default::default()
        };
        let (w, h) = self.size;
        let rect = SkRect::from_xywh(0.0, 0.0, w as f32, h as f32).unwrap();
        let clip = self.clips.last().cloned();
        self.surface()
            .fill_rect(rect, &paint, Transform::identity(), clip.as_ref());
    }
    fn push_layer(&mut self, mode: CompositeMode) {
        let (w, h) = self.size;
        if blend(mode).is_none() {
            self.unsupported = true;
        }
        self.layers.push((Pixmap::new(w, h).expect("layer"), mode));
    }
    fn pop_layer(&mut self) {
        if let Some((pm, mode)) = self.layers.pop() {
            let paint = PixmapPaint {
                blend_mode: blend(mode).unwrap_or(BlendMode::SourceOver),
                ..Default::default()
            };
            self.surface()
                .draw_pixmap(0, 0, pm.as_ref(), &paint, Transform::identity(), None);
        }
    }
}

/// 探査用：描けない塗りがあるか（組み立ての時に見る。段1設計 5）。塗りの木の変換をたどり、描く時と同じ `shade` の判断で
/// 組み立てられない塗りを見る（描く時だけ描けずに印が無い、を作らない。段1設計 決め26）。
struct ColrProbe {
    unsupported: bool,
    depth: usize,
    transforms: Vec<Transform>,
}
impl ColrProbe {
    fn current(&self) -> Transform {
        self.transforms
            .last()
            .copied()
            .unwrap_or(Transform::identity())
    }
}
impl ColorPainter for ColrProbe {
    fn push_transform(&mut self, t: ColrTransform) {
        let cur = self.current();
        self.transforms
            .push(cur.pre_concat(Transform::from_row(t.xx, t.yx, t.xy, t.yy, t.dx, t.dy)));
    }
    fn pop_transform(&mut self) {
        self.transforms.pop();
    }
    fn push_clip_glyph(&mut self, _g: GlyphId) {}
    fn push_clip_box(&mut self, _b: BoundingBox<f32>) {}
    fn pop_clip(&mut self) {}
    fn fill(&mut self, b: Brush<'_>) {
        // 色は組み立てられるかに関わらないので黒で足りる
        if matches!(
            shade(b, self.current(), &|_, _| SkColor::BLACK),
            Shade::Unbuildable
        ) {
            self.unsupported = true;
        }
    }
    fn push_layer(&mut self, mode: CompositeMode) {
        self.depth += 1;
        if blend(mode).is_none() || self.depth > 64 {
            self.unsupported = true;
        }
    }
    fn pop_layer(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }
}

pub(crate) fn has_undrawable(fonts: &Fonts, shaped: &ShapedText) -> bool {
    for l in &shaped.lines {
        for g in &l.glyphs {
            if !fonts.get(g.font).has_colr {
                continue;
            }
            let fref = fonts.font_ref(g.font);
            if let Some(cg) = fref.color_glyphs().get(GlyphId::new(g.gid)) {
                let mut p = ColrProbe {
                    unsupported: false,
                    depth: 0,
                    transforms: Vec::new(),
                };
                if cg.paint(LocationRef::default(), &mut p).is_err() || p.unsupported {
                    return true;
                }
            }
        }
    }
    false
}

fn palette(fonts: &Fonts, font: FontId) -> Vec<[u8; 4]> {
    let fref = fonts.font_ref(font);
    let Ok(cpal) = fref.cpal() else {
        return Vec::new();
    };
    let Some(Ok(colors)) = cpal.color_records_array() else {
        return Vec::new();
    };
    let n = cpal.num_palette_entries() as usize;
    colors
        .iter()
        .take(n)
        .map(|c| [c.red, c.green, c.blue, c.alpha])
        .collect()
}

/// 色つきの字形を `target` に描く。描けなければ偽（描けない塗りがある字は描かない。段1設計 決め26）。
pub(crate) fn draw_color_glyph(
    fonts: &Fonts,
    g: &ShapedGlyph,
    size_px: f32,
    ts: Transform,
    target: &mut Pixmap,
) -> bool {
    let fref = fonts.font_ref(g.font);
    let Some(cg) = fref.color_glyphs().get(GlyphId::new(g.gid)) else {
        return false;
    };
    let upem = fonts.get(g.font).upem as f32;
    let s = size_px / upem;
    let base = ts.pre_concat(Transform::from_scale(s, -s));
    let size = (target.width(), target.height());
    let Some(scratch) = Pixmap::new(size.0, size.1) else {
        return false;
    };
    let mut painter = ColrPainter {
        fonts,
        font: g.font,
        base,
        transforms: Vec::new(),
        clips: Vec::new(),
        layers: Vec::new(),
        target: scratch,
        palette: palette(fonts, g.font),
        size,
        unsupported: false,
    };
    if cg.paint(LocationRef::default(), &mut painter).is_err() || painter.unsupported {
        return false;
    }
    target.draw_pixmap(
        0,
        0,
        painter.target.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
    true
}

struct TextPaths {
    /// (経路, 変換) の列。色つきの字形は None。
    glyphs: Vec<(Option<Path>, Transform, ShapedGlyph)>,
}

fn text_paths(
    fonts: &Fonts,
    t: &crate::layout::PlacedText,
    scale: f32,
    offset: (f32, f32),
) -> TextPaths {
    let size = t.shaped.size_px * scale;
    let mut glyphs = Vec::new();
    for l in &t.shaped.lines {
        for g in &l.glyphs {
            let ts = glyph_transform(g, scale, offset);
            let path = if fonts.get(g.font).has_colr
                && fonts
                    .font_ref(g.font)
                    .color_glyphs()
                    .get(GlyphId::new(g.gid))
                    .is_some()
            {
                None
            } else {
                glyph_path(fonts, g.font, g.gid, size, t.style.weight)
            };
            glyphs.push((path, ts, g.clone()));
        }
    }
    TextPaths { glyphs }
}

/// 字の形が行の箱（0,0〜幅×高さ）を出る長さ。x と y の出の √(x²+y²)（字の角は2つの軸で出る）。輪郭は描くのと同じ物、
/// 色の字形は COLRv1 の clip box（無ければ見ない）。段1設計 決め24。
fn ink_overflow(fonts: &Fonts, t: &crate::layout::PlacedText, scale: f32) -> f32 {
    let size = t.shaped.size_px * scale;
    let (bw, bh) = (t.shaped.width * scale, t.shaped.height * scale);
    let (mut x0, mut y0, mut x1, mut y1) = (0.0f32, 0.0f32, bw, bh);
    for (path, ts, g) in text_paths(fonts, t, scale, (0.0, 0.0)).glyphs {
        let r = match path {
            Some(p) => Some(p.bounds()),
            None => fonts
                .font_ref(g.font)
                .color_glyphs()
                .get(GlyphId::new(g.gid))
                .and_then(|cg| cg.bounding_box(LocationRef::default(), Size::new(size)))
                .and_then(|b| SkRect::from_ltrb(b.x_min, -b.y_max, b.x_max, -b.y_min)),
        };
        let Some(r) = r else { continue };
        let mut pts = [
            Point::from_xy(r.left(), r.top()),
            Point::from_xy(r.right(), r.top()),
            Point::from_xy(r.left(), r.bottom()),
            Point::from_xy(r.right(), r.bottom()),
        ];
        ts.map_points(&mut pts);
        for p in pts {
            x0 = x0.min(p.x);
            y0 = y0.min(p.y);
            x1 = x1.max(p.x);
            y1 = y1.max(p.y);
        }
    }
    let ox = (-x0).max(x1 - bw).max(0.0);
    let oy = (-y0).max(y1 - bh).max(0.0);
    (ox * ox + oy * oy).sqrt()
}

pub struct Renderer;

impl Renderer {
    /// まとまりの余白（字の形のはみ出し・縁取り・影・板の分）。画素。層の箱から外への距離の上限で、回しても距離は変わらない
    /// ので、回した層の箱を含む枠（第4章 7.1）の外へ出る長さも各軸でこれ以下（段1設計 決め24）。
    fn padding(fonts: &Fonts, block: &PlacedBlock) -> f32 {
        let mut pad = 0.0f32;
        for l in &block.layers {
            let Some(t) = &l.text else { continue };
            let size = t.shaped.size_px * block.scale;
            // 影は字と縁取りの形をぼかしてずらす（第4章 3.5）ので、3つを足す。ぼかしの核の半径は 3σ（σ はぼかし×大きさ÷2）
            let outline = t.style.outline.map_or(0.0, |o| o.width * size);
            let shadow = t
                .style
                .shadow
                .map_or(0.0, |s| (s.distance + s.blur * 1.5) * size);
            pad = pad.max(ink_overflow(fonts, t, block.scale) + outline + shadow);
            // 板の角は辺より √2 倍まで外へ出る
            if let Some(p) = t.style.plate {
                pad = pad.max(p.padding * size * std::f32::consts::SQRT_2);
            }
        }
        (pad + 2.0).ceil()
    }

    /// 1つのまとまり（回す前の面に描いてから回す）。
    pub fn render_block(fonts: &Fonts, layout: &Layout, index: usize) -> Result<Rendered, Event> {
        let block = &layout.blocks[index];
        Self::render_block_with(fonts, block, block.rotation, 1.0)
    }

    fn render_block_with(
        fonts: &Fonts,
        block: &PlacedBlock,
        rotation: f32,
        opacity: f32,
    ) -> Result<Rendered, Event> {
        let pad = Self::padding(fonts, block);
        let w = (block.bounds_px.w + pad * 2.0).ceil().max(1.0) as u32;
        let h = (block.bounds_px.h + pad * 2.0).ceil().max(1.0) as u32;
        let mut pm = pixmap(w, h)?;
        for layer in &block.layers {
            Self::draw_layer(fonts, block, layer, pad, &mut pm)?;
        }
        let (x0, y0) = (
            (block.bounds_px.x - pad).round() as i32,
            (block.bounds_px.y - pad).round() as i32,
        );
        let (image, pos) = if rotation.abs() > MIN_ROTATION {
            let rad = rotation.to_radians();
            let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
            let rw = (w as f32 * rad.cos().abs() + h as f32 * rad.sin().abs()).ceil() as u32;
            let rh = (w as f32 * rad.sin().abs() + h as f32 * rad.cos().abs()).ceil() as u32;
            let mut out = pixmap(rw.max(1), rh.max(1))?;
            let ts = Transform::from_translate(rw as f32 / 2.0 - cx, rh as f32 / 2.0 - cy)
                .pre_concat(Transform::from_rotate_at(rotation, cx, cy));
            let paint = PixmapPaint {
                opacity,
                quality: tiny_skia::FilterQuality::Bicubic,
                ..Default::default()
            };
            out.draw_pixmap(0, 0, pm.as_ref(), &paint, ts, None);
            let dx = (rw as f32 - w as f32) / 2.0;
            let dy = (rh as f32 - h as f32) / 2.0;
            (out, (x0 - dx.round() as i32, y0 - dy.round() as i32))
        } else if opacity < 1.0 {
            let mut out = pixmap(w, h)?;
            out.draw_pixmap(
                0,
                0,
                pm.as_ref(),
                &PixmapPaint {
                    opacity,
                    ..Default::default()
                },
                Transform::identity(),
                None,
            );
            (out, (x0, y0))
        } else {
            (pm, (x0, y0))
        };
        Ok(Rendered {
            image: to_rgba(image),
            pos,
        })
    }

    fn draw_layer(
        fonts: &Fonts,
        block: &PlacedBlock,
        layer: &PlacedLayer,
        pad: f32,
        pm: &mut Pixmap,
    ) -> Result<(), Event> {
        let scale = block.scale;
        let (lw, lh) = (layer.rect.w * scale, layer.rect.h * scale);
        // 回す層は、層の箱と余白の面に描いてから、層の中心で回して枠の面へ重ねる（枠の面に回さずに描くと、回す前にも
        // 回した後にも角が切れる。段1設計 決め24）
        let rotate = layer.rotation.abs() > MIN_ROTATION;
        let (mut lp, offset) = if rotate {
            let w = (lw + pad * 2.0).ceil().max(1.0) as u32;
            let h = (lh + pad * 2.0).ceil().max(1.0) as u32;
            (pixmap(w, h)?, (pad, pad))
        } else {
            let at = (layer.rect.x * scale + pad, layer.rect.y * scale + pad);
            (pixmap(pm.width(), pm.height())?, at)
        };
        if let Some(t) = &layer.text {
            Self::draw_text(fonts, t, scale, offset, &mut lp)?;
        }
        if let Some(im) = &layer.image {
            Self::draw_image(im, &layer.rect, scale, offset, &mut lp);
        }
        // 層の中心（枠の面の上）は回さない時と同じ所
        let ts = if rotate {
            Transform::from_translate(layer.rect.x * scale, layer.rect.y * scale).pre_concat(
                Transform::from_rotate_at(layer.rotation, pad + lw / 2.0, pad + lh / 2.0),
            )
        } else {
            Transform::identity()
        };
        let paint = PixmapPaint {
            opacity: layer.opacity.clamp(0.0, 1.0),
            quality: tiny_skia::FilterQuality::Bicubic,
            ..Default::default()
        };
        pm.draw_pixmap(0, 0, lp.as_ref(), &paint, ts, None);
        Ok(())
    }

    fn draw_image(
        im: &crate::layout::PlacedImage,
        rect: &Rect,
        scale: f32,
        offset: (f32, f32),
        pm: &mut Pixmap,
    ) {
        let src = &im.image;
        let Some(mut spm) = Pixmap::new(src.width.max(1), src.height.max(1)) else {
            return;
        };
        let data = spm.data_mut();
        for (i, px) in src.rgba.as_chunks::<4>().0.iter().enumerate() {
            let a = px[3] as u32;
            let (r, g, b) = match im.color {
                Some(c) => (c.r as u32, c.g as u32, c.b as u32),
                None => (px[0] as u32, px[1] as u32, px[2] as u32),
            };
            data[i * 4] = ((r * a + 127) / 255) as u8;
            data[i * 4 + 1] = ((g * a + 127) / 255) as u8;
            data[i * 4 + 2] = ((b * a + 127) / 255) as u8;
            data[i * 4 + 3] = a as u8;
        }
        let sx = rect.w * scale / src.width.max(1) as f32;
        let sy = rect.h * scale / src.height.max(1) as f32;
        let ts = Transform::from_translate(quarter(offset.0), quarter(offset.1)).pre_scale(sx, sy);
        let paint = PixmapPaint {
            quality: tiny_skia::FilterQuality::Bicubic,
            ..Default::default()
        };
        pm.draw_pixmap(0, 0, spm.as_ref(), &paint, ts, None);
    }

    /// 板 → 影 → 縁取り → 塗り（第4章 3.5）。
    fn draw_text(
        fonts: &Fonts,
        t: &crate::layout::PlacedText,
        scale: f32,
        offset: (f32, f32),
        pm: &mut Pixmap,
    ) -> Result<(), Event> {
        let size = t.shaped.size_px * scale;
        let paths = text_paths(fonts, t, scale, offset);
        let (w, h) = (pm.width(), pm.height());
        if let Some(p) = t.style.plate {
            let padp = p.padding * size;
            if let Some(r) = SkRect::from_xywh(
                offset.0 - padp,
                offset.1 - padp,
                t.shaped.width * scale + padp * 2.0,
                t.shaped.height * scale + padp * 2.0,
            ) {
                if let Some(path) = rounded_rect(r, p.radius * size) {
                    let mut paint = Paint::default();
                    paint.set_color(sk(p.color, p.opacity));
                    paint.anti_alias = true;
                    pm.fill_path(
                        &path,
                        &paint,
                        FillRule::Winding,
                        Transform::identity(),
                        None,
                    );
                }
            }
        }
        let outline_color = t
            .style
            .outline
            .map(|o| o.color.unwrap_or_else(|| t.color.opposite()));
        let stroke = t.style.outline.map(|o| Stroke {
            width: o.width * size * 2.0,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Default::default()
        });
        // 字と縁取りを1つの面に（影の元、そして本体）
        let mut body = pixmap(w, h)?;
        if let (Some(st), Some(oc)) = (&stroke, outline_color) {
            let mut paint = Paint::default();
            paint.set_color(sk(oc, 1.0));
            paint.anti_alias = true;
            for (path, ts, _) in &paths.glyphs {
                if let Some(p) = path {
                    body.stroke_path(p, &paint, st, *ts, None);
                }
            }
        }
        let mut fill = Paint::default();
        fill.set_color(sk(t.color, 1.0));
        fill.anti_alias = true;
        for (path, ts, g) in &paths.glyphs {
            match path {
                Some(p) => body.fill_path(p, &fill, FillRule::Winding, *ts, None),
                None => {
                    // 描けない字は組み立ての時に印を付ける（has_undrawable）。ここでは描けた分だけを重ねる
                    let _ = draw_color_glyph(fonts, g, size, *ts, &mut body);
                }
            }
        }
        if let Some(s) = t.style.shadow {
            let mut sh = body.clone();
            // 色を影の色に（α はそのまま）
            let c = s.color;
            for px in sh.data_mut().as_chunks_mut::<4>().0 {
                let a = px[3] as u32;
                px[0] = ((c.r as u32 * a + 127) / 255) as u8;
                px[1] = ((c.g as u32 * a + 127) / 255) as u8;
                px[2] = ((c.b as u32 * a + 127) / 255) as u8;
            }
            gaussian_blur(&mut sh, s.blur * size / 2.0);
            let rad = s.angle.to_radians();
            let dx = s.distance * size * rad.cos();
            let dy = s.distance * size * rad.sin();
            let paint = PixmapPaint {
                opacity: s.opacity.clamp(0.0, 1.0),
                ..Default::default()
            };
            pm.draw_pixmap(
                0,
                0,
                sh.as_ref(),
                &paint,
                Transform::from_translate(quarter(dx), quarter(dy)),
                None,
            );
        }
        pm.draw_pixmap(
            0,
            0,
            body.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
        Ok(())
    }

    /// 敷き詰めの1つ分（回転は `tiling.angle`、不透明度は `tiling.opacity`。第4章 7.4）。
    pub fn render_tile(fonts: &Fonts, layout: &Layout, index: usize) -> Result<RgbaImage, Event> {
        let block = &layout.blocks[index];
        let tiling = block.tiling.unwrap_or_default();
        let r = Self::render_block_with(fonts, block, tiling.angle, tiling.opacity)?;
        Ok(r.image)
    }

    /// 並べる位置（端で切れる分も含む）。
    pub fn tile_positions(tiling: &Tiling, tile: (u32, u32), photo: (u32, u32)) -> Vec<(i32, i32)> {
        let short = photo.0.min(photo.1) as f32;
        let step_x = (tile.0 as f32 + tiling.spacing.0 * short).max(1.0);
        let step_y = (tile.1 as f32 + tiling.spacing.1 * short).max(1.0);
        let mut out = Vec::new();
        let mut row = 0;
        let mut y = -(tile.1 as f32);
        while y < photo.1 as f32 {
            let shift = if tiling.pattern == crate::style::Pattern::Diagonal && row % 2 == 1 {
                step_x / 2.0
            } else {
                0.0
            };
            let mut x = -(tile.0 as f32) + shift - step_x;
            while x < photo.0 as f32 {
                if x + tile.0 as f32 > 0.0 && y + tile.1 as f32 > 0.0 {
                    out.push((x.round() as i32, y.round() as i32));
                }
                x += step_x;
            }
            y += step_y;
            row += 1;
        }
        out
    }

    /// 合成（第4章 3.5）：sRGB 8ビットの透過の面を写真の色空間・ビット数に合わせて重ねる。
    pub fn composite(
        photo: &Image,
        items: &[Placed],
        engine: &dyn ColorEngine,
    ) -> Result<Image, Event> {
        // 読めない ICC（core-image の IMG-009）は sRGB とみなす（段1設計 決め14）
        let is_srgb = match &photo.icc {
            None => true,
            Some(icc) => {
                photo.icc_source == IccSource::AssumedSrgb
                    || photo.icc_source == IccSource::Unusable
                    || core_image::color::srgb_icc()
                        .map(|s| &s == icc)
                        .unwrap_or(false)
            }
        };
        let mut out = photo.clone();
        for (img, (x, y)) in items {
            let overlay: std::borrow::Cow<RgbaImage> = if is_srgb {
                std::borrow::Cow::Borrowed(img.as_ref())
            } else {
                let mut o = Image::new_rgb8(img.width, img.height, Vec::new());
                o.pixels = Pixels::Rgba8(img.rgba.clone());
                o.icc = Some(core_image::color::srgb_icc()?);
                o.icc_source = IccSource::Embedded;
                let c = engine.convert_to(&o, photo.icc.as_deref().unwrap_or(&[]))?;
                let rgba = match c.pixels {
                    Pixels::Rgba8(v) => v,
                    Pixels::Rgb8(v) => v
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .zip(img.rgba.as_chunks::<4>().0)
                        .flat_map(|(p, a)| [p[0], p[1], p[2], a[3]])
                        .collect(),
                    _ => img.rgba.clone(),
                };
                std::borrow::Cow::Owned(RgbaImage {
                    width: img.width,
                    height: img.height,
                    rgba,
                })
            };
            blend_onto(&mut out, &overlay, *x, *y);
        }
        Ok(out)
    }
}

fn to_rgba(pm: Pixmap) -> RgbaImage {
    let (w, h) = (pm.width(), pm.height());
    RgbaImage {
        width: w,
        height: h,
        rgba: pm.take_demultiplied(),
    }
}

fn blend_onto(photo: &mut Image, ov: &RgbaImage, x0: i32, y0: i32) {
    let (pw, ph) = (photo.width as i32, photo.height as i32);
    let ch = photo.pixels.channels();
    for oy in 0..ov.height as i32 {
        let py = y0 + oy;
        if py < 0 || py >= ph {
            continue;
        }
        for ox in 0..ov.width as i32 {
            let px = x0 + ox;
            if px < 0 || px >= pw {
                continue;
            }
            let si = ((oy as u32 * ov.width + ox as u32) * 4) as usize;
            let a = ov.rgba[si + 3] as u32;
            if a == 0 {
                continue;
            }
            let di = ((py * pw + px) as usize) * ch;
            match &mut photo.pixels {
                Pixels::Rgb8(v) | Pixels::Rgba8(v) => {
                    for c in 0..3 {
                        let s = ov.rgba[si + c] as u32;
                        let d = v[di + c] as u32;
                        v[di + c] = ((s * a + d * (255 - a) + 127) / 255) as u8;
                    }
                }
                Pixels::Rgb16(v) | Pixels::Rgba16(v) => {
                    for c in 0..3 {
                        let s = ov.rgba[si + c] as u64 * 257;
                        let d = v[di + c] as u64;
                        v[di + c] = ((s * a as u64 + d * (255 - a as u64) + 127) / 255) as u16;
                    }
                }
            }
        }
    }
}
