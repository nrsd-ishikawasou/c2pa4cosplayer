// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-143〜B-145：編集・一括の手直し・自動配置・プレビュー（第4章 4.2、4.3、7.2、9.4、12.3。段1設計 4・9〜11）。

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_common::error::Event;
use core_common::progress::{Cancel, Progress};
use core_common::qr::Pixels8;
use core_common::text::{self, Lang};
use core_image::thumbs::Thumbs;
use core_image::Image;
use core_render::contrast::ContrastRule;
use core_render::layout::{Issue as LayoutIssue, Layout, Layouter, Rect};
use core_render::render::Renderer;
use core_render::shape::Shaper;
use core_render::snapshot::{Block, Inserts, Layer, LayerKind, RgbaImage, TemplateSnapshot};
use core_render::style::{
    Anchor, ColorSpec, DateFormat, Direction, Placement, Recolor, TextStyle, Tiling,
};
use core_render::Fonts;

use crate::history::{History, HistoryTarget, StepLabel, StepScope};
use crate::model::*;
use crate::saliency::{Placer, SaliencyModel};
use crate::sessions::Sessions;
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
        /// 呼ぶ側が見ている写真の大きさ。有れば、移した後も写真の上の位置を保つ（第4章 4.2。段1設計 決め28）。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keep_on: Option<(u32, u32)>,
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

/// 値の範囲（第4章 7.4 の敷き詰め、15.1 の割合は0〜1、回転は −180〜180。段1設計 決め25）。外は INP-023。
/// 履歴の畳みの鍵（第4章 10.2。段1設計 決め42、段2設計 項21・WA4）。1つなら操作の鍵。組は動かす
/// （`SetBlockPosition`）だけの組なら `move:` と並べたまとまりの id。揃え・書式を貼る組は1回で1段（鍵を持たない）。
/// 範囲の接頭辞は呼ぶ側が付ける。
pub fn batch_coalesce_key(ops: &[EditOp]) -> Option<String> {
    match ops {
        [] => None,
        [one] => one.coalesce_key(),
        many => {
            let mut ids = Vec::with_capacity(many.len());
            for op in many {
                match op {
                    EditOp::SetBlockPosition { block, .. } => ids.push(block.as_str()),
                    _ => return None,
                }
            }
            ids.sort_unstable();
            Some(format!("move:{}", ids.join(",")))
        }
    }
}

/// 文字の層が持ち込みのフォントを SHA-256 で指していれば、`assets` に種類フォントの行を足す（第4章 6.4・15.1。
/// 段1設計 決め44、段2設計 項23）。指さなくなった行は保存で除く（`Templates::save`）。
fn note_fonts(assets: &mut Vec<AssetRef>, layer: &Layer) {
    if let LayerKind::Text { text } = &layer.kind {
        for f in &text.style.fonts {
            if let Some(s) = &f.sha256 {
                if !assets.iter().any(|a| &a.sha256 == s) {
                    assets.push(AssetRef {
                        sha256: s.clone(),
                        kind: AssetKind::Font,
                        name: Some(f.name.clone()),
                    });
                }
            }
        }
    }
}

/// 層の id がテンプレートのどこかの層にあるか（段1設計 決め41）。
fn layer_taken(blocks: &[Block], id: &str) -> bool {
    blocks.iter().any(|b| b.layers.iter().any(|l| l.id == id))
}

fn in_range(v: f32, lo: f32, hi: f32) -> bool {
    v.is_finite() && v >= lo && v <= hi
}

fn check_tiling(t: &Tiling) -> Result<(), Event> {
    let ok = in_range(t.angle, -45.0, 45.0)
        && in_range(t.spacing.0, 0.1, 0.6)
        && in_range(t.spacing.1, 0.1, 0.6)
        && in_range(t.opacity, 0.1, 1.0);
    if ok {
        Ok(())
    } else {
        Err(inp(23))
    }
}

fn check_layer(l: &Layer) -> Result<(), Event> {
    let mut ok = in_range(l.opacity, 0.0, 1.0) && in_range(l.rotation, -180.0, 180.0);
    if let LayerKind::Image { image } = &l.kind {
        ok &= image.width.is_finite() && image.width > 0.0 && image.width <= 1.0;
    }
    if ok {
        Ok(())
    } else {
        Err(inp(23))
    }
}

fn check_block(b: &Block) -> Result<(), Event> {
    let ok = in_range(b.inset.0, 0.0, 1.0)
        && in_range(b.inset.1, 0.0, 1.0)
        && in_range(b.rotation, -180.0, 180.0)
        && b.scale.is_finite()
        && b.scale > 0.0;
    if !ok {
        return Err(inp(23));
    }
    if let Some(t) = &b.tile {
        check_tiling(t)?;
    }
    b.layers.iter().try_for_each(check_layer)
}

impl EditOp {
    /// 値の範囲の確かめ（段1設計 決め25）。
    pub(crate) fn check_ranges(&self) -> Result<(), Event> {
        let ok = match self {
            EditOp::SetBlockPosition { inset, .. } => {
                in_range(inset.0, 0.0, 1.0) && in_range(inset.1, 0.0, 1.0)
            }
            EditOp::SetBlockScale { scale, .. } => scale.is_finite() && *scale > 0.0,
            EditOp::SetBlockRotation { rotation, .. }
            | EditOp::SetLayerRotation { rotation, .. } => in_range(*rotation, -180.0, 180.0),
            EditOp::SetLayerOpacity { opacity, .. } => in_range(*opacity, 0.0, 1.0),
            EditOp::SetImageLayer { width, .. } => {
                width.is_finite() && *width > 0.0 && *width <= 1.0
            }
            EditOp::SetPlacement { tile: Some(t), .. } => return check_tiling(t),
            EditOp::AddBlock { block } => return check_block(block),
            EditOp::AddLayer { layer, .. } => return check_layer(layer),
            _ => true,
        };
        if ok {
            Ok(())
        } else {
            Err(inp(23))
        }
    }

    /// 畳む鍵（第4章 10.2）。
    pub fn coalesce_key(&self) -> Option<String> {
        match self {
            EditOp::SetBlockPosition { block, .. } => Some(format!("move:{block}")),
            EditOp::SetBlockScale { block, .. } => Some(format!("scale:{block}")),
            EditOp::SetBlockRotation { block, .. } => Some(format!("rotate:{block}")),
            EditOp::SetText { layer, .. } => Some(format!("text:{layer}")),
            EditOp::SetStyle { layer, .. } => Some(format!("style:{layer}")),
            EditOp::SetLayerOffset { layer, .. } => Some(format!("offset:{layer}")),
            // 数の欄で入れる設定も、続けた入力を1段に（第4章 10.2。段1設計 決め61）
            EditOp::SetPlacement { block, .. } => Some(format!("placement:{block}")),
            EditOp::SetLayerOpacity { layer, .. } => Some(format!("opacity:{layer}")),
            EditOp::SetImageLayer { layer, .. } => Some(format!("image:{layer}")),
            _ => None,
        }
    }
    pub(crate) fn label_key(&self) -> &'static str {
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

    /// 操作を当てる層の識別子（段2設計 Y4・Y5、段1設計 決め38）。加える層は、加える層の識別子。
    pub(crate) fn layer_id(&self) -> Option<&str> {
        match self {
            EditOp::AddLayer { layer, .. } => Some(&layer.id),
            EditOp::DuplicateLayer { layer }
            | EditOp::RemoveLayer { layer }
            | EditOp::RenameLayer { layer, .. }
            | EditOp::SetLayerVisible { layer, .. }
            | EditOp::SetLayerLocked { layer, .. }
            | EditOp::SetLayerOpacity { layer, .. }
            | EditOp::SetLayerOffset { layer, .. }
            | EditOp::SetLayerRotation { layer, .. }
            | EditOp::MoveLayerToBlock { layer, .. }
            | EditOp::SetText { layer, .. }
            | EditOp::SetStyle { layer, .. }
            | EditOp::SetImageLayer { layer, .. }
            | EditOp::SetLayerColor { layer, .. } => Some(layer),
            _ => None,
        }
    }

    /// 操作を当てるまとまりの識別子（層の操作は無し）。加えるまとまりは、加えるまとまりの識別子。
    pub(crate) fn block_id(&self) -> Option<&str> {
        match self {
            EditOp::AddBlock { block } => Some(&block.id),
            EditOp::SetBlockPosition { block, .. }
            | EditOp::SetBlockScale { block, .. }
            | EditOp::SetBlockRotation { block, .. }
            | EditOp::RemoveBlock { block }
            | EditOp::RenameBlock { block, .. }
            | EditOp::SetAutoPlace { block, .. }
            | EditOp::SetPlacement { block, .. }
            | EditOp::ReorderLayer { block, .. } => Some(block),
            _ => None,
        }
    }
}

/// 段の説明（第4章 10.3。段1設計 決め38）。名前は当てる前のテンプレート・写真から引く（消す・名前を変える操作の
/// ため）。名前が空なら識別子。
pub fn step_label(op: &EditOp, t: &Template, photo: Option<&Photo>, scope: StepScope) -> StepLabel {
    let pick = |id: &str, name: &str| {
        if name.trim().is_empty() {
            id.to_string()
        } else {
            name.to_string()
        }
    };
    let name = match op {
        EditOp::AddBlock { block } => Some(pick(&block.id, &block.name)),
        // 当てる時と同じ名（名の空の文字の層は中身の最初の10文字。決め60・66）
        EditOp::AddLayer { layer, .. } => Some(pick(&layer.id, &named(layer).name)),
        _ => match (op.layer_id(), op.block_id()) {
            (Some(id), _) => Some(
                t.blocks
                    .iter()
                    .flat_map(|b| b.layers.iter())
                    .chain(
                        photo
                            .into_iter()
                            .flat_map(|p| p.overrides.extra_layers.iter().map(|e| &e.layer)),
                    )
                    .find(|l| l.id == id)
                    .map(|l| pick(&l.id, &l.name))
                    .unwrap_or_else(|| id.to_string()),
            ),
            (None, Some(id)) => Some(
                t.blocks
                    .iter()
                    .find(|b| b.id == id)
                    .map(|b| pick(&b.id, &b.name))
                    .unwrap_or_else(|| id.to_string()),
            ),
            (None, None) => None,
        },
    };
    StepLabel {
        key: op.label_key().to_string(),
        args: name
            .map(|n| BTreeMap::from([("name".to_string(), n)]))
            .unwrap_or_default(),
        scope,
    }
}

/// 写真1枚の段の「どの写真に」（ファイルの名前。拡張子なし）。
pub(crate) fn photo_scope(p: &Photo) -> StepScope {
    StepScope::Photo {
        name: Path::new(&p.path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_string(),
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

/// 自動配置の結果（段1設計 決め29）：置き終えた写真の番号と、取り消されたか。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutoPlaced {
    pub placed: Vec<u32>,
    pub cancelled: bool,
}

/// 自動配置のために写真1枚から求めた物（作業に触れずに求める。段1設計 決め50）。
pub struct Prepared {
    pub size: (u32, u32),
    pub map: crate::saliency::ProbMap,
    /// 文字の色の「自動」の背景（第4章 3.2）。
    pub background: Pixels8,
}

/// 求められなかった訳：写真が読めない（状態を「読めない」に）か、顕著性のモデルの誤り（写真は置く前のまま）。
#[derive(Debug)]
pub enum PrepareFailure {
    Unreadable,
    Model(Event),
}

#[derive(Clone, Debug, PartialEq)]
pub struct PreviewFrame {
    pub photo_preview: Option<PathBuf>,
    /// 原本の写真の幅と高さ。画面は倍率を原本の画素で数える（第4章 9.3 の表の「等倍」。段1設計 決め58）。
    pub photo_px: (u32, u32),
    /// 縮小の画像の倍率を超えた時の、見えている範囲の原寸の切り出し（倍率1未満は画面の画素へ縮める。決め58）。
    pub region: Option<RgbaImage>,
    /// まとまりごとの透過の画像と枠（表示の座標。回した後の外接の矩形に余白を足した物。絵を置く所）。
    pub blocks: Vec<(String, RgbaImage, Rect)>,
    /// まとまりごとの回す前・余白を除いた枠と角度、層の矩形（当たり・寄せ・揃え。段1設計 決め43）。
    pub frames: Vec<BlockFrame>,
    pub issues: BlockIssues,
}

/// 配置の問題の並び（まとまりの名と core-render の問題）。プレビューと格子の縮小の画像が返す（段1設計 決め62）。
pub type BlockIssues = Vec<(String, LayoutIssue)>;

/// まとまりの枠（回す前・余白を除く。プレビューの画素）と角度、層ごとの矩形（段2設計 項22）。
#[derive(Clone, Debug, PartialEq)]
pub struct BlockFrame {
    pub id: String,
    pub frame: Rect,
    pub rotation: f32,
    pub layers: Vec<LayerFrame>,
}

/// 層の矩形（まとまりの枠の左上から、プレビューの画素）と層の角度。敷き詰めのまとまりは返さない（写しが並ぶ）。
#[derive(Clone, Debug, PartialEq)]
pub struct LayerFrame {
    pub id: String,
    pub rect: Rect,
    pub rotation: f32,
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

/// 文字の層の名の既定：中身の最初の10文字（改行は空白に。第4章 4.2 の表の「名前」。段1設計 決め60）。
pub(crate) fn auto_layer_name(content: &str) -> String {
    content
        .chars()
        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
        .take(10)
        .collect()
}

/// 足す層の写し。名の空の文字の層には既定の名を付ける（段1設計 決め60）。
fn named(layer: &Layer) -> Layer {
    let mut l = layer.clone();
    if l.name.is_empty() {
        if let LayerKind::Text { text } = &l.kind {
            l.name = auto_layer_name(&text.content);
        }
    }
    l
}

/// テンプレート（写し）への操作（第4章 4.2、4.3）。
pub fn apply_to_template(t: &mut Template, op: &EditOp) -> Result<(), Event> {
    op.check_ranges()?;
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
            // 既にある id と重なるまとまり・層は足さない（段1設計 決め41。足すまとまりの中の重なりも）
            if blocks.iter().any(|b| b.id == block.id) {
                return Err(inp(15));
            }
            let mut seen = std::collections::HashSet::new();
            for l in &block.layers {
                if layer_taken(blocks, &l.id) || !seen.insert(l.id.as_str()) {
                    return Err(inp(15));
                }
            }
            blocks.push(block.clone());
            for l in &block.layers {
                note_fonts(&mut t.assets, l);
            }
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
            if layer_count(blocks) >= limits::MAX_LAYERS || layer_taken(blocks, &layer.id) {
                return Err(inp(15));
            }
            check_text(layer)?;
            block_mut(blocks, block)?.layers.insert(0, named(layer));
            note_fonts(&mut t.assets, layer);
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
        EditOp::MoveLayerToBlock { layer, block, .. } => {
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
                LayerKind::Text { text: t } => {
                    // 名を付け替えていない層（名が前の中身の最初の10文字）は、名も新しい中身に付いて変わる（段1設計 決め60）
                    if l.name == auto_layer_name(&t.content) {
                        l.name = auto_layer_name(content);
                    }
                    t.content = content.clone();
                }
                _ => return Err(inp(15)),
            }
        }
        EditOp::SetStyle { layer, style } => {
            let (_, l) = find_layer_mut(blocks, layer).ok_or_else(|| inp(15))?;
            match &mut l.kind {
                LayerKind::Text { text } => text.style = style.clone(),
                _ => return Err(inp(15)),
            }
            note_fonts(&mut t.assets, l);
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
pub(crate) fn apply_to_photo(
    photo: &mut Photo,
    template: &Template,
    op: &EditOp,
) -> Result<(), Event> {
    op.check_ranges()?;
    let ov = &mut photo.overrides;
    let is_extra = |id: &str| ov.extra_layers.iter().any(|e| e.layer.id == id);
    // 宛先の無い手直しは書かない（INP-015。段2設計 Y5）
    let block_known = |id: &str| -> Result<(), Event> {
        if template.blocks.iter().any(|b| b.id == id) {
            Ok(())
        } else {
            Err(inp(15))
        }
    };
    let layer_known = |id: &str| -> Result<(), Event> {
        if template
            .blocks
            .iter()
            .any(|b| b.layers.iter().any(|l| l.id == id))
        {
            Ok(())
        } else {
            Err(inp(15))
        }
    };
    match op {
        EditOp::SetBlockPosition {
            block,
            anchor,
            inset,
        } => {
            block_known(block)?;
            let b = ov.blocks.entry(block.clone()).or_default();
            b.anchor = Some(*anchor);
            b.inset = Some(*inset);
        }
        EditOp::SetBlockScale { block, scale } => {
            block_known(block)?;
            ov.blocks.entry(block.clone()).or_default().scale = Some(scale.max(0.01))
        }
        EditOp::SetBlockRotation { block, rotation } => {
            block_known(block)?;
            ov.blocks.entry(block.clone()).or_default().rotation = Some(*rotation)
        }
        EditOp::SetLayerVisible { layer, visible } if !is_extra(layer) => {
            layer_known(layer)?;
            ov.layers.entry(layer.clone()).or_default().visible = Some(*visible)
        }
        EditOp::SetLayerColor { layer, color } if !is_extra(layer) => {
            layer_known(layer)?;
            ov.layers.entry(layer.clone()).or_default().color = Some(*color)
        }
        EditOp::AddLayer { block, layer } => {
            if !template.blocks.iter().any(|b| &b.id == block) {
                return Err(inp(15));
            }
            if layer_count(&template.blocks) + ov.extra_layers.len() >= limits::MAX_LAYERS {
                return Err(inp(15));
            }
            // テンプレートの層とその写真だけの層の id と重なれば足さない（段1設計 決め41）
            if layer_taken(&template.blocks, &layer.id)
                || ov.extra_layers.iter().any(|e| e.layer.id == layer.id)
            {
                return Err(inp(15));
            }
            check_text(layer)?;
            ov.extra_layers.push(ExtraLayer {
                block: block.clone(),
                layer: named(layer),
            });
        }
        EditOp::RemoveLayer { layer } => {
            if !is_extra(layer) {
                return Err(inp(15));
            }
            ov.extra_layers.retain(|e| &e.layer.id != layer)
        }
        // その写真だけの層への他の操作は、層を1つのまとまりに見立てて当てる。当たりは操作の層の識別子で決め、
        // 値が変わらなくても通す（段2設計 Y4）。テンプレートの層への写真ごとの操作は表示と色だけ（上）。
        other => {
            let id = other.layer_id().ok_or_else(|| inp(15))?;
            let e = ov
                .extra_layers
                .iter_mut()
                .find(|e| e.layer.id == id)
                .ok_or_else(|| inp(15))?;
            let mut t = Template {
                schema: String::new(),
                id: template.id,
                name: String::new(),
                version: 0,
                created_at: String::new(),
                updated_at: String::new(),
                delivery_too: false,
                blocks: vec![Block {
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
                }],
                assets: Vec::new(),
            };
            apply_to_template(&mut t, other)?;
            match t.blocks.as_mut_slice() {
                [b] if b.layers.len() == 1 => e.layer = b.layers.remove(0),
                _ => return Err(inp(15)),
            }
        }
    }
    Ok(())
}

/// 差し込みの値（第4章 3.1。段1設計 4）。空白だけの値は「値がない」（その行を描かない。段1設計 決め36）。
pub(crate) fn inserts_for(
    ctx: &InsertContext,
    photo: Option<&Photo>,
    date_format: DateFormat,
    account_url: Option<&str>,
    lang: Lang,
) -> Inserts {
    fn present(v: Option<&str>) -> Option<&str> {
        v.filter(|s| !s.trim().is_empty())
    }
    let mut ins = Inserts::default();
    ins.set("handle", Some(&ctx.handle));
    ins.set(
        "coholder",
        present(ctx.coholder.as_ref().map(|p| p.handle.as_str())),
    );
    // 役割の名は画面と共通の鍵 `role.<名>`（`core.work.role.` の鍵は文言のファイルに無く、鍵の字が描かれていた。
    // 段1設計 決め54）
    let role_text = ctx
        .coholder_role
        .map(|r| text::text(&format!("role.{}", r.key()), &BTreeMap::new(), lang));
    ins.set("coholder_role", present(role_text.as_deref()));
    ins.set(
        "grantor",
        present(ctx.grantor.as_ref().map(|p| p.handle.as_str())),
    );
    let account = account_url.filter(|u| ctx.accounts.iter().any(|a| a == u));
    ins.set("account", present(account));
    let shot = photo
        .and_then(|p| p.taken_at.as_deref())
        .map(|d| format_date(d, date_format));
    ins.set("shot_date", present(shot.as_deref()));
    ins.set(
        "export_date",
        Some(&format_date(&ctx.export_date, date_format)),
    );
    ins.set("work_id", Some(&ctx.work_id));
    ins.set("shoot", present(ctx.shoot.as_deref()));
    ins.set("license", present(ctx.license_short.as_deref()));
    ins
}

/// 差し込みの名（第4章 3.1 の表の順。段2設計 項24・WA7）。画面の差し込みの一覧に使う。
pub const INSERT_NAMES: &[&str] = &[
    "handle",
    "coholder",
    "coholder_role",
    "grantor",
    "account",
    "shot_date",
    "export_date",
    "work_id",
    "shoot",
    "license",
];

/// 差し込みの名と今の値（`INSERT_NAMES` の順。段1設計 決め45）。値の無い名は `None`（その行は描かれない）。
pub fn insert_values(
    ctx: &InsertContext,
    photo: Option<&Photo>,
    date_format: DateFormat,
    account_url: Option<&str>,
    lang: Lang,
) -> Vec<(String, Option<String>)> {
    let ins = inserts_for(ctx, photo, date_format, account_url, lang);
    INSERT_NAMES
        .iter()
        .map(|n| (n.to_string(), ins.values.get(*n).cloned().flatten()))
        .collect()
}

/// `YYYY-MM-DD`（先頭10文字）を書式に（第4章 3.1）。
pub(crate) fn format_date(iso: &str, f: DateFormat) -> String {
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

/// 作業の写しに手直しを当てた組み立ての形（段1設計 13）。素材は `assets_dir` から読む。当て方は `document` の1か所。
pub(crate) fn snapshot_for(
    template: &Template,
    photo: Option<&Photo>,
    assets_dir: &Path,
) -> TemplateSnapshot {
    let (mut blocks, _) = document(template, photo);
    for b in blocks.iter_mut() {
        for l in b.layers.iter_mut() {
            if let LayerKind::Image { image: i } = &mut l.kind {
                i.image = load_asset(assets_dir, &i.asset);
            }
        }
    }
    TemplateSnapshot { blocks }
}

/// 写真の手直しを当てたまとまりの並びと、その写真だけの層の id（素材は読まない。画面へ返す文書。段1設計 決め45、
/// 段2設計 項24）。その写真だけの層は、そのまとまりの先頭に入る（描く順と同じ）。
pub fn document(template: &Template, photo: Option<&Photo>) -> (Vec<Block>, Vec<String>) {
    let mut blocks: Vec<Block> = template.blocks.clone();
    let mut only = Vec::new();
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
        only = p
            .overrides
            .extra_layers
            .iter()
            .map(|e| e.layer.id.clone())
            .collect();
    }
    (blocks, only)
}

/// 素材（PNG・JPEG）を RGBA に。
pub(crate) fn load_asset(assets_dir: &Path, sha256_hex: &str) -> Option<Arc<RgbaImage>> {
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

/// 手直しの後の状態（第4章 12.2。段2設計 Y7）：「読めない」は差し替えでだけ変わる。7.3・3.4 の確かめに当たれば
/// 「要手直し」、当たらなければ `fixed`（手直しは「手直し済み」、手直しを消した写真は「自動」）。
fn status_after_fix(p: &Photo, layout: &Layout, fixed: PhotoStatus) -> PhotoStatus {
    if p.status == PhotoStatus::Unreadable {
        PhotoStatus::Unreadable
    } else if p.status == PhotoStatus::Pending && fixed == PhotoStatus::Auto {
        // 置く前の写真は手直しを消しても置く前のまま（置く時に確かめる。段1設計 決め50 の CB5）
        PhotoStatus::Pending
    } else if !layout.issues.is_empty() {
        PhotoStatus::NeedsFix
    } else {
        fixed
    }
}

/// 選んだ写真の手直しの後の状態を組み立てて直す（背景は無し。写真ごとの背景の確かめは `recheck`）。
fn restatus(ctx: &RenderCtx<'_>, session: &mut Session, photos: &[u32], fixed: PhotoStatus) {
    for i in 0..session.photos.len() {
        if !photos.contains(&session.photos[i].index) {
            continue;
        }
        let size = (session.photos[i].width, session.photos[i].height);
        let pc = session.photos[i].clone();
        let l = layout_for(ctx, session, Some(&pc), size, None, SAMPLE_WORK_ID);
        session.photos[i].status = status_after_fix(&pc, &l, fixed);
    }
}

/// 組み立て（背景は呼ぶ側の縮小の画素）。
pub(crate) fn layout_for(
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

/// テンプレートへの操作（層を別のまとまりへ移す時に `keep_on` が有れば写真の上の位置を保つ。段1設計 決め28）。
/// テンプレートを直す状態（作業の外）の呼び手もこれを使う。`inserts` は見本の差し込み。
pub fn apply_to_template_kept(
    ctx: &RenderCtx<'_>,
    t: &mut Template,
    op: &EditOp,
    inserts: &InsertContext,
) -> Result<(), Event> {
    match op {
        EditOp::MoveLayerToBlock {
            layer,
            block,
            keep_on: Some(size),
        } => move_layer_keeping_position(ctx, t, inserts, *size, layer, block),
        _ => apply_to_template(t, op),
    }
}

/// 写真の上の層の中心（まとまりの縮みと回転を当てる。core-render の描画と同じく、まとまりは枠の中心で回る）。
pub(crate) fn layer_center(l: &Layout, block_id: &str, layer_id: &str) -> Option<(f32, f32)> {
    let b = l.blocks.iter().find(|b| b.id == block_id)?;
    let pl = b.layers.iter().find(|x| x.id == layer_id)?;
    let r = b.bounds_px;
    let lx = (pl.rect.x + pl.rect.w / 2.0) * b.scale;
    let ly = (pl.rect.y + pl.rect.h / 2.0) * b.scale;
    let (dx, dy) = (lx - r.w / 2.0, ly - r.h / 2.0);
    let (s, c) = b.rotation.to_radians().sin_cos();
    Some((
        r.x + r.w / 2.0 + dx * c - dy * s,
        r.y + r.h / 2.0 + dx * s + dy * c,
    ))
}

/// テンプレートの組み立て（写真ごとの手直しなし、見本の差し込み、背景なし）。
pub(crate) fn layout_template(
    ctx: &RenderCtx<'_>,
    t: &Template,
    inserts: &InsertContext,
    size: (u32, u32),
) -> Layout {
    let snapshot = snapshot_for(t, None, &ctx.assets_dir);
    let (df, account) = first_text_layer(&snapshot);
    let ins = inserts_for(inserts, None, df, account.as_deref(), ctx.lang);
    Layouter::layout(
        ctx.fonts,
        ctx.shaper,
        ctx.contrast,
        &snapshot,
        size,
        &ins,
        None,
        ctx.lang,
    )
}

/// 層を別のまとまりへ移しても、写真 `size` の上の層の中心を保つ（第4章 4.2。段1設計 決め28）。先のまとまりの中の
/// 層の位置を直し（その回転と縮みに戻して動かす）、層が先のまとまりの端を決めていて位置では届かない時は、残りを
/// 先のまとまりの余白で埋める（基準点の向きの軸だけ。余白は 0〜1）。
pub(crate) fn move_layer_keeping_position(
    ctx: &RenderCtx<'_>,
    t: &mut Template,
    inserts: &InsertContext,
    size: (u32, u32),
    layer: &str,
    to_block: &str,
) -> Result<(), Event> {
    let from = t
        .blocks
        .iter()
        .find(|b| b.layers.iter().any(|l| l.id == layer))
        .map(|b| b.id.clone())
        .ok_or_else(|| inp(15))?;
    let short = size.0.min(size.1) as f32;
    let pre = layout_template(ctx, t, inserts, size);
    let want = layer_center(&pre, &from, layer);
    // 最初の一手：先のまとまりの今の枠（内の原点）の中で、層の中心が同じ所に来る位置（他の層は動かない）
    let first = want.and_then(|w| {
        let pl = pre
            .blocks
            .iter()
            .find(|b| b.id == from)?
            .layers
            .iter()
            .find(|x| x.id == layer)?;
        let (lw, lh) = (pl.rect.w, pl.rect.h);
        let b = pre.blocks.iter().find(|b| b.id == to_block)?;
        // 先のまとまりの内の原点：層 k の `offset·短辺 − rect` が枠の左上の内の位置
        let tb = t.blocks.iter().find(|x| x.id == to_block)?;
        let (bx, by) = b
            .layers
            .first()
            .and_then(|k| {
                let tl = tb.layers.iter().find(|x| x.id == k.id)?;
                Some((
                    tl.offset.0 * short - k.rect.x,
                    tl.offset.1 * short - k.rect.y,
                ))
            })
            .unwrap_or((0.0, 0.0));
        let r = b.bounds_px;
        let (dx, dy) = (w.0 - (r.x + r.w / 2.0), w.1 - (r.y + r.h / 2.0));
        let (s, c) = (-b.rotation.to_radians()).sin_cos();
        let (lx, ly) = (dx * c - dy * s + r.w / 2.0, dx * s + dy * c + r.h / 2.0);
        let (cx, cy) = (lx / b.scale + bx, ly / b.scale + by);
        Some(((cx - lw / 2.0) / short, (cy - lh / 2.0) / short))
    });
    apply_to_template(
        t,
        &EditOp::MoveLayerToBlock {
            layer: layer.to_string(),
            block: to_block.to_string(),
            keep_on: None,
        },
    )?;
    let Some(want) = want else {
        return Ok(()); // 隠した層は見た目の位置が無い
    };
    if let Some(off) = first {
        if let Some(l) = t
            .blocks
            .iter_mut()
            .find(|b| b.id == to_block)
            .and_then(|b| b.layers.iter_mut().find(|l| l.id == layer))
        {
            l.offset = off;
        }
    }
    let error = |t: &Template| -> Option<((f32, f32), f32, f32)> {
        let l = layout_template(ctx, t, inserts, size);
        let now = layer_center(&l, to_block, layer)?;
        let b = l.blocks.iter().find(|b| b.id == to_block)?;
        Some(((want.0 - now.0, want.1 - now.1), b.rotation, b.scale))
    };
    let norm = |e: (f32, f32)| (e.0 * e.0 + e.1 * e.1).sqrt();
    let shift = |t: &mut Template, d: (f32, f32)| {
        if let Some(l) = t
            .blocks
            .iter_mut()
            .find(|b| b.id == to_block)
            .and_then(|b| b.layers.iter_mut().find(|l| l.id == layer))
        {
            l.offset.0 += d.0;
            l.offset.1 += d.1;
        }
    };
    let mut prev = f32::MAX;
    let mut last: Option<(f32, f32)> = None;
    for _ in 0..8 {
        let Some((e, rot, scale)) = error(t) else {
            return Ok(());
        };
        if norm(e) < 0.25 {
            return Ok(());
        }
        if norm(e) > prev * 0.9 {
            // 位置を動かしても届かない（まとまりが基準点に合わせて動く）：最後の一歩を戻して余白で埋める
            if let Some(d) = last {
                shift(t, (-d.0, -d.1));
            }
            break;
        }
        prev = norm(e);
        let (s, c) = (-rot.to_radians()).sin_cos();
        let d = (
            (e.0 * c - e.1 * s) / scale / short,
            (e.0 * s + e.1 * c) / scale / short,
        );
        shift(t, d);
        last = Some(d);
    }
    if let Some((e, _, _)) = error(t) {
        if let Some(b) = t.blocks.iter_mut().find(|b| b.id == to_block) {
            let (fx, fy) = b.anchor.factors();
            if fx == 0.0 {
                b.inset.0 = (b.inset.0 + e.0 / short).clamp(0.0, 1.0);
            } else if fx == 1.0 {
                b.inset.0 = (b.inset.0 - e.0 / short).clamp(0.0, 1.0);
            }
            if fy == 0.0 {
                b.inset.1 = (b.inset.1 + e.1 / short).clamp(0.0, 1.0);
            } else if fy == 1.0 {
                b.inset.1 = (b.inset.1 - e.1 / short).clamp(0.0, 1.0);
            }
        }
    }
    Ok(())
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
    /// 操作1つ（`apply_edits` の1つの列）。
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
        Self::apply_edits(
            ctx,
            session,
            target,
            std::slice::from_ref(op),
            history,
            htarget,
            background,
        )
    }

    /// B-145：操作の列を履歴の1段で当てる（第4章 9.1 の揃え・等間隔・複数の貼り付け、10.2 の「操作全体で1段」。
    /// 段1設計 決め26）。途中で断られたら作業は元のまま。テンプレートへの操作の後の写真の状態は、写真ごとの背景で
    /// 呼ぶ側が `recheck` する（決め37）。
    #[allow(clippy::too_many_arguments)]
    pub fn apply_edits(
        ctx: &RenderCtx<'_>,
        session: &mut Session,
        target: &Target,
        ops: &[EditOp],
        history: &History,
        htarget: &HistoryTarget,
        background: Option<&Pixels8>,
    ) -> Result<(), Event> {
        Sessions::writable(session)?;
        let Some(first) = ops.first() else {
            return Ok(());
        };
        let before = session_doc(session);
        // 段の説明は当てる前に引く（決め38）
        let photo = match target {
            Target::Template => None,
            Target::Photo(index) => Some(
                session
                    .photos
                    .iter()
                    .find(|p| p.index == *index)
                    .ok_or_else(|| inp(15))?,
            ),
        };
        let scope = photo.map(photo_scope).unwrap_or(StepScope::All);
        // 畳む鍵は対象ごと（作業のすべての写真か、どの写真か。段2設計 Y12）
        let scoped = |k: String| match target {
            Target::Template => format!("all/{k}"),
            Target::Photo(i) => format!("photo{i}/{k}"),
        };
        let label = if ops.len() == 1 {
            step_label(first, &session.template.template, photo, scope)
        } else {
            StepLabel {
                key: "core.work.step.multi".into(),
                args: BTreeMap::new(),
                scope,
            }
        };
        // 動かすの組は続けて1段に畳む（段2設計 項21・WA4）
        let key = batch_coalesce_key(ops).map(scoped);
        let kept = session.clone();
        let r = (|| -> Result<(), Event> {
            for op in ops {
                match target {
                    Target::Template => {
                        let inserts = session.inserts.clone();
                        apply_to_template_kept(ctx, &mut session.template.template, op, &inserts)?
                    }
                    Target::Photo(index) => {
                        let template = session.template.template.clone();
                        let p = session
                            .photos
                            .iter_mut()
                            .find(|p| p.index == *index)
                            .ok_or_else(|| inp(15))?;
                        apply_to_photo(p, &template, op)?;
                    }
                }
            }
            Ok(())
        })();
        if let Err(e) = r {
            *session = kept;
            return Err(e);
        }
        if let Target::Photo(index) = target {
            if let Some(i) = session.photos.iter().position(|p| p.index == *index) {
                let size = (session.photos[i].width, session.photos[i].height);
                let pc = session.photos[i].clone();
                let l = layout_for(ctx, session, Some(&pc), size, background, SAMPLE_WORK_ID);
                session.photos[i].status = status_after_fix(&pc, &l, PhotoStatus::Edited);
            }
        }
        let after = session_doc(session);
        history.record(htarget, &before, &after, &label, key.as_deref())
    }

    /// 足りない字のある写真（第4章 3.4「書き出しの前に、足りない字のある写真の一覧を示し、確かめを求める」。段1設計
    /// 決め53）。写真の記録は要手直しの理由を持たないので、要手直しの写真を背景なしで組み直して見る（字を組むだけで
    /// 画素は読まない）。
    pub fn missing_glyph_photos(ctx: &RenderCtx<'_>, session: &Session) -> Vec<u32> {
        session
            .photos
            .iter()
            .filter(|p| p.status == PhotoStatus::NeedsFix)
            .filter(|p| {
                let l = layout_for(
                    ctx,
                    session,
                    Some(p),
                    (p.width, p.height),
                    None,
                    SAMPLE_WORK_ID,
                );
                l.issues
                    .iter()
                    .any(|(_, _, i)| matches!(i, LayoutIssue::MissingGlyph(_)))
            })
            .map(|p| p.index)
            .collect()
    }

    /// 写真1枚の状態を、その写真の背景（格子の縮小の画像の画素）で組み立て直す（第4章 12.2・3.2。段1設計
    /// 決め37）。確かめに当たれば「要手直し」、当たらなくなった「要手直し」は手直しが有れば「手直し済み」、無ければ
    /// 「自動」に戻す。読めない写真は触らない。変わったかを返す。
    pub fn recheck(
        ctx: &RenderCtx<'_>,
        session: &mut Session,
        index: u32,
        background: Option<&Pixels8>,
    ) -> bool {
        Self::recheck_issues(ctx, session, index, background).0
    }

    /// `recheck` と同じに確かめ直し、変わったかと、求めた配置の問題（まとまりの名つき。プレビューの答えと同じ形）を
    /// 返す（格子の要手直しの理由。段1設計 決め62）。確かめ直さない写真（読めない・置く前）の問題は空。
    pub fn recheck_issues(
        ctx: &RenderCtx<'_>,
        session: &mut Session,
        index: u32,
        background: Option<&Pixels8>,
    ) -> (bool, BlockIssues) {
        let Some(i) = session.photos.iter().position(|p| p.index == index) else {
            return (false, Vec::new());
        };
        // 読めない写真と、まだ置く前の写真は確かめ直さない（置く前の写真は置く時に確かめる。「要手直し」にすると自動配置が
        // 置かなくなる。段1設計 決め50）
        if matches!(
            session.photos[i].status,
            PhotoStatus::Unreadable | PhotoStatus::Pending
        ) {
            return (false, Vec::new());
        }
        // 背景の画素の大きさで組み立てる（割合は短辺に対するので大きさによらない。縮小の画像でも同じ判定）
        let size = background
            .map(|b| (b.width, b.height))
            .unwrap_or((session.photos[i].width, session.photos[i].height));
        let pc = session.photos[i].clone();
        let l = layout_for(ctx, session, Some(&pc), size, background, SAMPLE_WORK_ID);
        // まとまりの番号を名に（プレビューの答えと同じ直し方）
        let issues: BlockIssues = l
            .issues
            .iter()
            .map(|(b, _, issue)| {
                (
                    l.blocks.get(*b).map(|x| x.id.clone()).unwrap_or_default(),
                    issue.clone(),
                )
            })
            .collect();
        let p = &mut session.photos[i];
        let next = if !l.issues.is_empty() {
            PhotoStatus::NeedsFix
        } else if p.status == PhotoStatus::NeedsFix {
            if p.overrides == Overrides::default() {
                PhotoStatus::Auto
            } else {
                PhotoStatus::Edited
            }
        } else {
            p.status
        };
        let changed = next != p.status;
        p.status = next;
        (changed, issues)
    }

    /// B-144：格子の縮小の画像（第4章 12.1 の2・3、12.4、11.8。段1設計 決め30・37）。OS のキャッシュ `cache_dir` の
    /// `<写真の SHA-256>.jpg`（短辺512。あれば作り直さない。作業をまたいで共有）に、その大きさで可視署名を重ねた
    /// JPEG（品質85）。同じ背景で写真の状態を求め直し、変わったかと、求めた配置の問題（要手直しの理由。段1設計 決め62）を
    /// 返す（記録は呼ぶ側。読むだけの作業では書かない）。
    pub fn grid_thumbnail(
        ctx: &RenderCtx<'_>,
        session: &mut Session,
        index: u32,
        cache_dir: &Path,
    ) -> Result<(Vec<u8>, bool, BlockIssues), Event> {
        let photo = session
            .photos
            .iter()
            .find(|p| p.index == index)
            .cloned()
            .ok_or_else(|| inp(15))?;
        let cached = cache_dir.join(format!("{}.jpg", photo.sha256));
        let thumb = match core_image::Decoder::decode(&cached) {
            Ok(im) => im,
            Err(_) => {
                Thumbs::thumbnail(
                    Path::new(&photo.path),
                    core_image::thumbs::THUMB_SHORT_SIDE,
                    cache_dir,
                )?
                .0
            }
        };
        let bg = thumb.to_pixels8();
        // 状態を決めた配置の問題も返す（格子の要手直しの理由。段1設計 決め62）
        let (changed, issues) = Self::recheck_issues(ctx, session, index, Some(&bg));
        let photo = session
            .photos
            .iter()
            .find(|p| p.index == index)
            .cloned()
            .ok_or_else(|| inp(15))?;
        let size = (thumb.width, thumb.height);
        let placed = crate::exporting::Exporting::placed(
            ctx,
            session,
            &photo,
            size,
            SAMPLE_WORK_ID,
            Some(&bg),
        )?;
        let image = core_image::Image::new_rgb8(size.0, size.1, bg.rgb);
        let out = Renderer::composite(
            &image,
            &placed,
            core_image::color::default_engine().as_ref(),
        )?;
        let mut st = core_image::encode::EncodeSettings::for_social();
        st.jpeg_quality = 85;
        let jpeg = core_image::encode::Encoder::encode(&out, core_image::Format::Jpeg, &st, None)?;
        Ok((jpeg, changed, issues))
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
        Sessions::writable(session)?;
        let before = session_doc(session);
        // 段の説明（決め38）：12.3 の操作ごとの鍵、要素の名前、選んだ写真の枚数
        let count = session
            .photos
            .iter()
            .filter(|p| photos.contains(&p.index))
            .count() as u32;
        let scope = StepScope::Photos { count };
        let as_edit = match op {
            BulkOp::SetAnchor { block, anchor } => Some(EditOp::SetBlockPosition {
                block: block.clone(),
                anchor: *anchor,
                inset: (0.0, 0.0),
            }),
            BulkOp::SetLayerVisible { layer, visible } => Some(EditOp::SetLayerVisible {
                layer: layer.clone(),
                visible: *visible,
            }),
            BulkOp::SetLayerColor { layer, color } => Some(EditOp::SetLayerColor {
                layer: layer.clone(),
                color: *color,
            }),
            BulkOp::AutoPlace | BulkOp::ClearOverrides => None,
        };
        let label = match (&as_edit, op) {
            (Some(e), _) => step_label(e, &session.template.template, None, scope),
            (None, BulkOp::AutoPlace) => StepLabel {
                key: "core.work.step.auto_place".into(),
                args: BTreeMap::new(),
                scope,
            },
            (None, _) => StepLabel {
                key: "core.work.step.clear_overrides".into(),
                args: BTreeMap::new(),
                scope,
            },
        };
        // 途中の写真で断られたら元のまま（段2設計 Y6）
        let kept = session.clone();
        let r = Self::bulk_ops(ctx, session, photos, op, saliency, placer);
        if let Err(e) = r {
            *session = kept;
            return Err(e);
        }
        // 状態（第4章 12.2。段2設計 Y7）。自動配置は `auto_place` が決める
        match op {
            BulkOp::AutoPlace => {}
            BulkOp::ClearOverrides => restatus(ctx, session, photos, PhotoStatus::Auto),
            _ => restatus(ctx, session, photos, PhotoStatus::Edited),
        }
        let after = session_doc(session);
        history.record(htarget, &before, &after, &label, None)
    }

    /// B-145：テンプレートの新しい版の取り込みを履歴の1段で（第4章 10.2 の表、8.2。段2設計 Y13）。手直しは残し、
    /// 読めない写真のほかは「自動」に戻す（12.2）。読むだけの作業は断る（STO-016）。
    pub fn adopt_template_version(
        session: &mut Session,
        template: &Template,
        history: &History,
        htarget: &HistoryTarget,
    ) -> Result<(), Event> {
        Sessions::writable(session)?;
        let before = session_doc(session);
        Sessions::adopt_template_version(session, template);
        let after = session_doc(session);
        let label = StepLabel {
            key: "core.work.step.adopt_version".into(),
            args: BTreeMap::from([("name".to_string(), template.name.clone())]),
            scope: StepScope::All,
        };
        history.record(htarget, &before, &after, &label, None)
    }

    fn bulk_ops(
        ctx: &RenderCtx<'_>,
        session: &mut Session,
        photos: &[u32],
        op: &BulkOp,
        saliency: Option<&dyn SaliencyModel>,
        placer: Option<&dyn Placer>,
    ) -> Result<(), Event> {
        match op {
            BulkOp::AutoPlace => {
                let (Some(s), Some(p)) = (saliency, placer) else {
                    return Err(inp(15));
                };
                let chosen: Vec<&Photo> = session
                    .photos
                    .iter()
                    .filter(|x| photos.contains(&x.index))
                    .collect();
                let par = Self::parallelism_for(&chosen);
                Self::auto_place(ctx, session, photos, s, p, par, &|_| {}, &Cancel::new())?;
            }
            BulkOp::ClearOverrides => {
                for p in session
                    .photos
                    .iter_mut()
                    .filter(|p| photos.contains(&p.index))
                {
                    p.overrides = Overrides::default();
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
                }
            }
        }
        Ok(())
    }

    /// B-143：自動配置を履歴の1段で（「全部を自動で置き直す」。第4章 10.2・12.3。段1設計 決め29）。取り消した時は
    /// 置き終えた写真だけが変わり、その1段で戻せる。
    #[allow(clippy::too_many_arguments)]
    pub fn auto_place_recorded(
        ctx: &RenderCtx<'_>,
        session: &mut Session,
        photos: &[u32],
        saliency: &dyn SaliencyModel,
        placer: &dyn Placer,
        history: &History,
        htarget: &HistoryTarget,
        par: usize,
        progress: &(dyn Fn(Progress) + Sync),
        cancel: &Cancel,
    ) -> Result<AutoPlaced, Event> {
        let before = session_doc(session);
        let r = Self::auto_place(
            ctx, session, photos, saliency, placer, par, progress, cancel,
        )?;
        if !r.placed.is_empty() {
            let after = session_doc(session);
            let label = StepLabel {
                key: "core.work.step.auto_place".into(),
                args: BTreeMap::new(),
                scope: StepScope::Photos {
                    count: r.placed.len() as u32,
                },
            };
            history.record(htarget, &before, &after, &label, None)?;
        }
        Ok(r)
    }

    /// B-143：自動配置（第4章 7.2）。手直しの位置は消える（12.3）。写真1枚ごとに進み（件数と残りの見込みの秒）を
    /// 知らせ、取り消しを確かめる（第1章 10.5。段1設計 決め29）。1枚の配置は終えるか始めないかで、半端は残さない。
    /// 自動配置の並行の数（第4章 14.4 の式。1画素のバイト数は見出しの深さで、8ビットは4、ほかと読めない時は8。書き出しと
    /// 同じ。段1設計 決め51）。
    pub fn parallelism_for(photos: &[&Photo]) -> usize {
        let sizes: Vec<(u32, u32, u32)> = photos
            .iter()
            .map(|p| {
                let b = match core_image::Decoder::probe(Path::new(&p.path)) {
                    Ok(h) if h.bit_depth <= 8 => 4,
                    _ => 8,
                };
                (p.width, p.height, b)
            })
            .collect();
        crate::exporting::Exporting::parallelism(&sizes, None).max(1) as usize
    }

    #[allow(clippy::too_many_arguments)]
    pub fn auto_place(
        ctx: &RenderCtx<'_>,
        session: &mut Session,
        photos: &[u32],
        saliency: &dyn SaliencyModel,
        placer: &dyn Placer,
        par: usize,
        progress: &(dyn Fn(Progress) + Sync),
        cancel: &Cancel,
    ) -> Result<AutoPlaced, Event> {
        Sessions::writable(session)?;
        let todo: Vec<(u32, PathBuf)> = session
            .photos
            .iter()
            .filter(|p| photos.contains(&p.index) && p.status != PhotoStatus::Unreadable)
            .map(|p| (p.index, PathBuf::from(&p.path)))
            .collect();
        let total = todo.len() as u32;
        let started = std::time::Instant::now();
        let mut placed = Vec::new();
        let mut done = 0u32;
        // `par` 枚ずつ並べて求めてから、束の順に置く（第4章 7.2 の「時間」の4。段1設計 決め51）。取り消しは束の境
        for chunk in todo.chunks(par.max(1)) {
            if cancel.is_requested() {
                return Ok(AutoPlaced {
                    placed,
                    cancelled: true,
                });
            }
            let base = done;
            let report = |n: u32| {
                let d = base + n;
                let eta = (d < total).then(|| {
                    let per = started.elapsed().as_secs_f64() / d.max(1) as f64;
                    (per * (total - d) as f64).ceil() as u64
                });
                progress(Progress {
                    done: d,
                    total,
                    eta,
                });
            };
            let prepared = Self::prepare_batch(chunk, saliency, par, cancel, &report);
            done += chunk.len() as u32;
            for (index, r) in prepared {
                let Some(i) = session.photos.iter().position(|p| p.index == index) else {
                    continue;
                };
                match r {
                    Ok(p) => {
                        Self::place_one(ctx, session, i, &p, placer);
                        placed.push(index);
                    }
                    Err(PrepareFailure::Unreadable) => {
                        session.photos[i].status = PhotoStatus::Unreadable;
                    }
                    Err(PrepareFailure::Model(e)) => return Err(e),
                }
            }
        }
        Ok(AutoPlaced {
            placed,
            cancelled: false,
        })
    }

    /// 写真の道から、自動配置に要る物を `par` 枚ずつ糸で並べて求める（読み込み・8ビットの写し・顕著性。作業に触れない。
    /// 第4章 7.2 の「時間」の1・4、14.4 の並行の数。段1設計 決め50）。束の境で取り消しを見る。`progress` は求め終えた枚数。
    /// 推論は会話の錠で順になる（core-mark の `Onnx`）。
    pub fn prepare_batch(
        photos: &[(u32, PathBuf)],
        saliency: &dyn SaliencyModel,
        par: usize,
        cancel: &Cancel,
        progress: &(dyn Fn(u32) + Sync),
    ) -> Vec<(u32, Result<Prepared, PrepareFailure>)> {
        let done = std::sync::atomic::AtomicU32::new(0);
        let mut out = Vec::with_capacity(photos.len());
        for chunk in photos.chunks(par.max(1)) {
            if cancel.is_requested() {
                break;
            }
            std::thread::scope(|sc| {
                let handles: Vec<_> = chunk
                    .iter()
                    .map(|(_, path)| {
                        let done = &done;
                        sc.spawn(move || {
                            let r = Self::prepare_one(path, saliency);
                            progress(done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1);
                            r
                        })
                    })
                    .collect();
                for ((index, _), h) in chunk.iter().zip(handles) {
                    // 糸が落ちた時は、その写真を読めない扱いにする（ほかの写真は続ける）
                    out.push((*index, h.join().unwrap_or(Err(PrepareFailure::Unreadable))));
                }
            });
        }
        out
    }

    fn prepare_one(path: &Path, saliency: &dyn SaliencyModel) -> Result<Prepared, PrepareFailure> {
        let image = core_image::Decoder::decode(path).map_err(|_| PrepareFailure::Unreadable)?;
        let map = saliency.saliency(&image).map_err(PrepareFailure::Model)?;
        Ok(Prepared {
            size: (image.width, image.height),
            map,
            background: image.to_pixels8(),
        })
    }

    /// 求めた物で置く（第4章 7.2。段1設計 決め50）。`only_pending` なら「置く前」の写真だけに置き、求めた後に利用者が
    /// 手直しを始めて状態が変わった写真は動かさない（7.2 の「時間」の2）。読めなかった写真は「読めない」にし、モデルの
    /// 誤りの写真は置く前のまま。履歴は残さない（最初の自動配置は段にしない。同じく5）。戻りは置いた写真と読めなく
    /// なった写真の番号（呼ぶ側が書く写真）。
    pub fn place_prepared(
        ctx: &RenderCtx<'_>,
        session: &mut Session,
        prepared: Vec<(u32, Result<Prepared, PrepareFailure>)>,
        placer: &dyn Placer,
        only_pending: bool,
    ) -> Vec<u32> {
        let mut changed = Vec::new();
        for (index, r) in prepared {
            let Some(i) = session.photos.iter().position(|p| p.index == index) else {
                continue;
            };
            if only_pending && session.photos[i].status != PhotoStatus::Pending {
                continue;
            }
            match r {
                Ok(p) => {
                    Self::place_one(ctx, session, i, &p, placer);
                    changed.push(index);
                }
                Err(PrepareFailure::Unreadable) => {
                    session.photos[i].status = PhotoStatus::Unreadable;
                    changed.push(index);
                }
                Err(PrepareFailure::Model(_)) => {}
            }
        }
        changed
    }

    /// 写真1枚に置く（位置の手直しを消してから組み立て、まとまりの枠の大きさを得て候補を選ぶ）。
    fn place_one(
        ctx: &RenderCtx<'_>,
        session: &mut Session,
        i: usize,
        prepared: &Prepared,
        placer: &dyn Placer,
    ) {
        let size = prepared.size;
        session.photos[i].overrides.blocks.clear();
        let pc = session.photos[i].clone();
        let layout = layout_for(
            ctx,
            session,
            Some(&pc),
            size,
            Some(&prepared.background),
            SAMPLE_WORK_ID,
        );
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
        let chosen = placer.place(
            &targets.iter().map(|t| t.1).collect::<Vec<_>>(),
            &prepared.map,
            size,
        );
        let p = &mut session.photos[i];
        for ((bi, _), c) in targets.iter().zip(chosen.iter()) {
            let id = template.blocks[*bi].id.clone();
            let o = p.overrides.blocks.entry(id).or_default();
            o.anchor = Some(c.anchor);
            // 辺の 1/4・3/4 は余白で表す（基準点は Left/Right のまま、縦の余白に dy を足す）。
            let short = size.0.min(size.1) as f32;
            let dy = c.dy_ratio * size.1 as f32 / short;
            o.inset = Some((c.inset.0, c.inset.1 + dy));
        }
        p.status = if layout.issues.is_empty() {
            PhotoStatus::Auto
        } else {
            PhotoStatus::NeedsFix
        };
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
        // 原本の画素と縮小の画像の道は写真ごとに1つ持つ（編集のたびに読み直さない。第4章 9.4。段1設計 決め57）
        let (bg, alpha) = backdrop(&path)?;
        let preview = cached_preview(&path, cache_dir, display_icc);
        let size = (photo.width, photo.height);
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
            // 可視署名の絵も写真のプレビューと同じ色空間に（Linux の画面の ICC。段1設計 決め59）
            let image = match display_icc {
                Some(icc) => to_display(&r.image, icc),
                None => r.image,
            };
            blocks.push((pb.id.clone(), image, rect));
        }
        let frames = layout
            .blocks
            .iter()
            .map(|pb| BlockFrame {
                id: pb.id.clone(),
                frame: Rect {
                    x: (pb.bounds_px.x - viewport.origin.0 as f32) * scale,
                    y: (pb.bounds_px.y - viewport.origin.1 as f32) * scale,
                    w: pb.bounds_px.w * scale,
                    h: pb.bounds_px.h * scale,
                },
                rotation: pb.rotation,
                layers: if pb.tiling.is_some() {
                    Vec::new()
                } else {
                    pb.layers
                        .iter()
                        .map(|l| LayerFrame {
                            id: l.id.clone(),
                            rect: Rect {
                                x: l.rect.x * pb.scale * scale,
                                y: l.rect.y * pb.scale * scale,
                                w: l.rect.w * pb.scale * scale,
                                h: l.rect.h * pb.scale * scale,
                            },
                            rotation: l.rotation,
                        })
                        .collect()
                },
            })
            .collect();
        // 縮小の画像の倍率（長辺2560 ÷ 原本の長辺。原本がそれ以下なら1）を超えた拡大は、見えている範囲を原寸から
        // 切り出す（第4章 9.4。等倍を含む。段1設計 決め58）。境で揺れないよう、わずかに超えた所から
        let long = size.0.max(size.1).max(1);
        let preview_scale = (core_image::thumbs::PREVIEW_LONG_SIDE as f32 / long as f32).min(1.0);
        let region = if scale > preview_scale * 1.0001 || preview.is_none() {
            Some(region_for(
                &path,
                &bg,
                alpha.as_deref().map(Vec::as_slice),
                viewport,
                display_icc,
            ))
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
            photo_px: size,
            region,
            blocks,
            frames,
            issues,
        })
    }
}

/// プレビューの原本の画素（第4章 9.4。段1設計 決め57）：原本の道・大きさ・変更の時刻を鍵に、8ビットの RGB と透過と、
/// 画面の ICC ごとの縮小の画像の道を1つだけ持つ。別の写真を開くと入れ替わる。
struct Backdrop {
    key: BackdropKey,
    rgb: Arc<Pixels8>,
    alpha: Option<Arc<Vec<u8>>>,
    /// （控えの置き場と画面の ICC の印、縮小の画像の道）
    previews: Vec<(String, PathBuf)>,
    /// 1つ前の原寸の切り出し（見え方と画面の ICC が同じなら使う。段1設計 決め59）。
    region: Option<(RegionKey, RgbaImage)>,
}

/// 原寸の切り出しの鍵：見え方（幅・高さ・倍率の値・原点）と画面の ICC の SHA-256（段1設計 決め59）。
#[derive(Clone, PartialEq, Eq)]
struct RegionKey {
    width: u32,
    height: u32,
    scale: u32,
    origin: (u32, u32),
    icc: Option<core_common::Hash>,
}

#[derive(Clone, PartialEq, Eq)]
struct BackdropKey {
    path: PathBuf,
    len: u64,
    modified: Option<std::time::SystemTime>,
}

static BACKDROP: std::sync::Mutex<Option<Backdrop>> = std::sync::Mutex::new(None);

fn backdrop_key(path: &Path) -> Option<BackdropKey> {
    let m = std::fs::metadata(path).ok()?;
    Some(BackdropKey {
        path: path.to_path_buf(),
        len: m.len(),
        modified: m.modified().ok(),
    })
}

/// 原本の8ビットの RGB と透過（透過のある写真だけ）。
type BackdropPixels = (Arc<Pixels8>, Option<Arc<Vec<u8>>>);

/// 原本の8ビットの RGB（`to_pixels8` と同じ）と透過（`to_8bit` と同じ上位のバイト。透過のある写真だけ）。鍵が合えば
/// 持っている物を返し、合わなければ錠の外で読んで置き換える。読めない時の誤りは今までどおり `Decoder::decode` の物。
fn backdrop(path: &Path) -> Result<BackdropPixels, Event> {
    let key = backdrop_key(path);
    if let Some(k) = &key {
        if let Some(b) = BACKDROP.lock().unwrap().as_ref().filter(|b| &b.key == k) {
            return Ok((b.rgb.clone(), b.alpha.clone()));
        }
    }
    let image = core_image::Decoder::decode(path)?;
    let rgb = Arc::new(image.to_pixels8());
    let alpha = backdrop_alpha(&image).map(Arc::new);
    if let Some(key) = key {
        *BACKDROP.lock().unwrap() = Some(Backdrop {
            key,
            rgb: rgb.clone(),
            alpha: alpha.clone(),
            previews: Vec::new(),
            region: None,
        });
    }
    Ok((rgb, alpha))
}

/// 見えている範囲の原寸の切り出し（段1設計 決め58・59）：倍率1未満は画面の画素へ縮め、画面の ICC があればその色空間へ
/// 変える。写真・見え方・画面の ICC が前と同じなら、持っている物を写す（編集のたびに切り出し・縮め・変換をしない）。
fn region_for(
    path: &Path,
    bg: &Pixels8,
    alpha: Option<&[u8]>,
    viewport: &Viewport,
    display_icc: Option<&[u8]>,
) -> RgbaImage {
    let photo = backdrop_key(path);
    let key = RegionKey {
        width: viewport.width,
        height: viewport.height,
        scale: viewport.scale.to_bits(),
        origin: viewport.origin,
        icc: display_icc.map(core_common::hash::sha256),
    };
    if let Some(p) = &photo {
        let held = BACKDROP.lock().unwrap();
        let hit = held
            .as_ref()
            .filter(|b| &b.key == p)
            .and_then(|b| b.region.as_ref())
            .filter(|(k, _)| k == &key);
        if let Some((_, r)) = hit {
            return r.clone();
        }
    }
    let crop = crop_backdrop(bg, alpha, viewport);
    let scale = viewport.scale.max(0.01);
    let crop = if scale < 1.0 {
        shrink_rgba(&crop, scale)
    } else {
        crop
    };
    let region = match display_icc {
        Some(icc) => to_display(&crop, icc),
        None => crop,
    };
    if let Some(p) = photo {
        if let Some(b) = BACKDROP.lock().unwrap().as_mut().filter(|b| b.key == p) {
            b.region = Some((key, region.clone()));
        }
    }
    region
}

/// sRGB の RGBA8 の絵を画面の ICC の色空間へ（縮小のプレビューと同じ `convert_to`。透過は変えない。段1設計 決め59）。
/// 変換の部品が誤った時は変えない絵を返す（プレビューを止めない）。
fn to_display(img: &RgbaImage, icc: &[u8]) -> RgbaImage {
    let mut image = Image::new_rgb8(img.width, img.height, Vec::new());
    image.pixels = core_image::Pixels::Rgba8(img.rgba.clone());
    match core_image::color::default_engine().convert_to(&image, icc) {
        Ok(Image {
            pixels: core_image::Pixels::Rgba8(rgba),
            width,
            height,
            ..
        }) => RgbaImage {
            width,
            height,
            rgba,
        },
        _ => {
            tracing::warn!(
                "could not convert a preview image to the display ICC; showing it as sRGB"
            );
            img.clone()
        }
    }
}

/// 透過のある写真の8ビットの透過（`to_8bit` と同じ上位のバイト）。
pub(crate) fn backdrop_alpha(image: &Image) -> Option<Vec<u8>> {
    use core_image::Pixels;
    match &image.pixels {
        Pixels::Rgba8(v) => Some(v.as_chunks::<4>().0.iter().map(|p| p[3]).collect()),
        Pixels::Rgba16(v) => Some(
            v.as_chunks::<4>()
                .0
                .iter()
                .map(|p| (p[3] >> 8) as u8)
                .collect(),
        ),
        _ => None,
    }
}

/// 縮小の画像の道（`Thumbs::preview_jpeg`）。同じ写真・控えの置き場・画面の ICC で在る物は、原本の SHA-256 を取り直さずに
/// 使う。
fn cached_preview(path: &Path, cache_dir: &Path, display_icc: Option<&[u8]>) -> Option<PathBuf> {
    let tag = format!(
        "{}|{}",
        cache_dir.display(),
        display_icc
            .map(|b| core_common::hash::hex(&core_common::hash::sha256(b)))
            .unwrap_or_else(|| "srgb".to_string())
    );
    let key = backdrop_key(path);
    if let Some(k) = &key {
        let found = BACKDROP.lock().unwrap().as_ref().and_then(|b| {
            (&b.key == k)
                .then(|| {
                    b.previews
                        .iter()
                        .find(|(t, _)| t == &tag)
                        .map(|(_, p)| p.clone())
                })
                .flatten()
        });
        if let Some(p) = found.filter(|p| p.is_file()) {
            return Some(p);
        }
    }
    let p = Thumbs::preview_jpeg(
        path,
        core_image::thumbs::PREVIEW_LONG_SIDE,
        cache_dir,
        display_icc,
    )
    .ok()?;
    if let Some(k) = key {
        if let Some(b) = BACKDROP.lock().unwrap().as_mut().filter(|b| b.key == k) {
            b.previews.retain(|(t, _)| t != &tag);
            b.previews.push((tag, p.clone()));
        }
    }
    Some(p)
}

/// 倍率1未満の切り出しを画面の画素の大きさ（切り出し × 倍率。四捨五入、1以上）へ Lanczos3 で縮める（縮小の画像を
/// 引き伸ばすより細かい。段1設計 決め58）。透過は掛けてから縮めて戻す（core-image の既定）。
fn shrink_rgba(img: &RgbaImage, scale: f32) -> RgbaImage {
    use core_image::resample::{Lanczos3, Resampler, Size};
    let target = Size {
        width: ((img.width as f32 * scale).round() as u32).max(1),
        height: ((img.height as f32 * scale).round() as u32).max(1),
    };
    let mut image = Image::new_rgb8(img.width, img.height, Vec::new());
    image.pixels = core_image::Pixels::Rgba8(img.rgba.clone());
    let small = Lanczos3.resize(&image, target);
    match small.pixels {
        core_image::Pixels::Rgba8(rgba) => RgbaImage {
            width: small.width,
            height: small.height,
            rgba,
        },
        // 縮めは画素の形を変えない（RGBA8 のまま）。来ない道だが、来れば縮めない切り出しを返す
        _ => img.clone(),
    }
}

/// 見えている範囲だけを RGBA にする（`crop_rgba(&to_rgba(image), v)` と同じ寸法と画素。段2設計 2）。
pub(crate) fn crop_backdrop(rgb: &Pixels8, alpha: Option<&[u8]>, v: &Viewport) -> RgbaImage {
    // 見えている範囲は切り上げ（切り捨てでは右と下の端に縮小の画像の帯が残る。段1設計 決め58）
    let w = ((v.width as f32 / v.scale.max(0.01)).ceil() as u32)
        .min(rgb.width.saturating_sub(v.origin.0))
        .max(1);
    let h = ((v.height as f32 / v.scale.max(0.01)).ceil() as u32)
        .min(rgb.height.saturating_sub(v.origin.1))
        .max(1);
    let mut out = RgbaImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let i = ((v.origin.1 + y) * rgb.width + v.origin.0 + x) as usize;
            let o = ((y * w + x) * 4) as usize;
            out.rgba[o..o + 3].copy_from_slice(&rgb.rgb[i * 3..i * 3 + 3]);
            out.rgba[o + 3] = alpha.map_or(255, |a| a[i]);
        }
    }
    out
}

/// 前の切り出し（全体を RGBA にしてから切る）。`crop_backdrop` と同じ画素かを見る試験の比べの相手。
#[cfg(test)]
pub(crate) fn crop_rgba(img: &RgbaImage, v: &Viewport) -> RgbaImage {
    let w = ((v.width as f32 / v.scale.max(0.01)).ceil() as u32)
        .min(img.width.saturating_sub(v.origin.0))
        .max(1);
    let h = ((v.height as f32 / v.scale.max(0.01)).ceil() as u32)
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

/// 画像の層の素材の参照（`ImageLayer`。試験の組み立て）。
#[cfg(test)]
pub(crate) fn image_layer(asset: &str, width: f32) -> core_render::snapshot::ImageLayer {
    core_render::snapshot::ImageLayer {
        asset: asset.to_string(),
        width,
        recolor: Recolor::None,
        image: None,
    }
}
