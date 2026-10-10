// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-111 の内側：文字の組み立て（第4章 3.3、3.5）。HarfRust。縦書きは自作（段1設計 3・4）。

use harfrust::{Direction as HbDirection, ShapeOptions, ShaperData, UnicodeBuffer};
use skrifa::instance::{LocationRef, Size};
use skrifa::MetadataProvider;
use unicode_bidi::BidiInfo;
use unicode_segmentation::UnicodeSegmentation;

use crate::fonts::{FontId, Fonts};
use crate::style::{Align, Direction, TextStyle};

/// 置かれた字形。`x`・`y` は字の原点（横書きはベースライン、縦書きは縦の原点）。画素。
#[derive(Clone, Debug, PartialEq)]
pub struct ShapedGlyph {
    pub font: FontId,
    pub gid: u32,
    pub x: f32,
    pub y: f32,
    /// 縦書きの中の英数字（原点で90度右に回す）。
    pub rotate90: bool,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct ShapedLine {
    pub glyphs: Vec<ShapedGlyph>,
    /// 横書きは幅、縦書きは高さ。
    pub advance: f32,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct ShapedText {
    pub lines: Vec<ShapedLine>,
    pub width: f32,
    pub height: f32,
    pub size_px: f32,
    pub ascent: f32,
    pub descent: f32,
    pub missing: Vec<char>,
    pub direction: Direction,
}

pub trait Shaper: Send + Sync {
    /// `chain` は主のフォントと代わりの並び（空なら呼ぶ側が既定を当てる）。
    fn shape(
        &self,
        fonts: &Fonts,
        text: &str,
        style: &TextStyle,
        chain: &[FontId],
        size_px: f32,
    ) -> ShapedText;
}

pub struct HarfRustShaper;

/// 英数字（縦書きで語ごとに回す）：ASCII の英数字と記号、Latin-1・Latin 拡張。
fn is_latin_like(c: char) -> bool {
    (c.is_ascii() && !c.is_whitespace() && !c.is_control())
        || ('\u{00C0}'..='\u{024F}').contains(&c)
}

/// 字素ごとにフォントを選び、同じフォントの連なりに切る。
pub(crate) fn font_runs(
    fonts: &Fonts,
    line: &str,
    chain: &[FontId],
    missing: &mut Vec<char>,
) -> Vec<(usize, usize, FontId)> {
    let mut runs: Vec<(usize, usize, FontId)> = Vec::new();
    let primary = chain[0];
    for (start, g) in line.grapheme_indices(true) {
        let end = start + g.len();
        let chars: Vec<char> = g
            .chars()
            .filter(|c| !matches!(c, '\u{200D}' | '\u{FE0F}' | '\u{FE0E}'))
            .collect();
        let font = chain
            .iter()
            .copied()
            .find(|&f| {
                chars
                    .iter()
                    .all(|&c| c.is_whitespace() || fonts.has_glyph(f, c))
            })
            .unwrap_or_else(|| {
                for c in &chars {
                    if !c.is_whitespace() && !missing.contains(c) {
                        missing.push(*c);
                    }
                }
                primary
            });
        match runs.last_mut() {
            Some(r) if r.2 == font && r.1 == start => r.1 = end,
            _ => runs.push((start, end, font)),
        }
    }
    runs
}

struct Run {
    start: usize,
    end: usize,
    font: FontId,
    rtl: bool,
}

/// 横書き：視覚順の run とフォントの run を交差させる。
fn visual_runs(fonts: &Fonts, line: &str, chain: &[FontId], missing: &mut Vec<char>) -> Vec<Run> {
    let frs = font_runs(fonts, line, chain, missing);
    let bidi = BidiInfo::new(line, None);
    let mut out = Vec::new();
    if bidi.paragraphs.is_empty() {
        return out;
    }
    let para = &bidi.paragraphs[0];
    let (levels, vruns) = bidi.visual_runs(para, para.range.clone());
    for vr in vruns {
        let rtl = levels[vr.start].is_rtl();
        let mut pieces: Vec<Run> = frs
            .iter()
            .filter_map(|&(s, e, f)| {
                let (a, b) = (s.max(vr.start), e.min(vr.end));
                (a < b).then_some(Run {
                    start: a,
                    end: b,
                    font: f,
                    rtl,
                })
            })
            .collect();
        if rtl {
            pieces.reverse();
        }
        out.extend(pieces);
    }
    out
}

/// 1つの字形：gid、x_advance、y_advance、x_offset、y_offset（画素）。
type G = (u32, f32, f32, f32, f32);

fn shape_run(
    fonts: &Fonts,
    font: FontId,
    text: &str,
    dir: HbDirection,
    size_px: f32,
    weight: Option<u16>,
) -> Vec<G> {
    // harfrust は skrifa と read-fonts の版が違うので、同じバイト列から harfrust 側の FontRef を作る
    let bytes = fonts.get(font).data.clone();
    let fref = harfrust::FontRef::new(&bytes).expect("読めた時に確かめた");
    let data = ShaperData::new(&fref);
    let coords: Vec<harfrust::NormalizedCoord> = fonts
        .location(font, weight)
        .iter()
        .map(|c| harfrust::NormalizedCoord::from_bits(c.to_bits()))
        .collect();
    let instance = (!coords.is_empty())
        .then(|| harfrust::ShaperInstance::from_coords(&fref, coords.iter().copied()));
    let shaper = data.shaper(&fref).instance(instance.as_ref()).build();
    let mut buf = UnicodeBuffer::new();
    buf.push_str(text);
    buf.set_direction(dir);
    buf.guess_segment_properties();
    let out = shaper.shape(buf, ShapeOptions::new());
    let s = size_px / fonts.get(font).upem as f32;
    out.glyph_infos()
        .iter()
        .zip(out.glyph_positions())
        .map(|(i, p)| {
            (
                i.glyph_id,
                p.x_advance as f32 * s,
                p.y_advance as f32 * s,
                p.x_offset as f32 * s,
                p.y_offset as f32 * s,
            )
        })
        .collect()
}

fn metrics(fonts: &Fonts, font: FontId, size_px: f32, weight: Option<u16>) -> (f32, f32) {
    let fref = fonts.font_ref(font);
    let coords = fonts.location(font, weight);
    let m = fref.metrics(Size::new(size_px), LocationRef::new(&coords));
    (m.ascent, -m.descent)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Piece {
    /// 英数字の語（回す。数字2桁までは縦中横）。
    Word,
    Space,
    Upright,
}

impl Shaper for HarfRustShaper {
    fn shape(
        &self,
        fonts: &Fonts,
        text: &str,
        style: &TextStyle,
        chain: &[FontId],
        size_px: f32,
    ) -> ShapedText {
        let mut st = ShapedText {
            size_px,
            direction: style.direction,
            ..Default::default()
        };
        if chain.is_empty() {
            return st;
        }
        let (ascent, descent) = metrics(fonts, chain[0], size_px, style.weight);
        st.ascent = ascent;
        st.descent = descent;
        let pitch = size_px * style.line_height;
        let spacing = size_px * style.letter_spacing;
        let lines: Vec<&str> = text.split('\n').collect();
        match style.direction {
            Direction::Horizontal => {
                for (li, line) in lines.iter().enumerate() {
                    let mut sl = ShapedLine::default();
                    let baseline = ascent + li as f32 * pitch;
                    let mut pen = 0.0f32;
                    for run in visual_runs(fonts, line, chain, &mut st.missing) {
                        let dir = if run.rtl {
                            HbDirection::RightToLeft
                        } else {
                            HbDirection::LeftToRight
                        };
                        let sh = shape_run(
                            fonts,
                            run.font,
                            &line[run.start..run.end],
                            dir,
                            size_px,
                            style.weight,
                        );
                        for (gid, xa, _ya, xo, yo) in sh {
                            sl.glyphs.push(ShapedGlyph {
                                font: run.font,
                                gid,
                                x: pen + xo,
                                y: baseline - yo,
                                rotate90: false,
                            });
                            pen += xa + spacing;
                        }
                    }
                    if !sl.glyphs.is_empty() {
                        pen -= spacing;
                    }
                    sl.advance = pen.max(0.0);
                    st.lines.push(sl);
                }
                st.width = st.lines.iter().map(|l| l.advance).fold(0.0, f32::max);
                let n = st.lines.len().max(1) as f32;
                st.height = (n - 1.0) * pitch + ascent + descent;
                for l in &mut st.lines {
                    let shift = (st.width - l.advance) * align_factor(style.align);
                    for g in &mut l.glyphs {
                        g.x += shift;
                    }
                }
            }
            Direction::Vertical => {
                let n = lines.len();
                st.width = n as f32 * pitch;
                for (li, line) in lines.iter().enumerate() {
                    let mut sl = ShapedLine::default();
                    let col_x = st.width - pitch / 2.0 - li as f32 * pitch;
                    let mut pen = 0.0f32;
                    for (start, end, font) in font_runs(fonts, line, chain, &mut st.missing) {
                        let mut pieces: Vec<(String, Piece)> = Vec::new();
                        for c in line[start..end].chars() {
                            let k = if c.is_whitespace() {
                                Piece::Space
                            } else if is_latin_like(c) {
                                Piece::Word
                            } else {
                                Piece::Upright
                            };
                            match pieces.last_mut() {
                                Some((s, l)) if *l == k => s.push(c),
                                _ => pieces.push((c.to_string(), k)),
                            }
                        }
                        for (piece, k) in pieces {
                            match k {
                                Piece::Space => {
                                    let sh = shape_run(
                                        fonts,
                                        font,
                                        &piece,
                                        HbDirection::LeftToRight,
                                        size_px,
                                        style.weight,
                                    );
                                    pen += sh.iter().map(|g| g.1).sum::<f32>();
                                }
                                Piece::Word => {
                                    let digits = piece.chars().all(|c| c.is_ascii_digit());
                                    let sh = shape_run(
                                        fonts,
                                        font,
                                        &piece,
                                        HbDirection::LeftToRight,
                                        size_px,
                                        style.weight,
                                    );
                                    let width: f32 = sh.iter().map(|g| g.1).sum();
                                    let (a, d) = metrics(fonts, font, size_px, style.weight);
                                    if style.tcy && digits && piece.chars().count() <= 2 {
                                        // 縦中横：1字分の枠の中央に横に
                                        let base_y = pen + (size_px + a - d) / 2.0;
                                        let mut x = col_x - width / 2.0;
                                        for (gid, xa, _ya, xo, yo) in sh {
                                            sl.glyphs.push(ShapedGlyph {
                                                font,
                                                gid,
                                                x: x + xo,
                                                y: base_y - yo,
                                                rotate90: false,
                                            });
                                            x += xa;
                                        }
                                        pen += size_px + spacing;
                                    } else {
                                        // 90度右に回す：局所 (lx, ly) → (tx − ly, pen + lx)
                                        let tx = col_x - (a - d) / 2.0;
                                        let n_glyphs = sh.len();
                                        let mut x = 0.0f32;
                                        for (gid, xa, _ya, xo, yo) in sh {
                                            sl.glyphs.push(ShapedGlyph {
                                                font,
                                                gid,
                                                x: tx + yo,
                                                y: pen + x + xo,
                                                rotate90: true,
                                            });
                                            x += xa + spacing;
                                        }
                                        pen += width + spacing * n_glyphs as f32;
                                    }
                                }
                                Piece::Upright => {
                                    let sh = shape_run(
                                        fonts,
                                        font,
                                        &piece,
                                        HbDirection::TopToBottom,
                                        size_px,
                                        style.weight,
                                    );
                                    for (gid, _xa, ya, xo, yo) in sh {
                                        sl.glyphs.push(ShapedGlyph {
                                            font,
                                            gid,
                                            x: col_x + xo,
                                            y: pen - yo,
                                            rotate90: false,
                                        });
                                        pen += -ya + spacing;
                                    }
                                }
                            }
                        }
                    }
                    if !sl.glyphs.is_empty() {
                        pen -= spacing;
                    }
                    sl.advance = pen.max(0.0);
                    st.lines.push(sl);
                }
                st.height = st.lines.iter().map(|l| l.advance).fold(0.0, f32::max);
                for l in &mut st.lines {
                    let shift = (st.height - l.advance) * align_factor(style.align);
                    for g in &mut l.glyphs {
                        g.y += shift;
                    }
                }
            }
        }
        st
    }
}

fn align_factor(a: Align) -> f32 {
    match a {
        Align::Start => 0.0,
        Align::Center => 0.5,
        Align::End => 1.0,
    }
}
