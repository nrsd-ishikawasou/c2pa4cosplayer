// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-146・B-147・B-149・B-152：書き出しの計画・記録・並行の数・描画（第4章 14、第3章 9。段1設計 12〜14）。

use core_common::error::Event;
use core_common::ids::WorkId;
use core_common::qr::Pixels8;
use core_image::resample::Size;
use core_render::render::{Placed, Renderer};
use core_render::style::Placement;
use std::sync::Arc;

use crate::editor::{layout_for, RenderCtx};
use crate::model::*;
use crate::presets::{ExportPreset, PresetId};
use crate::sessions::memory_estimate;
use crate::{now, rfc3339};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportItem {
    pub photo: u32,
    pub preset: PresetId,
    pub work_id: WorkId,
    /// 同じ写真（SHA-256）の2枚目以降は1枚目の番号（第3章 9）。
    pub duplicate_of: Option<WorkId>,
    pub target: Option<Size>,
    /// 出力のファイルの名前（拡張子なし。受け渡し用の連番は呼ぶ側が振る）。
    pub out_stem: String,
}

pub struct Exporting;

impl Exporting {
    /// B-146：型ごとに未の写真に識別番号を振る。`exists` は手元の作品データとの重なり（WorkIndex）。`next_id` は番号の
    /// 出どころ（本番は OS の乱数。L1 の試験は決まった並びを渡せる。段1設計 決め63、app-client の決め132）。
    pub fn export_plan(
        session: &Session,
        exists: &dyn Fn(WorkId) -> bool,
        next_id: &mut dyn FnMut() -> WorkId,
    ) -> Vec<ExportItem> {
        let mut items = Vec::new();
        let mut used: Vec<WorkId> = Vec::new();
        let mut first_by_hash: Vec<(String, PresetId, WorkId)> = Vec::new();
        for preset in &session.export_presets {
            for p in &session.photos {
                if p.status == PhotoStatus::Unreadable || p.exported(&preset.id) {
                    continue;
                }
                let dup = first_by_hash
                    .iter()
                    .find(|(h, pr, _)| *h == p.sha256 && *pr == preset.id)
                    .map(|(_, _, w)| *w);
                let work_id = match dup {
                    Some(w) => w,
                    None => {
                        let mut w = next_id();
                        while used.contains(&w) || exists(w) {
                            w = next_id();
                        }
                        used.push(w);
                        first_by_hash.push((p.sha256.clone(), preset.id.clone(), w));
                        w
                    }
                };
                let stem = std::path::Path::new(&p.path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("photo")
                    .to_string();
                let out_stem = if preset.id.is_delivery() || !session.id_in_filename {
                    stem
                } else {
                    format!("{stem}_{}", work_id.display_compact())
                };
                items.push(ExportItem {
                    photo: p.index,
                    preset: preset.id.clone(),
                    work_id,
                    duplicate_of: dup,
                    target: preset.target_size(p.width, p.height),
                    out_stem,
                });
            }
        }
        items
    }

    pub fn presets(custom: &[ExportPreset]) -> Vec<ExportPreset> {
        let mut v = ExportPreset::builtin();
        v.extend(custom.iter().cloned());
        v
    }

    /// B-147。
    pub fn mark_exported(
        session: &mut Session,
        photo: u32,
        preset: &PresetId,
        work_id: WorkId,
        output_sha256: &str,
    ) {
        if let Some(p) = session.photos.iter_mut().find(|p| p.index == photo) {
            p.exports.retain(|e| &e.preset != preset);
            p.exports.push(ExportRecord {
                preset: preset.clone(),
                work_id: work_id.display(),
                output_sha256: output_sha256.to_string(),
                at: rfc3339(now()),
            });
        }
    }

    pub fn exported(session: &Session) -> Vec<(u32, ExportRecord)> {
        session
            .photos
            .iter()
            .flat_map(|p| p.exports.iter().map(move |e| (p.index, e.clone())))
            .collect()
    }

    /// B-149：同時に処理する枚数（第4章 14.4）。`free_memory` が無ければ `/proc/meminfo`（Linux）。
    pub fn parallelism(photo_sizes: &[(u32, u32, u32)], free_memory: Option<u64>) -> u32 {
        let cores = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1) as u64;
        let per = photo_sizes
            .iter()
            .map(|&(w, h, b)| memory_estimate(w, h, b))
            .max()
            .unwrap_or(1)
            .max(1);
        let free = free_memory.or_else(available_memory);
        let by_mem = match free {
            Some(f) => (f / 2) / per,
            None => cores,
        };
        cores.min(by_mem).max(1) as u32
    }

    /// B-152：描いた透過の画像と位置（第4章 14.2）。受け渡し用で `delivery_too` が偽なら空。
    pub fn render_export(
        ctx: &RenderCtx<'_>,
        session: &Session,
        photo: &Photo,
        preset: &PresetId,
        target: Size,
        ictx: &InsertContext,
        background: Option<&Pixels8>,
    ) -> Result<Vec<Placed>, Event> {
        if preset.is_delivery() && !session.template.template.delivery_too {
            return Ok(Vec::new());
        }
        let mut s = session.clone();
        s.inserts = ictx.clone();
        let size = (target.width, target.height);
        Self::placed(ctx, &s, photo, size, &ictx.work_id, background)
    }

    /// 組み立てた可視署名の画像と置く位置（書き出しと格子の縮小の画像で同じ描画。第4章 9.4・12.1）。
    pub(crate) fn placed(
        ctx: &RenderCtx<'_>,
        s: &Session,
        photo: &Photo,
        size: (u32, u32),
        work_id: &str,
        background: Option<&Pixels8>,
    ) -> Result<Vec<Placed>, Event> {
        let layout = layout_for(ctx, s, Some(photo), size, background, work_id);
        let mut out: Vec<Placed> = Vec::new();
        for (i, pb) in layout.blocks.iter().enumerate() {
            match &pb.tiling {
                Some(t) if s.template.template.blocks[pb.block].placement == Placement::Tile => {
                    let tile = Renderer::render_tile(ctx.fonts, &layout, i)?;
                    let tile = Arc::new(tile);
                    for pos in Renderer::tile_positions(t, (tile.width, tile.height), size) {
                        out.push((tile.clone(), pos));
                    }
                }
                _ => {
                    let r = Renderer::render_block(ctx.fonts, &layout, i)?;
                    out.push((Arc::new(r.image), r.pos));
                }
            }
        }
        Ok(out)
    }
}

/// 空いている記憶（Linux：`MemAvailable`）。他の OS は未実装（段1設計 14）。
pub(crate) fn available_memory() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let text = std::fs::read_to_string("/proc/meminfo").ok()?;
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("MemAvailable:") {
                let kb: u64 = rest.trim().trim_end_matches("kB").trim().parse().ok()?;
                return Some(kb * 1024);
            }
        }
        None
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}
