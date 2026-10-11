// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-143〜B-145：編集・一括の手直し・自動配置・プレビュー（第4章 4.2、4.3、7.2、9.4、12.3。段1設計 4・9〜11）。

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_common::error::Event;
use core_common::qr::Pixels8;
use core_common::text::{self, Lang};
use core_image::thumbs::Thumbs;
use core_image::Image;
use core_render::contrast::ContrastRule;
use core_render::layout::{Issue as LayoutIssue, Layout, Layouter, Rect};
use core_render::render::Renderer;
use core_render::shape::Shaper;
use core_render::snapshot::{
    Block, ImageLayer, Inserts, Layer, LayerKind, RgbaImage, TemplateSnapshot,
};
use core_render::style::{
    Anchor, ColorSpec, DateFormat, Direction, Placement, Recolor, TextStyle, Tiling,
};
use core_render::Fonts;

use crate::history::{History, HistoryTarget};
use crate::model::*;
use crate::saliency::{candidate_rect, Placer, SaliencyModel};
use crate::{inp, limits, SAMPLE_WORK_ID};

/// 描画に要る部品（app-client が1つ作って渡す）。
pub struct RenderCtx<'a> {
    pub fonts: &'a Fonts,
    pub shaper: &'a dyn Shaper,
    pub contrast: &'a dyn ContrastRule,
    pub lang: Lang,
    /// `assets/`（画像の層の素材）。
    pub assets_dir: PathBuf,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// 作業のテンプレートの写し（または「テンプレートを直す」のテンプレート）。
    Template,
    /// 写真の手直し（第4章 DD-4-1）。
    Photo(u32),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EditOp {
    SetBlockPosition {
        block: String,
        anchor: Anchor,
        inset: (f32, f32),
    },
    SetBlockScale {
        block: String,
        scale: f32,
    },
    SetBlockRotation {
        block: String,
        rotation: f32,
    },
    AddBlock {
        block: Block,
    },
    RemoveBlock {
        block: String,
    },
    RenameBlock {
        block: String,
        name: String,
    },
    SetAutoPlace {
        block: String,
        auto_place: bool,
    },
    SetPlacement {
        block: String,
        placement: Placement,
        tile: Option<Tiling>,
    },
    AddLayer {
        block: String,
        layer: Layer,
    },
    DuplicateLayer {
        layer: String,
    },
    RemoveLayer {
        layer: String,
    },
    RenameLayer {
        layer: String,
        name: String,
    },
    ReorderLayer {
        block: String,
        #[cfg_attr(feature = "specta", specta(type = core_common::specta::Num64))]
        from: usize,
        #[cfg_attr(feature = "specta", specta(type = core_common::specta::Num64))]
        to: usize,
    },
    SetLayerVisible {
        layer: String,
        visible: bool,
    },
    SetLayerLocked {
        layer: String,
        locked: bool,
    },
    SetLayerOpacity {
        layer: String,
        opacity: f32,
    },
    SetLayerOffset {
        layer: String,
        offset: (f32, f32),
    },
    SetLayerRotation {
        layer: String,
        rotation: f32,
    },
    MoveLayerToBlock {
        layer: String,
        block: String,
    },
    SetText {
        layer: String,
        content: String,
    },
    SetStyle {
        layer: String,
        style: TextStyle,
    },
    SetImageLayer {
        layer: String,
        width: f32,
        recolor: Recolor,
    },
    /// 写真の手直しの層の色（第4章 12.3 と同じ値）。
    SetLayerColor {
        layer: String,
        color: ColorSpec,
    },
    /// 受け渡し用にも入れる（テンプレートの欄。第4章 4。2026-10-12：画面に有って Rust に無かった）
    SetDeliveryToo {
        delivery_too: bool,
    },
}

impl EditOp {
    /// 畳む鍵（第4章 10.2）。
    pub fn coalesce_key(&self) -> Option<String> {
        match self {
            EditOp::SetBlockPosition { block, .. } => Some(format!("move:{block}")),
            EditOp::SetBlockScale { block, .. } => Some(format!("scale:{block}")),
            EditOp::SetBlockRotation { block, .. } => Some(format!("rotate:{block}")),
            EditOp::SetText { layer, .. } => Some(format!("text:{layer}")),
            EditOp::SetStyle { layer, .. } => Some(format!("style:{layer}")),
            EditOp::SetLayerOffset { layer, .. } => Some(format!("offset:{layer}")),
            _ => None,
        }
    }
    pub fn label_key(&self) -> &'static str {
        match self {
            EditOp::SetBlockPosition { .. } => "core.work.step.move",
            EditOp::SetBlockScale { .. } => "core.work.step.scale",
            EditOp::SetBlockRotation { .. } => "core.work.step.rotate",
            EditOp::AddBlock { .. } => "core.work.step.add_block",
            EditOp::RemoveBlock { .. } => "core.work.step.remove_block",
            EditOp::RenameBlock { .. } => "core.work.step.rename_block",
            EditOp::SetAutoPlace { .. } => "core.work.step.auto_place_flag",
            EditOp::SetPlacement { .. } => "core.work.step.placement",
            EditOp::AddLayer { .. } => "core.work.step.add_layer",
            EditOp::DuplicateLayer { .. } => "core.work.step.duplicate_layer",
            EditOp::RemoveLayer { .. } => "core.work.step.remove_layer",
            EditOp::RenameLayer { .. } => "core.work.step.rename_layer",
            EditOp::ReorderLayer { .. } => "core.work.step.reorder_layer",
            EditOp::SetLayerVisible { .. } => "core.work.step.visible",
            EditOp::SetLayerLocked { .. } => "core.work.step.locked",
            EditOp::SetLayerOpacity { .. } => "core.work.step.opacity",
            EditOp::SetLayerOffset { .. } => "core.work.step.offset",
            EditOp::SetLayerRotation { .. } => "core.work.step.layer_rotate",
            EditOp::MoveLayerToBlock { .. } => "core.work.step.move_layer",
            EditOp::SetText { .. } => "core.work.step.text",
            EditOp::SetStyle { .. } => "core.work.step.style",
            EditOp::SetImageLayer { .. } => "core.work.step.image",
            EditOp::SetLayerColor { .. } => "core.work.step.color",
            EditOp::SetDeliveryToo { .. } => "core.work.step.delivery_too",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BulkOp {
    SetAnchor { block: String, anchor: Anchor },
    SetLayerVisible { layer: String, visible: bool },
    SetLayerColor { layer: String, color: ColorSpec },
    AutoPlace,
    ClearOverrides,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Viewport {
    /// 表示の大きさ（画面の画素）。
    pub width: u32,
    pub height: u32,
    /// 写真の原寸に対する倍率（1 が等倍）。
    pub scale: f32,
    /// 見えている範囲の左上（写真の座標）。
    pub origin: (u32, u32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct PreviewFrame {
    pub photo_preview: Option<PathBuf>,
    /// 倍率を超えた時の、見えている範囲の原寸の切り出し。
    pub region: Option<RgbaImage>,
    /// まとまりごとの透過の画像と枠（表示の座標）。
    pub blocks: Vec<(String, RgbaImage, Rect)>,
    pub issues: Vec<(String, LayoutIssue)>,
}

pub struct Editor;

fn find_layer_mut<'a>(blocks: &'a mut [Block], id: &str) -> Option<(usize, &'a mut Layer)> {
    for (bi, b) in blocks.iter_mut().enumerate() {
        if let Some(l) = b.layers.iter_mut().find(|l| l.id == id) {
            return Some((bi, l));
        }
    }
    None
}

fn block_mut<'a>(blocks: &'a mut [Block], id: &str) -> Result<&'a mut Block, Event> {
    blocks
        .iter_mut()
        .find(|b| b.id == id)
        .ok_or_else(|| inp(15))
}

fn layer_count(blocks: &[Block]) -> usize {
    blocks.iter().map(|b| b.layers.len()).sum()
}

fn check_text(layer: &Layer) -> Result<(), Event> {
    if let LayerKind::Text { text: t } = &layer.kind {
        if t.content.chars().count() > limits::MAX_TEXT_CHARS {
            return Err(inp(15));
        }
    }
    Ok(())
}

/// テンプレート（写し）への操作（第4章 4.2、4.3）。
pub fn apply_to_template(t: &mut Template, op: &EditOp) -> Result<(), Event> {
    let blocks = &mut t.blocks;
    match op {
        EditOp::SetBlockPosition {
            block,
            anchor,
            inset,
        } => {
            let b = block_mut(blocks, block)?;
            b.anchor = *anchor;
            b.inset = *inset;
        }
        EditOp::SetBlockScale { block, scale } => block_mut(blocks, block)?.scale = scale.max(0.01),
        EditOp::SetBlockRotation { block, rotation } => {
            block_mut(blocks, block)?.rotation = rotation.clamp(-180.0, 180.0)
        }
        EditOp::AddBlock { block } => {
            if blocks.len() >= limits::MAX_BLOCKS
                || layer_count(blocks) + block.layers.len() > limits::MAX_LAYERS
            {
                return Err(inp(15));
            }
            for l in &block.layers {
                check_text(l)?;
            }
            blocks.push(block.clone());
        }
        EditOp::RemoveBlock { block } => blocks.retain(|b| &b.id != block),
        EditOp::RenameBlock { block, name } => block_mut(blocks, block)?.name = name.clone(),
        EditOp::SetDeliveryToo { delivery_too } => t.delivery_too = *delivery_too,
        EditOp::SetAutoPlace { block, auto_place } => {
            block_mut(blocks, block)?.auto_place = *auto_place
        }
        EditOp::SetPlacement {
            block,
            placement,
            tile,
        } => {
            let b = block_mut(blocks, block)?;
            b.placement = *placement;
            b.tile = if *placement == Placement::Tile {
                Some(tile.unwrap_or_default())
            } else {
                None
            };
            if *placement == Placement::Tile {
                b.auto_place = false;
            }
        }
        EditOp::AddLayer { block, layer } => {
            if layer_count(blocks) >= limits::MAX_LAYERS {
                return Err(inp(15));
            }
            check_text(layer)?;
            block_mut(blocks, block)?.layers.insert(0, layer.clone());
        }
        EditOp::DuplicateLayer { layer } => {
            if layer_count(blocks) >= limits::MAX_LAYERS {
                return Err(inp(15));
            }
            let (bi, l) = find_layer_mut(blocks, layer).ok_or_else(|| inp(15))?;
            let mut copy = l.clone();
            copy.id = uuid::Uuid::now_v7().to_string();
            blocks[bi].layers.insert(0, copy);
        }
        EditOp::RemoveLayer { layer } => {
            for b in blocks.iter_mut() {
                b.layers.retain(|l| &l.id != layer);
            }
        }
        EditOp::RenameLayer { layer, name } => {
            find_layer_mut(blocks, layer).ok_or_else(|| inp(15))?.1.name = name.clone()
        }
        EditOp::ReorderLayer { block, from, to } => {
            let b = block_mut(blocks, block)?;
            if *from >= b.layers.len() || *to >= b.layers.len() {
                return Err(inp(15));
            }
            let l = b.layers.remove(*from);
            b.layers.insert(*to, l);
        }
        EditOp::SetLayerVisible { layer, visible } => {
            find_layer_mut(blocks, layer)
                .ok_or_else(|| inp(15))?
                .1
                .visible = *visible
        }
        EditOp::SetLayerLocked { layer, locked } => {
            find_layer_mut(blocks, layer)
                .ok_or_else(|| inp(15))?
                .1
                .locked = *locked
        }
        EditOp::SetLayerOpacity { layer, opacity } => {
            find_layer_mut(blocks, layer)
                .ok_or_else(|| inp(15))?
                .1
                .opacity = opacity.clamp(0.0, 1.0)
        }
        EditOp::SetLayerOffset { layer, offset } => {
            find_layer_mut(blocks, layer)
                .ok_or_else(|| inp(15))?
                .1
                .offset = *offset
        }
        EditOp::SetLayerRotation { layer, rotation } => {
            find_layer_mut(blocks, layer)
                .ok_or_else(|| inp(15))?
                .1
                .rotation = rotation.clamp(-180.0, 180.0)
        }
        EditOp::MoveLayerToBlock { layer, block } => {
            let mut taken = None;
            for b in blocks.iter_mut() {
                if let Some(i) = b.layers.iter().position(|l| &l.id == layer) {
                    taken = Some(b.layers.remove(i));
                }
            }
            let l = taken.ok_or_else(|| inp(15))?;
            block_mut(blocks, block)?.layers.insert(0, l);
        }
        EditOp::SetText { layer, content } => {
            if content.chars().count() > limits::MAX_TEXT_CHARS {
                return Err(inp(15));
            }
            let (_, l) = find_layer_mut(blocks, layer).ok_or_else(|| inp(15))?;
            match &mut l.kind {
                LayerKind::Text { text: t } => t.content = content.clone(),
                _ => return Err(inp(15)),
            }
        }
        EditOp::SetStyle { layer, style } => {
            let (_, l) = find_layer_mut(blocks, layer).ok_or_else(|| inp(15))?;
            match &mut l.kind {
                LayerKind::Text { text: t } => t.style = style.clone(),
                _ => return Err(inp(15)),
            }
        }
        EditOp::SetImageLayer {
            layer,
            width,
            recolor,
        } => {
            let (_, l) = find_layer_mut(blocks, layer).ok_or_else(|| inp(15))?;
            match &mut l.kind {
                LayerKind::Image { image: i } => {
                    i.width = width.max(0.001);
                    i.recolor = *recolor;
                }
                _ => return Err(inp(15)),
            }
        }
        EditOp::SetLayerColor { layer, color } => {
            let (_, l) = find_layer_mut(blocks, layer).ok_or_else(|| inp(15))?;
            match &mut l.kind {
                LayerKind::Text { text: t } => t.style.color = *color,
                LayerKind::Image { image: i } => {
                    i.recolor = match color {
                        ColorSpec::Auto => Recolor::Auto,
                        ColorSpec::Fixed(c) => Recolor::Color(*c),
                    }
                }
            }
        }
    }
    Ok(())
}

/// 写真の手直しへの操作（まとまりの位置・大きさ・回転、層の表示・色、その写真だけの層）。
pub fn apply_to_photo(photo: &mut Photo, template: &Template, op: &EditOp) -> Result<(), Event> {
    let ov = &mut photo.overrides;
    let is_extra = |id: &str| ov.extra_layers.iter().any(|e| e.layer.id == id);
    match op {
        EditOp::SetBlockPosition {
            block,
            anchor,
            inset,
        } => {
            let b = ov.blocks.entry(block.clone()).or_default();
            b.anchor = Some(*anchor);
            b.inset = Some(*inset);
        }
        EditOp::SetBlockScale { block, scale } => {
            ov.blocks.entry(block.clone()).or_default().scale = Some(scale.max(0.01))
        }
        EditOp::SetBlockRotation { block, rotation } => {
            ov.blocks.entry(block.clone()).or_default().rotation = Some(*rotation)
        }
        EditOp::SetLayerVisible { layer, visible } if !is_extra(layer) => {
            ov.layers.entry(layer.clone()).or_default().visible = Some(*visible)
        }
        EditOp::SetLayerColor { layer, color } if !is_extra(layer) => {
            ov.layers.entry(layer.clone()).or_default().color = Some(*color)
        }
        EditOp::AddLayer { block, layer } => {
            if !template.blocks.iter().any(|b| &b.id == block) {
                return Err(inp(15));
            }
            if layer_count(&template.blocks) + ov.extra_layers.len() >= limits::MAX_LAYERS {
                return Err(inp(15));
            }
            check_text(layer)?;
            ov.extra_layers.push(ExtraLayer {
                block: block.clone(),
                layer: layer.clone(),
            });
        }
        EditOp::RemoveLayer { layer } => ov.extra_layers.retain(|e| &e.layer.id != layer),
        // その写真だけの層への他の操作は、層を1つのまとまりに見立てて当てる。
        other => {
            let mut hit = false;
            for e in ov.extra_layers.iter_mut() {
                let mut tmp = Block {
                    id: e.block.clone(),
                    name: String::new(),
                    anchor: Anchor::Center,
                    inset: (0.0, 0.0),
                    rotation: 0.0,
                    auto_place: false,
                    placement: Placement::Single,
                    tile: None,
                    layers: vec![e.layer.clone()],
                    scale: 1.0,
                };
                let mut t = Template {
                    schema: String::new(),
                    id: template.id,
                    name: String::new(),
                    version: 0,
                    created_at: String::new(),
                    updated_at: String::new(),
                    delivery_too: false,
                    blocks: vec![tmp.clone()],
                    assets: Vec::new(),
                };
                if apply_to_template(&mut t, other).is_ok() && t.blocks[0].layers.len() == 1 {
                    tmp = t.blocks.remove(0);
                    if tmp.layers[0] != e.layer {
                        e.layer = tmp.layers.remove(0);
                        hit = true;
                    }
                }
            }
            if !hit {
                return Err(inp(15));
            }
        }
    }
    Ok(())
}

/// 差し込みの値（第4章 3.1。段1設計 4）。
pub fn inserts_for(
    ctx: &InsertContext,
    photo: Option<&Photo>,
    date_format: DateFormat,
    account_url: Option<&str>,
    lang: Lang,
) -> Inserts {
    let mut ins = Inserts::default();
    ins.set("handle", Some(&ctx.handle));
    ins.set("coholder", ctx.coholder.as_ref().map(|p| p.handle.as_str()));
    let role_text = ctx.coholder_role.map(|r| {
        text::text(
            &format!("core.work.role.{}", r.key()),
            &BTreeMap::new(),
            lang,
        )
    });
    ins.set("coholder_role", role_text.as_deref());
    ins.set("grantor", ctx.grantor.as_ref().map(|p| p.handle.as_str()));
    let account = account_url.filter(|u| ctx.accounts.iter().any(|a| a == u));
    ins.set("account", account);
    let shot = photo
        .and_then(|p| p.taken_at.as_deref())
        .map(|d| format_date(d, date_format));
    ins.set("shot_date", shot.as_deref());
    ins.set(
        "export_date",
        Some(&format_date(&ctx.export_date, date_format)),
    );
    ins.set("work_id", Some(&ctx.work_id));
    ins.set("shoot", ctx.shoot.as_deref());
    ins.set("license", ctx.license_short.as_deref());
    ins
}

/// `YYYY-MM-DD`（先頭10文字）を書式に（第4章 3.1）。
pub fn format_date(iso: &str, f: DateFormat) -> String {
    let d = &iso[..iso.len().min(10)];
    let parts: Vec<u32> = d.split('-').filter_map(|p| p.parse().ok()).collect();
    if parts.len() != 3 {
        return d.to_string();
    }
    let (y, m, day) = (parts[0], parts[1], parts[2]);
    match f {
        DateFormat::Iso => format!("{y:04}-{m:02}-{day:02}"),
        DateFormat::Ja => format!("{y}年{m}月{day}日"),
        DateFormat::En => {
            const MON: [&str; 12] = [
                "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
            ];
            format!("{} {day}, {y}", MON[((m.max(1) - 1) % 12) as usize])
        }
    }
}

/// 作業の写しに手直しを当てた組み立ての形（段1設計 13）。素材は `assets_dir` から読む。
pub fn snapshot_for(
    template: &Template,
    photo: Option<&Photo>,
    assets_dir: &Path,
) -> TemplateSnapshot {
    let mut blocks: Vec<Block> = template.blocks.clone();
    if let Some(p) = photo {
        for b in blocks.iter_mut() {
            if let Some(o) = p.overrides.blocks.get(&b.id) {
                if let Some(a) = o.anchor {
                    b.anchor = a;
                }
                if let Some(i) = o.inset {
                    b.inset = i;
                }
                if let Some(s) = o.scale {
                    b.scale = s;
                }
                if let Some(r) = o.rotation {
                    b.rotation = r;
                }
            }
            for l in b.layers.iter_mut() {
                if let Some(o) = p.overrides.layers.get(&l.id) {
                    if let Some(v) = o.visible {
                        l.visible = v;
                    }
                    if let Some(c) = o.color {
                        match &mut l.kind {
                            LayerKind::Text { text: t } => t.style.color = c,
                            LayerKind::Image { image: i } => {
                                i.recolor = match c {
                                    ColorSpec::Auto => Recolor::Auto,
                                    ColorSpec::Fixed(c) => Recolor::Color(c),
                                }
                            }
                        }
                    }
                }
            }
            for e in &p.overrides.extra_layers {
                if e.block == b.id {
                    b.layers.insert(0, e.layer.clone());
                }
            }
        }
    }
    for b in blocks.iter_mut() {
        for l in b.layers.iter_mut() {
            if let LayerKind::Image { image: i } = &mut l.kind {
                i.image = load_asset(assets_dir, &i.asset);
            }
        }
    }
    TemplateSnapshot { blocks }
}

/// 素材（PNG・JPEG）を RGBA に。
pub fn load_asset(assets_dir: &Path, sha256_hex: &str) -> Option<Arc<RgbaImage>> {
    let img = core_image::Decoder::decode(&assets_dir.join(sha256_hex)).ok()?;
    Some(Arc::new(to_rgba(&img)))
}

pub fn to_rgba(img: &Image) -> RgbaImage {
    use core_image::Pixels;
    let eight = img.to_8bit();
    let n = (eight.width * eight.height) as usize;
    let mut rgba = Vec::with_capacity(n * 4);
    match &eight.pixels {
        Pixels::Rgba8(v) => rgba.extend_from_slice(v),
        Pixels::Rgb8(v) => {
            for px in v.chunks(3) {
                rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
        }
        _ => {
            let p = eight.to_pixels8();
            for px in p.rgb.chunks(3) {
                rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
        }
    }
    RgbaImage {
        width: eight.width,
        height: eight.height,
        rgba,
    }
}

fn status_from_issues(layout: &Layout) -> PhotoStatus {
    if layout.issues.is_empty() {
        PhotoStatus::Edited
    } else {
        PhotoStatus::NeedsFix
    }
}

/// 組み立て（背景は呼ぶ側の縮小の画素）。
pub fn layout_for(
    ctx: &RenderCtx<'_>,
    session: &Session,
    photo: Option<&Photo>,
    size: (u32, u32),
    background: Option<&Pixels8>,
    work_id: &str,
) -> Layout {
    let snapshot = snapshot_for(&session.template.template, photo, &ctx.assets_dir);
    let mut ictx = session.inserts.clone();
    ictx.work_id = work_id.to_string();
    // 層ごとの書式が違い得るため、差し込みは最初の文字の層の書式で（date_format・account_url は層ごと）。
    let (df, account) = first_text_layer(&snapshot);
    let inserts = inserts_for(&ictx, photo, df, account.as_deref(), ctx.lang);
    Layouter::layout(
        ctx.fonts,
        ctx.shaper,
        ctx.contrast,
        &snapshot,
        size,
        &inserts,
        background,
        ctx.lang,
    )
}

fn first_text_layer(s: &TemplateSnapshot) -> (DateFormat, Option<String>) {
    for b in &s.blocks {
        for l in &b.layers {
            if let LayerKind::Text { text: t } = &l.kind {
                return (t.date_format, t.account_url.clone());
            }
        }
    }
    (DateFormat::Iso, None)
}

impl Editor {
    /// B-145。履歴に1段を記録し、写真の状態を組み立ての結果で直す（第4章 12.2）。
    #[allow(clippy::too_many_arguments)]
    pub fn apply_edit(
        ctx: &RenderCtx<'_>,
        session: &mut Session,
        target: &Target,
        op: &EditOp,
        history: &History,
        htarget: &HistoryTarget,
        background: Option<&Pixels8>,
    ) -> Result<(), Event> {
        let before = serde_json::to_value(&*session).map_err(|_| inp(15))?;
        match target {
            Target::Template => {
                apply_to_template(&mut session.template.template, op)?;
                // 全写真に効く：状態を組み立てで直す（Unreadable は除く）。
                for i in 0..session.photos.len() {
                    if session.photos[i].status == PhotoStatus::Unreadable {
                        continue;
                    }
                    let size = (session.photos[i].width, session.photos[i].height);
                    let l = layout_for(
                        ctx,
                        session,
                        Some(&session.photos[i]),
                        size,
                        background,
                        SAMPLE_WORK_ID,
                    );
                    session.photos[i].status = status_from_issues(&l);
                }
            }
            Target::Photo(index) => {
                let template = session.template.template.clone();
                let p = session
                    .photos
                    .iter_mut()
                    .find(|p| p.index == *index)
                    .ok_or_else(|| inp(15))?;
                apply_to_photo(p, &template, op)?;
                let size = (p.width, p.height);
                let pc = p.clone();
                let l = layout_for(ctx, session, Some(&pc), size, background, SAMPLE_WORK_ID);
                let p = session
                    .photos
                    .iter_mut()
                    .find(|p| p.index == *index)
                    .unwrap();
                p.status = status_from_issues(&l);
            }
        }
        let after = serde_json::to_value(&*session).map_err(|_| inp(15))?;
        let label = text::text(op.label_key(), &BTreeMap::new(), ctx.lang);
        history.record(
            htarget,
            &before,
            &after,
            &label,
            op.coalesce_key().as_deref(),
        )
    }

    /// B-145：まとめての手直し（第4章 12.3）。1段。
    #[allow(clippy::too_many_arguments)]
    pub fn apply_bulk(
        ctx: &RenderCtx<'_>,
        session: &mut Session,
        photos: &[u32],
        op: &BulkOp,
        history: &History,
        htarget: &HistoryTarget,
        saliency: Option<&dyn SaliencyModel>,
        placer: Option<&dyn Placer>,
    ) -> Result<(), Event> {
        let before = serde_json::to_value(&*session).map_err(|_| inp(15))?;
        match op {
            BulkOp::AutoPlace => {
                let (Some(s), Some(p)) = (saliency, placer) else {
                    return Err(inp(15));
                };
                Self::auto_place(ctx, session, photos, s, p)?;
            }
            BulkOp::ClearOverrides => {
                for p in session
                    .photos
                    .iter_mut()
                    .filter(|p| photos.contains(&p.index))
                {
                    p.overrides = Overrides::default();
                    if p.status != PhotoStatus::Unreadable {
                        p.status = PhotoStatus::Auto;
                    }
                }
            }
            BulkOp::SetAnchor { block, anchor } => {
                let template = session.template.template.clone();
                for p in session
                    .photos
                    .iter_mut()
                    .filter(|p| photos.contains(&p.index))
                {
                    let inset = template
                        .blocks
                        .iter()
                        .find(|b| &b.id == block)
                        .map(|b| b.inset)
                        .unwrap_or((limits::DEFAULT_INSET, limits::DEFAULT_INSET));
                    apply_to_photo(
                        p,
                        &template,
                        &EditOp::SetBlockPosition {
                            block: block.clone(),
                            anchor: *anchor,
                            inset,
                        },
                    )?;
                    p.status = PhotoStatus::Edited;
                }
            }
            BulkOp::SetLayerVisible { layer, visible } => {
                let template = session.template.template.clone();
                for p in session
                    .photos
                    .iter_mut()
                    .filter(|p| photos.contains(&p.index))
                {
                    apply_to_photo(
                        p,
                        &template,
                        &EditOp::SetLayerVisible {
                            layer: layer.clone(),
                            visible: *visible,
                        },
                    )?;
                    p.status = PhotoStatus::Edited;
                }
            }
            BulkOp::SetLayerColor { layer, color } => {
                let template = session.template.template.clone();
                for p in session
                    .photos
                    .iter_mut()
                    .filter(|p| photos.contains(&p.index))
                {
                    apply_to_photo(
                        p,
                        &template,
                        &EditOp::SetLayerColor {
                            layer: layer.clone(),
                            color: *color,
                        },
                    )?;
                    p.status = PhotoStatus::Edited;
                }
            }
        }
        let after = serde_json::to_value(&*session).map_err(|_| inp(15))?;
        history.record(
            htarget,
            &before,
            &after,
            &text::text("core.work.step.bulk", &BTreeMap::new(), ctx.lang),
            None,
        )
    }

    /// B-143：自動配置（第4章 7.2）。手直しの位置は消える（12.3）。
    pub fn auto_place(
        ctx: &RenderCtx<'_>,
        session: &mut Session,
        photos: &[u32],
        saliency: &dyn SaliencyModel,
        placer: &dyn Placer,
    ) -> Result<(), Event> {
        for i in 0..session.photos.len() {
            if !photos.contains(&session.photos[i].index)
                || session.photos[i].status == PhotoStatus::Unreadable
            {
                continue;
            }
            let path = PathBuf::from(&session.photos[i].path);
            let image = match core_image::Decoder::decode(&path) {
                Ok(im) => im,
                Err(_) => {
                    session.photos[i].status = PhotoStatus::Unreadable;
                    continue;
                }
            };
            let map = saliency.saliency(&image)?;
            let size = (image.width, image.height);
            // 位置の手直しを消してから組み立て、まとまりの枠の大きさを得る。
            session.photos[i].overrides.blocks.clear();
            let pc = session.photos[i].clone();
            let bg = image.to_pixels8();
            let layout = layout_for(ctx, session, Some(&pc), size, Some(&bg), SAMPLE_WORK_ID);
            let template = &session.template.template;
            let targets: Vec<(usize, (f32, f32, bool, Anchor))> = layout
                .blocks
                .iter()
                .filter(|pb| {
                    let b = &template.blocks[pb.block];
                    b.auto_place && b.placement == Placement::Single
                })
                .map(|pb| {
                    let b = &template.blocks[pb.block];
                    let vertical = b.layers.iter().any(|l| matches!(&l.kind, LayerKind::Text { text: t } if t.style.direction == Direction::Vertical));
                    (pb.block, (pb.bounds_px.w, pb.bounds_px.h, vertical, b.anchor))
                })
                .collect();
            let chosen = placer.place(&targets.iter().map(|t| t.1).collect::<Vec<_>>(), &map, size);
            let p = &mut session.photos[i];
            for ((bi, _), c) in targets.iter().zip(chosen.iter()) {
                let id = template.blocks[*bi].id.clone();
                let o = p.overrides.blocks.entry(id).or_default();
                o.anchor = Some(c.anchor);
                // 辺の 1/4・3/4 は余白で表す（基準点は Left/Right のまま、縦の余白に dy を足す）。
                let short = size.0.min(size.1) as f32;
                let r = candidate_rect(c, (0.0, 0.0), size);
                let _ = r;
                let dy = c.dy_ratio * size.1 as f32 / short;
                o.inset = Some((c.inset.0, c.inset.1 + dy));
            }
            p.status = if layout.issues.is_empty() {
                PhotoStatus::Auto
            } else {
                PhotoStatus::NeedsFix
            };
        }
        Ok(())
    }

    /// B-144：プレビュー（第4章 9.4）。`cache_dir` は縮小の画像の置き場、`display_icc` は Linux の画面の ICC。
    #[allow(clippy::too_many_arguments)]
    pub fn preview(
        ctx: &RenderCtx<'_>,
        session: &Session,
        photo: &Photo,
        viewport: &Viewport,
        cache_dir: &Path,
        display_icc: Option<&[u8]>,
    ) -> Result<PreviewFrame, Event> {
        let path = PathBuf::from(&photo.path);
        let preview = Thumbs::preview_jpeg(
            &path,
            core_image::thumbs::PREVIEW_LONG_SIDE,
            cache_dir,
            display_icc,
        )
        .ok();
        let size = (photo.width, photo.height);
        let image = core_image::Decoder::decode(&path)?;
        let bg = image.to_pixels8();
        let layout = layout_for(ctx, session, Some(photo), size, Some(&bg), SAMPLE_WORK_ID);
        let scale = viewport.scale.max(0.01);
        let mut blocks = Vec::new();
        for (i, pb) in layout.blocks.iter().enumerate() {
            let r = Renderer::render_block(ctx.fonts, &layout, i)?;
            let rect = Rect {
                x: (r.pos.0 as f32 - viewport.origin.0 as f32) * scale,
                y: (r.pos.1 as f32 - viewport.origin.1 as f32) * scale,
                w: r.image.width as f32 * scale,
                h: r.image.height as f32 * scale,
            };
            blocks.push((pb.id.clone(), r.image, rect));
        }
        let region = if scale > 1.0 || preview.is_none() {
            Some(crop_rgba(&to_rgba(&image), viewport))
        } else {
            None
        };
        let issues = layout
            .issues
            .iter()
            .map(|(b, _, i)| {
                (
                    layout
                        .blocks
                        .get(*b)
                        .map(|x| x.id.clone())
                        .unwrap_or_default(),
                    i.clone(),
                )
            })
            .collect();
        Ok(PreviewFrame {
            photo_preview: preview,
            region,
            blocks,
            issues,
        })
    }
}

fn crop_rgba(img: &RgbaImage, v: &Viewport) -> RgbaImage {
    let w = ((v.width as f32 / v.scale.max(0.01)) as u32)
        .min(img.width.saturating_sub(v.origin.0))
        .max(1);
    let h = ((v.height as f32 / v.scale.max(0.01)) as u32)
        .min(img.height.saturating_sub(v.origin.1))
        .max(1);
    let mut out = RgbaImage::new(w, h);
    for y in 0..h {
        let src = (((v.origin.1 + y) * img.width + v.origin.0) * 4) as usize;
        let dst = (y * w * 4) as usize;
        out.rgba[dst..dst + (w * 4) as usize]
            .copy_from_slice(&img.rgba[src..src + (w * 4) as usize]);
    }
    out
}

/// 画像の層の素材の参照（`ImageLayer`）。
pub fn image_layer(asset: &str, width: f32) -> ImageLayer {
    ImageLayer {
        asset: asset.to_string(),
        width,
        recolor: Recolor::None,
        image: None,
    }
}
