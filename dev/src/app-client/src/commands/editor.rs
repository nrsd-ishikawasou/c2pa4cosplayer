// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-292：G-25 と G-09 の手直し（第4章 9・10・13）。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_common::error::Event;
use core_common::text::Lang;
use core_render::style::Direction;
use core_work::editor::{
    apply_to_template, apply_to_template_kept, step_label, Editor, PreviewFrame, RenderCtx, Target,
    Viewport,
};
use core_work::history::{HistoryStep as Step, HistoryTarget, StepScope, LOG_FILE};
use core_work::model::{session_doc, session_from_doc, Session, Template};
use core_work::templates::{ImportTplResult, Templates};
use core_work::EditOp;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::events::Event as Ev;
use crate::guard::Guard;
use crate::{inp, App};

/// 編集の対象（第4章 13.1 の2つの状態）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EditTarget {
    /// テンプレートそのもの（G-25）。
    Template { id: Uuid },
    /// 作業の写し（`photo` があれば写真の手直し）。
    Session { id: Uuid, photo: Option<u32> },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct PreviewOut {
    pub photo_preview: Option<PathBuf>,
    /// 倍率を超えた時の原寸の切り出し（PNG。キャッシュ）。
    pub region: Option<PathBuf>,
    pub blocks: Vec<PreviewBlock>,
    pub issues: Vec<String>,
}

/// まとまりの透過の画像（PNG。キャッシュ）と枠（表示の座標）。第17稿 5.5（2026-10-11）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct PreviewBlock {
    pub id: String,
    pub path: PathBuf,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn templates_list(app: &App) -> Vec<Template> {
    app.templates().list()
}
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn templates_create(app: &App) -> Result<Template, Event> {
    app.templates().create(app.lang())
}
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn templates_duplicate(app: &App, id: &Uuid) -> Result<Template, Event> {
    app.templates().duplicate(id)
}
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn templates_rename(app: &App, id: &Uuid, name: &str) -> Result<(), Event> {
    app.templates().rename(id, name)
}
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn templates_delete(app: &App, id: &Uuid) -> Result<(), Event> {
    app.open_templates.lock().unwrap().remove(id);
    app.templates().delete(id)
}
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn templates_reorder(app: &App, ids: &[Uuid]) -> Result<(), Event> {
    app.templates().reorder(ids)
}
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn templates_export(
    app: &App,
    id: &Uuid,
    out_dir: &Path,
    include_fonts: bool,
) -> Result<PathBuf, Event> {
    Guard::scope(app, out_dir)?;
    std::fs::create_dir_all(out_dir).map_err(|_| crate::sto(6))?;
    // 持ち込みのフォントは利用者が選んだ時だけ入れる（第4章 8.3。既定は入れない。段1設計 決め45）
    app.templates().export_tpl(id, out_dir, include_fonts)
}
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn templates_import(app: &App, path: &Path) -> ImportTplResult {
    if let Err(e) = Guard::scope(app, path) {
        return ImportTplResult::Rejected(e);
    }
    app.templates().import_tpl(path)
}

fn ctx<'a>(app: &'a App, fonts: &'a core_render::Fonts, lang: Lang) -> RenderCtx<'a> {
    RenderCtx {
        fonts,
        shaper: &core_render::HarfRustShaper,
        contrast: &core_render::Wcag,
        lang,
        assets_dir: app.templates().assets_dir(),
    }
}

fn history_log(app: &App, t: &EditTarget) -> PathBuf {
    match t {
        EditTarget::Template { id } => app.templates().dir_of(id).join(LOG_FILE),
        EditTarget::Session { id, .. } => app.sessions().dir_of(id).join(LOG_FILE),
    }
}

fn htarget(t: &EditTarget) -> HistoryTarget {
    match t {
        EditTarget::Template { id } => HistoryTarget::Template(*id),
        EditTarget::Session { id, .. } => HistoryTarget::Session(*id),
    }
}

/// 編集を開く：テンプレート（下書きがあればそれ）か作業。履歴を開く。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn open_edit(app: &App, target: &EditTarget) -> Result<(), Event> {
    let templates: Templates = app.templates();
    match target {
        EditTarget::Template { id } => {
            let t = templates
                .draft(id)
                .map(Ok)
                .unwrap_or_else(|| templates.load(id))?;
            app.open_templates.lock().unwrap().insert(*id, t);
        }
        EditTarget::Session { id, .. } => {
            // 開く口は1つ（使用中の印を取る。core-work の決め27）
            let o = super::exporting::open_fresh(app, id)?;
            app.open_sessions.lock().unwrap().insert(*id, o.session);
        }
    }
    app.history.open(htarget(target), &history_log(app, target))
}

fn with_template<T>(
    app: &App,
    id: &Uuid,
    f: impl FnOnce(&mut Template) -> Result<T, Event>,
) -> Result<T, Event> {
    let mut open = app.open_templates.lock().unwrap();
    if !open.contains_key(id) {
        let t = app.templates().load(id)?;
        open.insert(*id, t);
    }
    f(open.get_mut(id).ok_or_else(|| crate::sto(14))?)
}

/// 作業の表の口は1つ（開く時に使用中の印を取る。core-work の決め27。段1設計 決め45）。
fn with_session<T>(
    app: &App,
    id: &Uuid,
    f: impl FnOnce(&mut Session) -> Result<T, Event>,
) -> Result<T, Event> {
    super::exporting::with_session(app, id, f)
}

/// テンプレートを見本の写真の上に置いた作業の形（プレビューと手直しの共通の土台）。
fn session_for_template(app: &App, t: &Template, kind: &str) -> Result<Session, Event> {
    let local = app.templates().local(&t.id);
    let sample = local
        .sample_photos
        .get(kind)
        .or_else(|| local.sample_photos.values().next())
        .map(PathBuf::from)
        .ok_or_else(|| inp(24))?;
    let ctx = template_inserts(app)?;
    let tmp = app.paths.cache_dir().join("template-preview");
    std::fs::create_dir_all(&tmp).map_err(|_| crate::sto(6))?;
    let sessions = core_work::sessions::Sessions::new(&tmp, app.schema.clone());
    sessions.create(&t.name, &[sample], t, vec![], true, ctx)
}

/// テンプレートを直す状態の見本の差し込み（今の身元。共同の権利者等は無し）。
fn template_inserts(app: &App) -> Result<core_work::model::InsertContext, Event> {
    let id = app
        .identity
        .current()
        .ok_or_else(|| Event::new(core_common::error::Category::AUT, 2))?;
    Ok(core_work::model::InsertContext {
        handle: id.handle.clone(),
        role: core_work::model::Role::Cosplayer,
        accounts: id
            .accounts
            .iter()
            .map(|a| a.url.canonical.clone())
            .collect(),
        grantor: None,
        grant_id: None,
        coholder: None,
        coholder_role: None,
        shoot: None,
        export_date: crate::today().to_string(),
        license_short: None,
        work_id: "00000-00000-000".into(),
    })
}

/// 透過の画像を PNG でキャッシュに書く（線上に2進を流さない。第17稿 5.5）。
fn write_rgba_png(
    dir: &Path,
    name: &str,
    img: &core_render::snapshot::RgbaImage,
) -> Result<PathBuf, Event> {
    use core_image::encode::{EncodeSettings, Encoder};
    let mut image = core_image::Image::new_rgb8(img.width, img.height, Vec::new());
    image.pixels = core_image::Pixels::Rgba8(img.rgba.clone());
    let bytes = Encoder::encode(
        &image,
        core_image::Format::Png,
        &EncodeSettings::for_delivery(core_image::Format::Png),
        None,
    )?;
    let p = dir.join(format!("{name}.png"));
    std::fs::write(&p, bytes).map_err(|_| crate::sto(6))?;
    Ok(p)
}

fn frame_out(f: PreviewFrame, dir: &Path) -> Result<PreviewOut, Event> {
    let mut blocks = Vec::new();
    for (n, img, r) in &f.blocks {
        blocks.push(PreviewBlock {
            id: n.clone(),
            path: write_rgba_png(dir, &format!("block-{n}"), img)?,
            x: r.x as u32,
            y: r.y as u32,
            w: r.w as u32,
            h: r.h as u32,
        });
    }
    let region = match &f.region {
        Some(img) => Some(write_rgba_png(dir, "region", img)?),
        None => None,
    };
    Ok(PreviewOut {
        photo_preview: f.photo_preview,
        region,
        blocks,
        issues: f
            .issues
            .iter()
            .map(|(n, i)| format!("{n}: {i:?}"))
            .collect(),
    })
}

/// B-144：プレビュー（第4章 9.4）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn preview(
    app: &App,
    target: &EditTarget,
    viewport: &Viewport,
    sample_kind: Option<&str>,
) -> Result<PreviewOut, Event> {
    let fonts = app.fonts();
    let lang = app.lang();
    let cache = app.paths.cache_dir().join("previews");
    let _ = std::fs::create_dir_all(&cache);
    match target {
        EditTarget::Template { id } => {
            let t = with_template(app, id, |t| Ok(t.clone()))?;
            let s = session_for_template(app, &t, sample_kind.unwrap_or("bright"))?;
            let photo = s.photos.first().ok_or_else(|| inp(24))?;
            let c = ctx(app, &fonts, lang);
            let dir = cache.join(format!("t-{id}"));
            let _ = std::fs::create_dir_all(&dir);
            frame_out(
                Editor::preview(&c, &s, photo, viewport, &cache, None)?,
                &dir,
            )
        }
        EditTarget::Session { id, photo } => with_session(app, id, |s| {
            let idx = photo.unwrap_or(0);
            let p = s
                .photos
                .iter()
                .find(|p| p.index == idx)
                .ok_or_else(|| inp(24))?;
            let c = ctx(app, &fonts, lang);
            let dir = cache.join(format!("s-{id}-{idx}"));
            let _ = std::fs::create_dir_all(&dir);
            frame_out(Editor::preview(&c, s, p, viewport, &cache, None)?, &dir)
        }),
    }
}

/// 編集の操作（第4章 9）。履歴に残し、2秒の自動の保存は呼ぶ側が `save_template`／作業の autosave で。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn apply_edit(app: &App, target: &EditTarget, op: &EditOp) -> Result<(), Event> {
    let fonts = app.fonts();
    let lang = app.lang();
    let ht = htarget(target);
    app.history.open(ht.clone(), &history_log(app, target))?;
    match target {
        EditTarget::Template { id } => with_template(app, id, |t| {
            let before = serde_json::to_value(&*t).map_err(|_| inp(15))?;
            // 段の説明は当てる前に引く（core-work の段1設計 決め38）
            let label = step_label(op, t, None, StepScope::Template);
            match op {
                // 写真の上の位置を保つ移しは、見本の差し込みで組み立てる（core-work の段1設計 決め28）
                EditOp::MoveLayerToBlock {
                    keep_on: Some(_), ..
                } => {
                    let c = ctx(app, &fonts, lang);
                    apply_to_template_kept(&c, t, op, &template_inserts(app)?)?
                }
                _ => apply_to_template(t, op)?,
            }
            let after = serde_json::to_value(&*t).map_err(|_| inp(15))?;
            app.history
                .record(&ht, &before, &after, &label, op.coalesce_key().as_deref())?;
            app.templates().draft_autosave(t)
        }),
        EditTarget::Session { id, photo } => with_session(app, id, |s| {
            let c = ctx(app, &fonts, lang);
            let t = match photo {
                Some(p) => Target::Photo(*p),
                None => Target::Template,
            };
            Editor::apply_edit(&c, s, &t, op, &app.history, &ht, None)?;
            let changed: Vec<u32> = photo.iter().copied().collect();
            let r = app.sessions().autosave(s, &changed);
            app.events().emit(Ev::SaveState {
                session: s.id.to_string(),
                saved_at: crate::rfc3339(crate::now()),
                ok: r.is_ok(),
            });
            r
        }),
    }
}

/// 複数の編集を1段で（第4章 9.1 の揃え・等間隔を履歴の1段にする。core-work の `apply_edits`。段1設計 決め45）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn apply_edits(app: &App, target: &EditTarget, ops: Vec<EditOp>) -> Result<(), Event> {
    let Some(first) = ops.first() else {
        return Ok(());
    };
    let fonts = app.fonts();
    let lang = app.lang();
    let ht = htarget(target);
    app.history.open(ht.clone(), &history_log(app, target))?;
    match target {
        EditTarget::Template { id } => with_template(app, id, |t| {
            let before = serde_json::to_value(&*t).map_err(|_| inp(15))?;
            let label = step_label(first, t, None, StepScope::Template);
            // 1つでも断られたら元のまま（当てる前の写しに戻す）
            let saved = t.clone();
            for op in &ops {
                let r = match op {
                    EditOp::MoveLayerToBlock {
                        keep_on: Some(_), ..
                    } => {
                        let c = ctx(app, &fonts, lang);
                        apply_to_template_kept(&c, t, op, &template_inserts(app)?)
                    }
                    _ => apply_to_template(t, op),
                };
                if let Err(e) = r {
                    *t = saved;
                    return Err(e);
                }
            }
            let after = serde_json::to_value(&*t).map_err(|_| inp(15))?;
            app.history.record(&ht, &before, &after, &label, None)?;
            app.templates().draft_autosave(t)
        }),
        EditTarget::Session { id, photo } => with_session(app, id, |s| {
            let c = ctx(app, &fonts, lang);
            let t = match photo {
                Some(p) => Target::Photo(*p),
                None => Target::Template,
            };
            Editor::apply_edits(&c, s, &t, &ops, &app.history, &ht, None)?;
            let changed: Vec<u32> = photo.iter().copied().collect();
            let r = app.sessions().autosave(s, &changed);
            app.events().emit(Ev::SaveState {
                session: s.id.to_string(),
                saved_at: crate::rfc3339(crate::now()),
                ok: r.is_ok(),
            });
            r
        }),
    }
}

/// 格子の縮小の画像（第4章 12.1・12.4。core-work の `grid_thumbnail`）。可視署名を重ねた JPEG をキャッシュに書いて
/// その場所を返す（プレビューと同じく画面はファイルを読む。バイト列を橋で渡さない）。写真の状態が変わった時だけ記録を
/// 書く（読むだけで開いた作業では書かない。core-work の決め37）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn grid_thumbnail(app: &App, id: &Uuid, index: u32) -> Result<PathBuf, Event> {
    let fonts = app.fonts();
    let lang = app.lang();
    let cache = app.paths.cache_dir().join("thumbs");
    let out = app
        .paths
        .cache_dir()
        .join("grid")
        .join(format!("{id}-{index}.jpg"));
    with_session(app, id, |s| {
        let c = ctx(app, &fonts, lang);
        let (jpeg, changed) = Editor::grid_thumbnail(&c, s, index, &cache)?;
        if let Some(dir) = out.parent() {
            std::fs::create_dir_all(dir).map_err(|_| crate::sto(6))?;
        }
        core_common::atomic::replace_file(&out, &jpeg).map_err(|_| crate::sto(6))?;
        // 読むだけで開いた作業と読み取り専用の状態（移行の失敗・引き継ぎの窓）では書かない（見るためには使える）
        let ro_state = matches!(
            app.state(),
            crate::AppState::MigrationFailed | crate::AppState::Successor
        );
        if changed && !s.read_only && !ro_state {
            app.sessions().autosave(s, &[index])?;
        }
        Ok(out.clone())
    })
}

/// 作業の形からテンプレートを保存する（G-25「作業から保存」。core-work の `save_from_session`。段1設計 決め45）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn save_from_session(app: &App, id: &Uuid) -> Result<Template, Event> {
    with_session(app, id, |s| app.templates().save_from_session(s))
}

fn apply_doc(app: &App, target: &EditTarget, doc: serde_json::Value) -> Result<(), Event> {
    match target {
        EditTarget::Template { id } => with_template(app, id, |t| {
            *t = serde_json::from_value(doc).map_err(|_| inp(15))?;
            app.templates().draft_autosave(t)
        }),
        EditTarget::Session { id, .. } => with_session(app, id, |s| {
            // 履歴の文書は写真の記録を含む（core-work の段2設計 Y3）
            let mut n = session_from_doc(doc).ok_or_else(|| inp(15))?;
            n.read_only = s.read_only;
            // 変わった写真の記録だけを書く（第4章 11 の自動の保存）
            let changed: Vec<u32> = n
                .photos
                .iter()
                .filter(|p| s.photos.iter().find(|o| o.index == p.index) != Some(*p))
                .map(|p| p.index)
                .collect();
            *s = n;
            app.sessions().autosave(s, &changed)
        }),
    }
}

/// 取り消し・やり直しの前の文書。読むだけで開いた作業は戻す前に断る（STO-016。履歴の位置を動かさない）。
fn current_doc(app: &App, target: &EditTarget) -> Result<serde_json::Value, Event> {
    match target {
        EditTarget::Template { id } => {
            with_template(app, id, |t| serde_json::to_value(&*t).map_err(|_| inp(15)))
        }
        EditTarget::Session { id, .. } => with_session(app, id, |s| {
            core_work::sessions::Sessions::writable(s)?;
            Ok(session_doc(s))
        }),
    }
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn undo(app: &App, target: &EditTarget) -> Result<Option<Step>, Event> {
    let mut doc = current_doc(app, target)?;
    let step = app.history.undo(&htarget(target), &mut doc);
    if step.is_some() {
        apply_doc(app, target, doc)?;
    }
    Ok(step)
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn redo(app: &App, target: &EditTarget) -> Result<Option<Step>, Event> {
    let mut doc = current_doc(app, target)?;
    let step = app.history.redo(&htarget(target), &mut doc);
    if step.is_some() {
        apply_doc(app, target, doc)?;
    }
    Ok(step)
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn history(app: &App, target: &EditTarget) -> Vec<(Step, bool)> {
    app.history.list(&htarget(target))
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn goto(app: &App, target: &EditTarget, seq: core_common::num::U64) -> Result<bool, Event> {
    let seq = seq.0;
    let mut doc = current_doc(app, target)?;
    let ok = app.history.goto(&htarget(target), seq, &mut doc);
    if ok {
        apply_doc(app, target, doc)?;
    }
    Ok(ok)
}

/// 画像の層の素材（PNG・JPEG。第4章 5）。戻りは素材の SHA-256。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn import_layer_image(app: &App, path: &Path) -> Result<String, Event> {
    Guard::scope(app, path)?;
    app.templates().add_asset(path)
}

/// 持ち込みのフォント（TTF・OTF。第4章 6.4）：`data/fonts/` に写して読み直す。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn import_font(app: &App, path: &Path) -> Result<String, Event> {
    Guard::scope(app, path)?;
    let dir = app.paths.data_dir().join("fonts");
    std::fs::create_dir_all(&dir).map_err(|_| crate::sto(6))?;
    let dest = dir.join(crate::file_name(path));
    std::fs::copy(path, &dest).map_err(|_| crate::sto(6))?;
    let mut fonts = core_render::Fonts::new();
    fonts.load_bundled(&app.assets_dir)?;
    let mut family = String::new();
    for e in std::fs::read_dir(&dir)
        .map_err(|_| crate::sto(6))?
        .flatten()
    {
        match fonts.load(&e.path()) {
            Ok(id) => {
                if e.path() == dest {
                    family = fonts.get(id).family.clone();
                }
            }
            Err(err) => {
                if e.path() == dest {
                    let _ = std::fs::remove_file(&dest);
                    return Err(err);
                }
            }
        }
    }
    *app.fonts.write().unwrap() = Arc::new(fonts);
    Ok(family)
}

/// 字がないフォント（第4章 6.4）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn missing_glyphs(app: &App, text: &str, family: Option<&str>, vertical: bool) -> Vec<char> {
    let fonts = app.fonts();
    let dir = if vertical {
        Direction::Vertical
    } else {
        Direction::Horizontal
    };
    let mut chain = fonts.fallback_chain(dir, app.lang());
    if let Some(f) = family.and_then(|f| fonts.by_family(f)) {
        chain.insert(0, f);
    }
    fonts.missing_glyphs(text, &chain)
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn set_sample_photo(app: &App, id: &Uuid, kind: &str, path: &Path) -> Result<(), Event> {
    Guard::scope(app, path)?;
    app.templates().set_sample_photo(id, kind, path)
}

/// 保存（版を上げる。第4章 8.2）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn save_template(app: &App, id: &Uuid) -> Result<Template, Event> {
    with_template(app, id, |t| {
        app.templates().save(t)?;
        Ok(t.clone())
    })
}
