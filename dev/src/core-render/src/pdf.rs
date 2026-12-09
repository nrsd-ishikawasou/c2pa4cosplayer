// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-115：PDF/A と PDF/UA の文書（第1章 10.11）。krilla。

use std::num::NonZeroU16;

use core_common::error::{Category, Fault};
use core_common::text::Lang;
use krilla::configure::{Accessibility, Archival as KArchival, ConfigurationBuilder};
use krilla::destination::XyzDestination;
use krilla::embed::{AssociationKind as KAssociation, EmbeddedFile, MimeType};
use krilla::geom::{Point, Size, Transform as KTransform};
use krilla::metadata::{DateTime, Metadata};
use krilla::outline::{Outline, OutlineNode};
use krilla::page::PageSettings;
use krilla::tagging::{ContentTag, Identifier, SpanTag, Tag, TagGroup, TagTree};
use krilla::text::{Font, TextDirection};
use krilla::{Document, SerializeSettings};

use crate::fonts::{FontId, Fonts};
use crate::shape::Shaper;

/// A4（pt）。
pub(crate) const PAGE_W: f32 = 595.28;
pub(crate) const PAGE_H: f32 = 841.89;
/// 余白 20mm。
pub(crate) const MARGIN: f32 = 56.69;
pub(crate) const BODY_PT: f32 = 11.0;
pub(crate) const H1_PT: f32 = 18.0;
pub(crate) const H2_PT: f32 = 14.0;
pub(crate) const LINE: f32 = 1.4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocKind {
    /// 第8章 5.1 の緊急キット（BAK）。
    EmergencyKit,
    /// 第6章 3.4 の報告書、手がかりの書き出し（CAS）。
    CaseReport,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Archival {
    A2u,
    A3u,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Association {
    Source,
    Data,
    Alternative,
    Supplement,
    Unspecified,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Section {
    Heading {
        level: u8,
        text: String,
    },
    Paragraph(String),
    Table {
        header: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    /// PNG の画像と代替の文。幅は pt。
    Figure {
        png: Vec<u8>,
        alt: String,
        width_pt: f32,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Embedded {
    pub name: String,
    pub mime: String,
    pub description: String,
    pub association: Association,
    pub data: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PdfDocument {
    pub kind: DocKind,
    pub title: String,
    pub lang: Lang,
    pub archival: Archival,
    pub sections: Vec<Section>,
    pub embedded: Vec<Embedded>,
    /// 作成日（年, 月, 日）。
    pub created: (u16, u8, u8),
}

pub trait PdfWriter: Send + Sync {
    /// 検証（PDF/A-2u または 3u と PDF/UA-1）に通らなければ異常検出。
    fn pdf_a(&self, fonts: &Fonts, doc: &PdfDocument) -> Result<Vec<u8>, Fault>;
}

pub struct Krilla;

fn fault(kind: DocKind, detail: String) -> Fault {
    Fault {
        category: match kind {
            DocKind::EmergencyKit => Category::BAK,
            DocKind::CaseReport => Category::CAS,
        },
        number: 1,
        detail,
        location: None,
    }
    .raise()
}

/// 本文のフォント（段1設計 10）。
pub(crate) fn body_font(fonts: &Fonts, lang: Lang) -> Option<FontId> {
    match lang {
        Lang::ZhHans => fonts.by_family("LXGW WenKai Lite"),
        _ => fonts.by_family("Klee One"),
    }
}

/// 本文のフォントを先頭に、代わりの並び（第4章 6.1 の同梱の4本）。報告書には中国語の ICP 備案号や相手の名前が混ざる。
fn body_chain(fonts: &Fonts, lang: Lang) -> Vec<FontId> {
    let mut chain = Vec::new();
    if let Some(f) = body_font(fonts, lang) {
        chain.push(f);
    }
    for f in fonts.fallback_chain(crate::style::Direction::Horizontal, lang) {
        if !chain.contains(&f) {
            chain.push(f);
        }
    }
    chain
}

/// どのフォントにも無い字は U+FFFD（それも無ければ `?`）に置き換える（PDF/A は .notdef を許さない）。
fn sanitize(fonts: &Fonts, chain: &[FontId], text: &str) -> String {
    let missing = fonts.missing_glyphs(text, chain);
    if missing.is_empty() {
        return text.to_string();
    }
    let sub = if chain
        .first()
        .is_some_and(|&f| fonts.has_glyph(f, '\u{FFFD}'))
    {
        '\u{FFFD}'
    } else {
        '?'
    };
    text.chars()
        .map(|c| if missing.contains(&c) { sub } else { c })
        .collect()
}

/// 字素の境で貪欲に折り返す（幅は HarfRust で測る）。
fn wrap(fonts: &Fonts, chain: &[FontId], text: &str, size: f32, max_w: f32) -> Vec<String> {
    use unicode_segmentation::UnicodeSegmentation;
    let style = crate::style::TextStyle::default();
    let shaper = crate::shape::HarfRustShaper;
    let text = sanitize(fonts, chain, text);
    let mut lines = Vec::new();
    for para in text.split('\n') {
        let mut cur = String::new();
        for g in para.graphemes(true) {
            let cand = format!("{cur}{g}");
            let w = shaper.shape(fonts, &cand, &style, chain, size).width;
            if w > max_w && !cur.is_empty() {
                lines.push(std::mem::take(&mut cur).trim_end().to_string());
                cur = g.trim_start().to_string();
            } else {
                cur = cand;
            }
        }
        lines.push(cur);
    }
    lines
}

/// 頁に流した後の描く命令（段1設計 10）。
enum Op {
    Text {
        page: usize,
        x: f32,
        y: f32,
        size: f32,
        text: String,
        slot: usize,
    },
    Image {
        page: usize,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        png: Vec<u8>,
        slot: usize,
    },
}

/// タグの木の下書き（識別子は描いた後に入る）。
enum TagNode {
    Group(GroupKind, Vec<TagNode>),
    Leaf(usize),
}

enum GroupKind {
    H(u8, String),
    P,
    Table,
    TR,
    TH,
    TD,
    Figure(String),
}

struct Flow {
    ops: Vec<Op>,
    tags: Vec<TagNode>,
    page: usize,
    y: f32,
    slots: usize,
    /// 見出し（階層、文、頁、y）。しおり（PDF/UA の outline）に使う。
    headings: Vec<(u8, String, usize, f32)>,
}

impl Flow {
    fn need(&mut self, h: f32) {
        if self.y + h > PAGE_H - MARGIN {
            self.page += 1;
            self.y = MARGIN;
        }
    }
    fn slot(&mut self) -> usize {
        self.slots += 1;
        self.slots - 1
    }
    fn lines(&mut self, lines: &[String], size: f32, x: f32) -> Vec<TagNode> {
        let mut leaves = Vec::new();
        for text in lines {
            self.need(size * LINE);
            self.y += size * LINE;
            if text.is_empty() {
                continue;
            }
            let slot = self.slot();
            self.ops.push(Op::Text {
                page: self.page,
                x,
                y: self.y,
                size,
                text: text.clone(),
                slot,
            });
            leaves.push(TagNode::Leaf(slot));
        }
        leaves
    }
}

fn build(node: TagNode, ids: &[Option<Identifier>]) -> Option<krilla::tagging::Node> {
    match node {
        TagNode::Leaf(slot) => ids[slot].map(krilla::tagging::Node::from),
        TagNode::Group(kind, children) => {
            let mut g = match kind {
                GroupKind::H(l, title) => TagGroup::new(Tag::Hn(
                    NonZeroU16::new(l.clamp(1, 6) as u16).unwrap(),
                    Some(title),
                )),
                GroupKind::P => TagGroup::new(Tag::P),
                GroupKind::Table => TagGroup::new(Tag::Table),
                GroupKind::TR => TagGroup::new(Tag::TR),
                GroupKind::TH => TagGroup::new(Tag::TH(krilla::tagging::TableHeaderScope::Column)),
                GroupKind::TD => TagGroup::new(Tag::TD),
                GroupKind::Figure(alt) => TagGroup::new(Tag::Figure(Some(alt))),
            };
            for c in children {
                if let Some(n) = build(c, ids) {
                    g.push(n);
                }
            }
            Some(g.into())
        }
    }
}

impl PdfWriter for Krilla {
    fn pdf_a(&self, fonts: &Fonts, doc: &PdfDocument) -> Result<Vec<u8>, Fault> {
        body_font(fonts, doc.lang).ok_or_else(|| fault(doc.kind, "no body font".into()))?;
        let chain = body_chain(fonts, doc.lang);
        let mut kfonts: Vec<(FontId, Font)> = Vec::new();
        for &f in &chain {
            let data = fonts.get(f).data.clone();
            let kf = Font::new(krilla::Data::from(data), 0)
                .ok_or_else(|| fault(doc.kind, "font".into()))?;
            kfonts.push((f, kf));
        }
        let shaper = crate::shape::HarfRustShaper;
        let style = crate::style::TextStyle::default();
        let archival = match doc.archival {
            Archival::A2u => KArchival::A2_U,
            Archival::A3u => KArchival::A3_U,
        };
        let configuration = ConfigurationBuilder::new()
            .with_archival_validator(archival)
            .with_accessibility_validator(Accessibility::UA1)
            .finish()
            .map_err(|e| fault(doc.kind, format!("configuration: {e:?}")))?;
        let settings = SerializeSettings {
            configuration,
            xmp_metadata: true,
            compress_content_streams: true,
            ..Default::default()
        };
        let max_w = PAGE_W - MARGIN * 2.0;
        // 1. 頁に流す（純粋）
        let mut flow = Flow {
            ops: Vec::new(),
            tags: Vec::new(),
            page: 0,
            y: MARGIN,
            slots: 0,
            headings: Vec::new(),
        };
        for s in &doc.sections {
            match s {
                Section::Heading { level, text } => {
                    let size = if *level <= 1 { H1_PT } else { H2_PT };
                    let lines = wrap(fonts, &chain, text, size, max_w);
                    flow.need(size * LINE);
                    flow.headings
                        .push((*level, text.clone(), flow.page, flow.y));
                    let leaves = flow.lines(&lines, size, MARGIN);
                    flow.tags
                        .push(TagNode::Group(GroupKind::H(*level, text.clone()), leaves));
                }
                Section::Paragraph(text) => {
                    let lines = wrap(fonts, &chain, text, BODY_PT, max_w);
                    let leaves = flow.lines(&lines, BODY_PT, MARGIN);
                    flow.tags.push(TagNode::Group(GroupKind::P, leaves));
                }
                Section::Table { header, rows } => {
                    let cols = header.len().max(1);
                    let cw = max_w / cols as f32;
                    let mut trs = Vec::new();
                    for (ri, row) in std::iter::once(header).chain(rows.iter()).enumerate() {
                        let cells: Vec<Vec<String>> = row
                            .iter()
                            .map(|c| wrap(fonts, &chain, c, BODY_PT, cw - 4.0))
                            .collect();
                        let n = cells.iter().map(|c| c.len()).max().unwrap_or(1).max(1);
                        flow.need(n as f32 * BODY_PT * LINE);
                        let top = flow.y;
                        let mut tds = Vec::new();
                        for (ci, cell) in cells.iter().enumerate() {
                            flow.y = top;
                            let leaves = flow.lines(cell, BODY_PT, MARGIN + ci as f32 * cw);
                            tds.push(TagNode::Group(
                                if ri == 0 {
                                    GroupKind::TH
                                } else {
                                    GroupKind::TD
                                },
                                leaves,
                            ));
                        }
                        flow.y = top + n as f32 * BODY_PT * LINE;
                        trs.push(TagNode::Group(GroupKind::TR, tds));
                    }
                    flow.tags.push(TagNode::Group(GroupKind::Table, trs));
                }
                Section::Figure { png, alt, width_pt } => {
                    let image =
                        krilla::image::Image::from_png(krilla::Data::from(png.clone()), false)
                            .map_err(|e| fault(doc.kind, format!("png: {e}")))?;
                    let (iw, ih) = image.size();
                    let w = width_pt.min(max_w).max(1.0);
                    let h = w * ih as f32 / iw.max(1) as f32;
                    flow.need(h + BODY_PT);
                    let slot = flow.slot();
                    flow.ops.push(Op::Image {
                        page: flow.page,
                        x: MARGIN,
                        y: flow.y,
                        w,
                        h,
                        png: png.clone(),
                        slot,
                    });
                    flow.y += h + BODY_PT;
                    flow.tags.push(TagNode::Group(
                        GroupKind::Figure(alt.clone()),
                        vec![TagNode::Leaf(slot)],
                    ));
                }
            }
        }
        // 2. 描く（頁ごとに Surface は1つ）
        let mut document = Document::new_with(settings);
        document.set_metadata(
            Metadata::new()
                .title(doc.title.clone())
                .language(doc.lang.tag().to_string())
                .creator("c2pa4cosplayer".to_string())
                .producer("krilla".to_string())
                .creation_date(
                    DateTime::new(doc.created.0)
                        .month(doc.created.1)
                        .day(doc.created.2),
                ),
        );
        let n_pages = flow.page + 1;
        let mut ids: Vec<Option<Identifier>> = vec![None; flow.slots];
        for p in 0..n_pages {
            let mut page =
                document.start_page_with(PageSettings::new(Size::from_wh(PAGE_W, PAGE_H).unwrap()));
            let mut surface = page.surface();
            for op in &flow.ops {
                match op {
                    Op::Text {
                        page: op_page,
                        x,
                        y,
                        size,
                        text,
                        slot,
                    } if *op_page == p => {
                        // 字素ごとにフォントを選び、同じフォントの連なりごとに描く（代わりのフォント）
                        let mut missing = Vec::new();
                        let runs = crate::shape::font_runs(fonts, text, &chain, &mut missing);
                        let id = surface.start_tagged(ContentTag::Span(SpanTag::empty()));
                        let mut cx = *x;
                        for (s, e, f) in runs {
                            let piece = &text[s..e];
                            let kf = kfonts
                                .iter()
                                .find(|(id, _)| *id == f)
                                .map(|(_, k)| k.clone())
                                .ok_or_else(|| fault(doc.kind, "font run".into()))?;
                            surface.draw_text(
                                Point::from_xy(cx, *y),
                                kf,
                                *size,
                                piece,
                                false,
                                TextDirection::Auto,
                            );
                            cx += shaper.shape(fonts, piece, &style, &[f], *size).width;
                        }
                        surface.end_tagged();
                        ids[*slot] = Some(id);
                    }
                    Op::Image {
                        page: op_page,
                        x,
                        y,
                        w,
                        h,
                        png,
                        slot,
                    } if *op_page == p => {
                        let image =
                            krilla::image::Image::from_png(krilla::Data::from(png.clone()), false)
                                .map_err(|e| fault(doc.kind, format!("png: {e}")))?;
                        let id = surface.start_tagged(ContentTag::Other);
                        surface.push_transform(&KTransform::from_translate(*x, *y));
                        surface.draw_image(image, Size::from_wh(*w, *h).unwrap());
                        surface.pop();
                        surface.end_tagged();
                        ids[*slot] = Some(id);
                    }
                    _ => {}
                }
            }
            surface.finish();
            page.finish();
        }
        // 3. タグの木
        let mut tree = TagTree::new().with_lang(Some(doc.lang.tag().to_string()));
        for t in flow.tags {
            if let Some(n) = build(t, &ids) {
                tree.push(n);
            }
        }
        document.set_tag_tree(tree);
        // しおり（PDF/UA-1 は文書の outline を求める）
        let mut outline = Outline::new();
        let mut last_top: Option<OutlineNode> = None;
        for (level, text, page, y) in &flow.headings {
            let node = OutlineNode::new(
                text.clone(),
                XyzDestination::new(*page, Point::from_xy(MARGIN, PAGE_H - *y)),
            );
            if *level <= 1 {
                if let Some(t) = last_top.take() {
                    outline.push_child(t);
                }
                last_top = Some(node);
            } else if let Some(t) = &mut last_top {
                t.push_child(node);
            } else {
                outline.push_child(node);
            }
        }
        if let Some(t) = last_top.take() {
            outline.push_child(t);
        }
        document.set_outline(outline);
        let modified = DateTime::new(doc.created.0)
            .month(doc.created.1)
            .day(doc.created.2);
        for e in &doc.embedded {
            let file = EmbeddedFile {
                path: e.name.clone(),
                mime_type: MimeType::new(&e.mime),
                description: Some(e.description.clone()),
                association_kind: match e.association {
                    Association::Source => KAssociation::Source,
                    Association::Data => KAssociation::Data,
                    Association::Alternative => KAssociation::Alternative,
                    Association::Supplement => KAssociation::Supplement,
                    Association::Unspecified => KAssociation::Unspecified,
                },
                data: krilla::Data::from(e.data.clone()),
                modification_date: Some(modified),
                compress: Some(true),
                location: None,
            };
            if document.embed_file(file).is_none() {
                return Err(fault(doc.kind, format!("embed {}", e.name)));
            }
        }
        document
            .finish()
            .map_err(|e| fault(doc.kind, format!("{e:?}")))
    }
}
