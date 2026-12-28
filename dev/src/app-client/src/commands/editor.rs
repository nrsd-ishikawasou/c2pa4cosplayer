// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-292：G-25 と G-09 の手直し（第4章 9・10・13）。

use std::path::{Path, PathBuf};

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
    /// 原本の写真の幅と高さ。画面は倍率を原本の画素で数える（第4章 9.3 の表の「等倍」。段1設計 決め118）。
    pub photo_px: (u32, u32),
    /// 縮小の画像の倍率を超えた時の原寸の切り出し（PNG。キャッシュ。倍率1未満は画面の画素へ縮めた物）。
    pub region: Option<PathBuf>,
    pub blocks: Vec<PreviewBlock>,
    pub issues: Vec<LayoutIssueView>,
}

/// 配置の知らせ1つ（第4章 7.2・7.3・3.4・6.3、第10章 5。段1設計 決め90）：`block` はまとまりの id、`kind` は core-render の
/// `Issue` の種類の名（画面の文言の鍵 `layout_issue.<kind>`）、`chars` は足りない字（1字ずつ）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct LayoutIssueView {
    pub block: String,
    pub kind: String,
    pub chars: Vec<String>,
}

impl LayoutIssueView {
    fn of(block: &str, i: &core_render::layout::Issue) -> LayoutIssueView {
        use core_render::layout::Issue as I;
        let (kind, chars) = match i {
            I::TooSmall => ("TooSmall", Vec::new()),
            I::LowContrast => ("LowContrast", Vec::new()),
            I::MissingGlyph(v) => ("MissingGlyph", v.iter().map(|c| c.to_string()).collect()),
            I::UndrawableGlyph => ("UndrawableGlyph", Vec::new()),
            I::FontMissing => ("FontMissing", Vec::new()),
        };
        LayoutIssueView {
            block: block.to_string(),
            kind: kind.to_string(),
            chars,
        }
    }
}

/// まとまりの透過の画像（PNG。キャッシュ）と枠（表示の座標）。第17稿 5.5（2026-10-11）。`x`〜`h` は絵を置く所
/// （回した後の外接の矩形に余白を足した物）。当たり・寄せ・揃えは `frame`・`rotation`・`layers`（段1設計 決め58）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct PreviewBlock {
    pub id: String,
    pub path: PathBuf,
    /// 絵の外接の矩形の左上（プレビューの画素）。拡大して左・上へずらすと負になる（`frame` と同じ座標。0 に丸める
    /// と絵と寄せ・当たりの枠が食い違う。段2設計 DC17）。
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    /// 回す前・余白を除いたまとまりの枠（プレビューの画素）。
    pub frame: PreviewRect,
    /// まとまりの角度（度）。
    pub rotation: f32,
    /// 層ごとの矩形（枠の左上から）。敷き詰めのまとまりは空。
    pub layers: Vec<PreviewLayer>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct PreviewRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct PreviewLayer {
    pub id: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub rotation: f32,
}

/// 画面へ返す開いている文書（G-25・G-09。段1設計 決め59）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct EditDocument {
    /// テンプレートは開いている写し、作業はテンプレートの写し（写真の範囲なら手直しを当てたまとまり）。
    pub template: Template,
    /// その写真だけの層の id。
    pub photo_only: Vec<String>,
    /// 差し込みの名と今の値（第4章 3.1 の順）。
    pub inserts: Vec<InsertValue>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct InsertValue {
    pub name: String,
    pub value: Option<String>,
}

/// 読み込んだフォント（第4章 6.1・6.4。段1設計 決め61）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct FontInfo {
    pub family: String,
    pub sha256: String,
    pub bundled: bool,
    /// フォントが持つ太さの幅（最小・既定・最大）。固定の太さのフォントは無し（core-render の決め21。段1設計 決め119）。
    pub weights: Option<(u16, u16, u16)>,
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
    app.templates().duplicate(id, app.lang())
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
    let r = app.templates().import_tpl(path);
    // 受け取ったフォントも描けるように読み直す（段1設計 決め61）
    if matches!(
        r,
        ImportTplResult::Imported(_)
            | ImportTplResult::NewVersion(_)
            | ImportTplResult::ImportedAsCopy(_)
    ) {
        crate::reload_fonts(app);
    }
    // 確認済みの相手から届いたテンプレートなら、結果に依らず知らせの行を消す（段1設計 決め125 (d)）
    crate::commands::grants::forget_template_arrivals(app, |a| a.path == path);
    r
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

/// 透過の画像を PNG でキャッシュに書く（線上に2進を流さない。第17稿 5.5）。名に中身の印（PNG の SHA-256 の頭12字）を
/// 入れ、絵が変われば道が変わる（画面の `<img>` が読み直す。段1設計 決め118）。同じ名が在れば書かずに変更の時刻だけ
/// 新しくする（使った時から数えて掃除する）。一時の名に書いてから置き換える（画面が書きかけを読まない）。
fn write_rgba_png(
    dir: &Path,
    name: &str,
    img: &core_render::snapshot::RgbaImage,
) -> Result<PathBuf, Event> {
    use core_image::encode::{EncodeSettings, Encoder};
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let mut image = core_image::Image::new_rgb8(img.width, img.height, Vec::new());
    image.pixels = core_image::Pixels::Rgba8(img.rgba.clone());
    let bytes = Encoder::encode(
        &image,
        core_image::Format::Png,
        &EncodeSettings::for_delivery(core_image::Format::Png),
        None,
    )?;
    let tag = core_common::hash::hex(&core_common::hash::sha256(&bytes));
    let p = dir.join(format!("{name}-{}.png", &tag[..12]));
    if p.is_file() {
        let _ = std::fs::File::options()
            .write(true)
            .open(&p)
            .and_then(|f| f.set_modified(std::time::SystemTime::now()));
        return Ok(p);
    }
    let tmp = dir.join(format!(
        ".{name}-{}.{}-{}.tmp",
        &tag[..12],
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::write(&tmp, &bytes).map_err(|_| crate::sto(6))?;
    if std::fs::rename(&tmp, &p).is_err() {
        // 同時に同じ絵を書いた別の呼びが先に置いた時は、それを使う
        let _ = std::fs::remove_file(&tmp);
        if !p.is_file() {
            return Err(crate::sto(6));
        }
    }
    Ok(p)
}

/// まとまり・切り出しの古い PNG を消す（段1設計 決め118）：今の答えに無く、60秒より前に書いた（使った）物と、残った
/// 一時の名。新しい物は、画面がまだ読んでいない前の答えの絵かもしれないので残す。
fn sweep_pngs(dir: &Path, keep: &[&Path]) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let Some(limit) = std::time::SystemTime::now().checked_sub(std::time::Duration::from_secs(60))
    else {
        return;
    };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let png =
            (name.starts_with("block-") || name.starts_with("region")) && name.ends_with(".png");
        let tmp = name.starts_with('.') && name.ends_with(".tmp");
        let p = e.path();
        if !(png || tmp) || keep.contains(&p.as_path()) {
            continue;
        }
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| t < limit);
        if old {
            let _ = std::fs::remove_file(&p);
        }
    }
}

fn frame_out(f: PreviewFrame, dir: &Path) -> Result<PreviewOut, Event> {
    let mut blocks = Vec::new();
    for (n, img, r) in &f.blocks {
        let fr = f.frames.iter().find(|b| &b.id == n);
        blocks.push(PreviewBlock {
            id: n.clone(),
            path: write_rgba_png(dir, &format!("block-{n}"), img)?,
            x: r.x.round() as i32,
            y: r.y.round() as i32,
            w: r.w as u32,
            h: r.h as u32,
            frame: fr
                .map(|b| PreviewRect {
                    x: b.frame.x,
                    y: b.frame.y,
                    w: b.frame.w,
                    h: b.frame.h,
                })
                .unwrap_or_default(),
            rotation: fr.map(|b| b.rotation).unwrap_or(0.0),
            layers: fr
                .map(|b| {
                    b.layers
                        .iter()
                        .map(|l| PreviewLayer {
                            id: l.id.clone(),
                            x: l.rect.x,
                            y: l.rect.y,
                            w: l.rect.w,
                            h: l.rect.h,
                            rotation: l.rotation,
                        })
                        .collect()
                })
                .unwrap_or_default(),
        });
    }
    let region = match &f.region {
        Some(img) => Some(write_rgba_png(dir, "region", img)?),
        None => None,
    };
    let keep: Vec<&Path> = blocks
        .iter()
        .map(|b| b.path.as_path())
        .chain(region.as_deref())
        .collect();
    sweep_pngs(dir, &keep);
    Ok(PreviewOut {
        photo_preview: f.photo_preview,
        photo_px: f.photo_px,
        region,
        blocks,
        issues: f
            .issues
            .iter()
            .map(|(n, i)| LayoutIssueView::of(n, i))
            .collect(),
    })
}

/// 画面の ICC の印（SHA-256 の16進、無ければ `srgb`）。
fn icc_tag(icc: Option<&[u8]>) -> String {
    icc.map(|b| core_common::hash::hex(&core_common::hash::sha256(b)))
        .unwrap_or_else(|| "srgb".to_string())
}

/// 画面の ICC が前のプレビューから変わったか（窓が別の画面へ移った、較正のやり直し等。第4章 9.4）。変わっていれば印を
/// 今の物に替えて真（画面はプレビューを求め直す）。プレビューをまだ作っていなければ偽。窓の画面の名が取れず、前の
/// プレビューに名があった時も偽（殻で主スレッドが塞がっている間に、名を使わない道の ICC と比べて描き直しを続けない。
/// 段1設計 決め117 (c)(d)）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn display_changed(app: &App) -> bool {
    let Some((last_output, _)) = app.display_seen.lock().unwrap().clone() else {
        return false;
    };
    let output = app.os.display_output();
    if output.is_none() && last_output.is_some() {
        return false;
    }
    let tag = icc_tag(app.os.display_icc(output.as_deref()).as_deref());
    let mut seen = app.display_seen.lock().unwrap();
    let changed = seen.as_ref().map(|s| s.1.as_str()) != Some(tag.as_str());
    *seen = Some((output, tag));
    changed
}

/// B-144：プレビュー（第4章 9.4）。Linux は窓の画面の ICC の色空間で作る（14.3）。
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
    // 窓の画面の ICC（第4章 14.3）。名と印を覚え、`display_changed` が比べる（段1設計 決め117 (b)）
    let output = app.os.display_output();
    let icc = app.os.display_icc(output.as_deref());
    *app.display_seen.lock().unwrap() = Some((output, icc_tag(icc.as_deref())));
    match target {
        EditTarget::Template { id } => {
            let t = with_template(app, id, |t| Ok(t.clone()))?;
            let s = session_for_template(app, &t, sample_kind.unwrap_or("bright"))?;
            let photo = s.photos.first().ok_or_else(|| inp(24))?;
            let c = ctx(app, &fonts, lang);
            let dir = cache.join(format!("t-{id}"));
            let _ = std::fs::create_dir_all(&dir);
            frame_out(
                Editor::preview(&c, &s, photo, viewport, &cache, icc.as_deref())?,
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
            frame_out(
                Editor::preview(&c, s, p, viewport, &cache, icc.as_deref())?,
                &dir,
            )
        }),
    }
}

/// 編集の操作（第4章 9）。履歴に残し、2秒の自動の保存は呼ぶ側が `save_template`／作業の autosave で。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn apply_edit(app: &App, target: &EditTarget, op: &EditOp) -> Result<(), Event> {
    check_fonts(app, op)?;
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
            // 下書きの保存の成否と理由も上端の保存の状態へ（第4章 11.3。段1設計 決め115）
            let r = app.templates().draft_autosave(t);
            app.events().save_state(&t.id.to_string(), &r);
            r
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
            app.events().save_state(&s.id.to_string(), &r);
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
    for op in &ops {
        check_fonts(app, op)?;
    }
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
            // 動かすの組は続けて1段に（core-work の段2設計 項21。段2設計 項16b）
            let key = core_work::editor::batch_coalesce_key(&ops);
            app.history
                .record(&ht, &before, &after, &label, key.as_deref())?;
            let r = app.templates().draft_autosave(t);
            app.events().save_state(&t.id.to_string(), &r);
            r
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
            app.events().save_state(&s.id.to_string(), &r);
            r
        }),
    }
}

/// 格子の縮小の画像（第4章 12.1・12.4。core-work の `grid_thumbnail`）。可視署名を重ねた JPEG をキャッシュに書いて
/// その場所を返す（プレビューと同じく画面はファイルを読む。バイト列を橋で渡さない）。写真の状態が変わった時だけ記録を
/// 書く（読むだけで開いた作業では書かない。core-work の決め37）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn grid_thumbnail(app: &App, id: &Uuid, index: u32) -> Result<GridThumb, Event> {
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
        let (jpeg, changed, issues) = Editor::grid_thumbnail(&c, s, index, &cache)?;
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
        Ok(GridThumb {
            path: out.clone(),
            issues: issues
                .iter()
                .map(|(b, i)| LayoutIssueView::of(b, i))
                .collect(),
        })
    })
}

/// 格子の縮小の画像の答え：JPEG の場所と、写真の状態を決めた配置の問題（要手直しの理由。G-09 が印の横に示す。
/// 段1設計 決め126、ui の決め125）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct GridThumb {
    pub path: PathBuf,
    pub issues: Vec<LayoutIssueView>,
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

/// 持ち込みのフォント（TTF・OTF。第4章 6.4、第8章 2.1 の `assets/`）：core-work の `add_font` で素材の置き場に
/// SHA-256 の名で置き、同梱と素材の置き場のフォントで読み直す（段1設計 決め61、段2設計 項8）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn import_font(app: &App, path: &Path) -> Result<String, Event> {
    Guard::scope(app, path)?;
    let fa = app.templates().add_font(path)?;
    crate::reload_fonts(app);
    Ok(fa.family)
}

fn text_style(l: &core_render::snapshot::Layer) -> Option<&core_render::style::TextStyle> {
    match &l.kind {
        core_render::snapshot::LayerKind::Text { text } => Some(&text.style),
        _ => None,
    }
}

/// 書式の持ち込みのフォントの SHA-256 が、読み込んだ同梱でないフォントの物か（段1設計 決め61、段2設計 項8・DC6。
/// 画面から任意の SHA-256 を `assets` に足させない）。
fn check_fonts(app: &App, op: &EditOp) -> Result<(), Event> {
    let styles: Vec<&core_render::style::TextStyle> = match op {
        EditOp::SetStyle { style, .. } => vec![style],
        EditOp::AddLayer { layer, .. } => text_style(layer).into_iter().collect(),
        EditOp::AddBlock { block } => block.layers.iter().filter_map(text_style).collect(),
        _ => Vec::new(),
    };
    if styles.is_empty() {
        return Ok(());
    }
    let fonts = app.fonts();
    let known = |s: &str| {
        fonts.all().into_iter().any(|id| {
            let f = fonts.get(id);
            !f.bundled && f.sha256 == s
        })
    };
    for st in styles {
        for f in &st.fonts {
            if let Some(s) = &f.sha256 {
                if !known(s) {
                    return Err(inp(24));
                }
            }
        }
    }
    Ok(())
}

/// どのフォントにも無い字（第4章 3.4・6.4）。層の書式のフォントの並びを受け、配置と同じ鎖（core-render の
/// `text_chain`）で見る（段1設計 決め91）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn missing_glyphs(
    app: &App,
    text: &str,
    fonts: Vec<core_render::style::FontRefSpec>,
    vertical: bool,
) -> Vec<char> {
    let loaded = app.fonts();
    let dir = if vertical {
        Direction::Vertical
    } else {
        Direction::Horizontal
    };
    let (chain, _) = loaded.text_chain(&fonts, dir, app.lang());
    loaded.missing_glyphs(text, &chain)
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

/// 別名で保存（第10章 3.3 の G-25。段1設計 決め54、段2設計 項1）：開いている写しを新しいテンプレートにし、元の
/// 下書きを捨てる。開いている物の表と履歴の対象を新しい方へ移す。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn save_template_as(app: &App, id: &Uuid, name: &str) -> Result<Template, Event> {
    if name.trim().is_empty() {
        return Err(inp(24));
    }
    let doc = with_template(app, id, |t| Ok(t.clone()))?;
    let n = app.templates().save_as(&doc, name)?;
    {
        let mut open = app.open_templates.lock().unwrap();
        open.remove(id);
        open.insert(n.id, n.clone());
    }
    app.history.forget(&HistoryTarget::Template(*id));
    let target = EditTarget::Template { id: n.id };
    app.history
        .open(htarget(&target), &history_log(app, &target))?;
    Ok(n)
}

/// 開いている文書（G-25・G-09。段1設計 決め59、段2設計 項6）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn edit_document(app: &App, target: &EditTarget) -> Result<EditDocument, Event> {
    let lang = app.lang();
    let values = |ctx: &core_work::model::InsertContext,
                  photo: Option<&core_work::model::Photo>| {
        core_work::editor::insert_values(
            ctx,
            photo,
            core_render::style::DateFormat::Iso,
            ctx.accounts.first().map(|s| s.as_str()),
            lang,
        )
        .into_iter()
        .map(|(name, value)| InsertValue { name, value })
        .collect::<Vec<_>>()
    };
    match target {
        EditTarget::Template { id } => {
            let template = with_template(app, id, |t| Ok(t.clone()))?;
            let inserts = template_inserts(app)
                .map(|c| values(&c, None))
                .unwrap_or_default();
            Ok(EditDocument {
                template,
                photo_only: Vec::new(),
                inserts,
            })
        }
        EditTarget::Session { id, photo } => with_session(app, id, |s| {
            let mut template = s.template.template.clone();
            let p = photo.and_then(|i| s.photos.iter().find(|p| p.index == i));
            let (blocks, photo_only) = core_work::editor::document(&template, p);
            template.blocks = blocks;
            Ok(EditDocument {
                template,
                photo_only,
                inserts: values(&s.inserts, p),
            })
        }),
    }
}

/// 読み込んだフォント（同梱は可視署名の並びだけ。第4章 6.1・6.4。段2設計 項8）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn fonts_list(app: &App) -> Vec<FontInfo> {
    let fonts = app.fonts();
    fonts
        .all()
        .into_iter()
        .map(|id| {
            let f = fonts.get(id);
            FontInfo {
                family: f.family.clone(),
                sha256: f.sha256.clone(),
                bundled: f.bundled,
                weights: fonts.weight_range(id),
            }
        })
        .collect()
}

/// 写真から拾う色（第10章 3.5 G-25。段1設計 決め62、段2設計 項9）：プレビューと同じ写真を元から読み、点のまわり
/// 3×3 を sRGB に直した平均を `#rrggbb` で返す（Linux のプレビューは画面の色空間なので絵から拾わない。第4章 9.4）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn pick_color(
    app: &App,
    target: &EditTarget,
    viewport: &Viewport,
    sample_kind: Option<&str>,
    x: f32,
    y: f32,
) -> Result<String, Event> {
    let path: PathBuf = match target {
        EditTarget::Template { id } => {
            let t = with_template(app, id, |t| Ok(t.clone()))?;
            let s = session_for_template(app, &t, sample_kind.unwrap_or("bright"))?;
            PathBuf::from(&s.photos.first().ok_or_else(|| inp(24))?.path)
        }
        EditTarget::Session { id, photo } => with_session(app, id, |s| {
            let idx = photo.unwrap_or(0);
            let p = s
                .photos
                .iter()
                .find(|p| p.index == idx)
                .ok_or_else(|| inp(24))?;
            Ok(PathBuf::from(&p.path))
        })?,
    };
    let image = core_image::Decoder::decode(&path)?;
    let scale = viewport.scale.max(0.01);
    let px = x / scale + viewport.origin.0 as f32;
    let py = y / scale + viewport.origin.1 as f32;
    if !(px >= 0.0 && py >= 0.0 && px < image.width as f32 && py < image.height as f32) {
        return Err(inp(24));
    }
    let (cx, cy) = (px as u32, py as u32);
    let all = image.to_pixels8();
    let mut rgb = Vec::with_capacity(27);
    for dy in -1i64..=1 {
        for dx in -1i64..=1 {
            let sx = (cx as i64 + dx).clamp(0, image.width as i64 - 1) as usize;
            let sy = (cy as i64 + dy).clamp(0, image.height as i64 - 1) as usize;
            let i = (sy * image.width as usize + sx) * 3;
            rgb.extend_from_slice(&all.rgb[i..i + 3]);
        }
    }
    let mut small = core_image::Image::new_rgb8(3, 3, rgb);
    small.icc = image.icc.clone();
    small.icc_source = image.icc_source;
    let srgb = core_image::color::default_engine()
        .to_srgb(&small)?
        .to_pixels8();
    let avg = |c: usize| -> u8 {
        let sum: u32 = srgb.rgb.chunks(3).map(|p| p[c] as u32).sum();
        (sum / 9) as u8
    };
    Ok(format!("#{:02x}{:02x}{:02x}", avg(0), avg(1), avg(2)))
}
