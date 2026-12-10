// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-284：G-08〜G-11（第1章 7.2、第3章 8〜11、第4章 11・12、第5章 2・3）。

use std::path::{Path, PathBuf};

use core_common::error::Event;
use core_common::ids::WorkId;
use core_identity::identity::ExpiryStatus;
use core_rights::enclosure::{Enclosure, EnclosureBuilder, Holder};
use core_rights::{Addon, Base, Deed, DeedTable, PermittedScope, RightsText};
use core_sign::exporter::{ExportEnv, ExportFailure, Exporter, Stage as ExportStage};
use core_sign::inspector::{ExistingSignature, Inspector};
use core_sign::naming::{Naming, OsNameSanitizer};
use core_work::editor::{Editor, RenderCtx};
use core_work::exporting::Exporting;
use core_work::history::LOG_FILE;
use core_work::model::{InsertContext, Role, Session, SessionSnapshot, Stage, WorkParty as Party};
use core_work::presets::{ExportPreset, PresetId};
use core_work::saliency::{ProbMap, SaliencyModel, SimplePlacer, U2netp};
use core_work::sessions::Issue;
use core_work::BulkOp;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::events::Event as Ev;
use crate::guard::Guard;
use crate::{inp, App};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct PhotoProbe {
    pub path: PathBuf,
    pub ok: bool,
    pub width: u32,
    pub height: u32,
    pub format: Option<String>,
    #[cfg_attr(feature = "bindings", specta(type = core_common::specta::Num64))]
    pub bytes: u64,
    pub taken_at: Option<String>,
    pub sha256: Option<String>,
    /// 既存の C2PA署名の分類（第3章 2）。他人の身元の記録なら書き出せない（第2章 4.6）。
    pub existing: String,
    pub blocked: bool,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Purpose {
    Sns,
    Delivery,
    Both,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct CreateSessionInput {
    pub name: String,
    pub photos: Vec<PathBuf>,
    pub template_id: Uuid,
    pub purpose: Purpose,
    pub shoot: Option<String>,
    pub id_in_filename: bool,
    /// SNS 用の型（`Purpose::Sns`／`Both` の時。空なら既定の X）。
    #[serde(default)]
    pub presets: Vec<PresetId>,
    #[serde(default)]
    pub coholder: Option<Party>,
    #[serde(default)]
    pub grant_id: Option<Uuid>,
    #[serde(default)]
    pub dest: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct SessionView {
    pub id: Uuid,
    pub name: String,
    pub stage: Stage,
    pub photo_count: u32,
    pub presets: Vec<PresetId>,
    pub rights: Option<String>,
    pub template_id: Uuid,
    pub template_version: u32,
    pub template_newer: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct ScopeOption {
    pub id: String,
    pub deed: Vec<String>,
    pub cannot: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct ScopeOptions {
    pub bases: Vec<ScopeOption>,
    pub addons: Vec<ScopeOption>,
    pub countries: Vec<String>,
    pub current_countries: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct ExportFailureView {
    pub session: Uuid,
    pub photo: u32,
    pub preset: String,
    pub stage: String,
    pub number: String,
}

/// 処理の一覧の知らせ（位置情報を消した等。第3章 2・8.4。core-sign の段2設計 B1）。`key` は文言の鍵。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct ExportNoteView {
    pub session: Uuid,
    pub photo: u32,
    pub preset: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct ExportResult {
    pub exported: Vec<(u32, String, String)>,
    pub failures: Vec<ExportFailureView>,
    pub notes: Vec<ExportNoteView>,
    pub pending_timestamps: u32,
    pub output_dirs: Vec<PathBuf>,
    pub running: bool,
}

/// 同封文書の国（設定 `rights.countries`。端末に依らない）。
pub const COUNTRIES_KEY: &str = "rights.countries";
pub const PRESETS_KEY: &str = "export.presets";
pub const OUTPUT_DIR_KEY: &str = "device.export.output_dir";

fn view(app: &App, s: &Session) -> SessionView {
    let newer = app
        .templates()
        .load(&s.template.source_id)
        .map(|t| t.version > s.template.source_version)
        .unwrap_or(false);
    SessionView {
        id: s.id,
        name: s.name.clone(),
        stage: s.stage,
        photo_count: s.photo_count,
        presets: s.export_presets.iter().map(|p| p.id.clone()).collect(),
        rights: s.rights.as_ref().map(|r| r.short()),
        template_id: s.template.source_id,
        template_version: s.template.source_version,
        template_newer: newer,
    }
}

/// 写真の確かめ（形式・大きさ・既存の C2PA署名）。同じ写真は SHA-256 で1度だけ。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn probe_photos(app: &App, paths: &[PathBuf]) -> Vec<PhotoProbe> {
    Guard::allow(app, paths);
    let mut seen: Vec<String> = Vec::new();
    let own_handle = app.identity.current().map(|i| i.handle);
    let known = app.known_roots();
    paths
        .iter()
        .filter_map(|p| {
            let probe = match core_image::Decoder::probe(p) {
                Ok(h) => h,
                Err(e) => {
                    return Some(PhotoProbe {
                        path: p.clone(),
                        ok: false,
                        width: 0,
                        height: 0,
                        format: None,
                        bytes: 0,
                        taken_at: None,
                        sha256: None,
                        existing: "none".into(),
                        blocked: false,
                        error: Some(e.number_text()),
                    })
                }
            };
            let sha = core_common::hash::sha256_file(p)
                .ok()
                .map(|h| core_common::hash::hex(&h));
            if let Some(s) = &sha {
                if seen.contains(s) {
                    return None;
                }
                seen.push(s.clone());
            }
            let insp = Inspector::inspect(
                p,
                Some(&app.identity),
                app.watermark.as_deref(),
                &known,
                own_handle.as_deref(),
            )
            .ok();
            let existing = insp
                .as_ref()
                .map(|i| i.existing)
                .unwrap_or(ExistingSignature::None);
            Some(PhotoProbe {
                path: p.clone(),
                ok: true,
                width: probe.width,
                height: probe.height,
                format: probe.format.map(|f| format!("{f:?}").to_ascii_lowercase()),
                bytes: probe.bytes,
                taken_at: probe.taken_at,
                sha256: sha,
                existing: format!("{existing:?}"),
                blocked: matches!(
                    existing,
                    ExistingSignature::Stranger | ExistingSignature::Tampered
                ),
                error: None,
            })
        })
        .collect()
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn list_presets(app: &App) -> Vec<ExportPreset> {
    let custom: Vec<ExportPreset> = app
        .settings
        .get(PRESETS_KEY)
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    Exporting::presets(&custom)
}

fn insert_context(app: &App, input: &CreateSessionInput) -> Result<InsertContext, Event> {
    let id = app
        .identity
        .current()
        .ok_or_else(|| Event::new(core_common::error::Category::AUT, 2))?;
    let role = match id.role {
        core_identity::validator::Role::Cosplayer => Role::Cosplayer,
        core_identity::validator::Role::Photographer => Role::Photographer,
        core_identity::validator::Role::Authorized => Role::Authorized,
    };
    let grantor = input.grant_id.and_then(|g| {
        core_identity::grants::Grants::new(&app.identity)
            .by_id(&g.to_string())
            .map(|d| Party {
                handle: d.issuer.handle.clone(),
                notice_code: d.issuer.notice_code.clone(),
            })
    });
    Ok(InsertContext {
        handle: id.handle.clone(),
        role,
        accounts: id
            .accounts
            .iter()
            .map(|a| a.url.canonical.clone())
            .collect(),
        grantor,
        grant_id: input.grant_id,
        coholder: input.coholder.clone(),
        coholder_role: None,
        shoot: input.shoot.clone(),
        export_date: crate::today().to_string(),
        license_short: None,
        work_id: "00000-00000-000".into(),
    })
}

/// 作業を作る（第4章 11）。参照情報の文言を固定する（第5章 4）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn create_session(app: &App, input: &CreateSessionInput) -> Result<SessionView, Event> {
    Guard::allow(app, &input.photos);
    if let Some(d) = &input.dest {
        Guard::allow(app, std::slice::from_ref(d));
    }
    let templates = app.templates();
    let template = templates.load(&input.template_id)?;
    let all = list_presets(app);
    let mut presets: Vec<ExportPreset> = Vec::new();
    if matches!(input.purpose, Purpose::Sns | Purpose::Both) {
        let wanted: Vec<PresetId> = if input.presets.is_empty() {
            vec![PresetId::X]
        } else {
            input.presets.clone()
        };
        presets.extend(all.iter().filter(|p| wanted.contains(&p.id)).cloned());
    }
    if matches!(input.purpose, Purpose::Delivery | Purpose::Both) {
        if let Some(d) = all.iter().find(|p| p.id == PresetId::Delivery) {
            presets.push(d.clone());
        }
    }
    if presets.is_empty() {
        return Err(inp(1));
    }
    let ctx = insert_context(app, input)?;
    let sessions = app.sessions();
    let mut s = sessions.create(
        &input.name,
        &input.photos,
        &template,
        presets,
        input.id_in_filename,
        ctx,
    )?;
    if let Ok(b) = app.bundle() {
        sessions.pin_reference(&mut s, &b)?;
    }
    sessions.save(&mut s)?;
    let v = view(app, &s);
    app.open_sessions.lock().unwrap().insert(s.id, s);
    Ok(v)
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn open_session(app: &App, id: &Uuid) -> Result<SessionView, Event> {
    // 無い・変わった・読めない写真の知らせ（第4章 11.4・11.6）は app-client の通しで画面へ渡す（進捗.md の行）
    let s = app.sessions().open(id)?.session;
    let v = view(app, &s);
    app.open_sessions.lock().unwrap().insert(*id, s);
    Ok(v)
}

fn with_session<T>(
    app: &App,
    id: &Uuid,
    f: impl FnOnce(&mut Session) -> Result<T, Event>,
) -> Result<T, Event> {
    let mut open = app.open_sessions.lock().unwrap();
    if !open.contains_key(id) {
        let s = app.sessions().open(id)?.session;
        open.insert(*id, s);
    }
    let s = open.get_mut(id).ok_or_else(|| crate::sto(14))?;
    f(s)
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn session_grid(app: &App, id: &Uuid) -> SessionSnapshot {
    app.sessions().snapshot(id)
}

/// 置き場の無い時の顕著さ（一様。モデルが無い端末でも配置は動く。段2設計）。
struct FlatSaliency;
impl SaliencyModel for FlatSaliency {
    fn saliency(&self, image: &core_image::image::Image) -> Result<ProbMap, Event> {
        let (w, h) = (image.width.clamp(1, 64), image.height.clamp(1, 64));
        Ok(ProbMap {
            width: w,
            height: h,
            values: vec![1.0 / (w * h) as f32; (w * h) as usize],
        })
    }
}

fn render_ctx<'a>(
    app: &'a App,
    fonts: &'a core_render::Fonts,
    lang: core_common::text::Lang,
) -> RenderCtx<'a> {
    RenderCtx {
        fonts,
        shaper: &core_render::HarfRustShaper,
        contrast: &core_render::Wcag,
        lang,
        assets_dir: app.templates().assets_dir(),
    }
}

/// 全部を自動で置き直す（第4章 7.2）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn auto_place_all(app: &App, id: &Uuid) -> Result<(), Event> {
    let fonts = app.fonts();
    let lang = app.lang();
    let saliency: Box<dyn SaliencyModel> = match &app.onnx {
        Some(o) => Box::new(U2netp::new(o.clone())),
        None => Box::new(FlatSaliency),
    };
    with_session(app, id, |s| {
        let ctx = render_ctx(app, &fonts, lang);
        let photos: Vec<u32> = s.photos.iter().map(|p| p.index).collect();
        let total = photos.len() as u32;
        // 全体で履歴の1段（第4章 10.2。core-work の段1設計 決め29）
        let ht = core_work::history::HistoryTarget::Session(*id);
        app.history
            .open(ht.clone(), &app.sessions().dir_of(id).join(LOG_FILE))?;
        app.events().progress("auto_place", 0, total, None);
        // 1枚ごとの進み（第1章 10.5）。取り消しの釦と裏の処理への移しは app-client の通しで（進捗.md の行）
        let r = Editor::auto_place_recorded(
            &ctx,
            s,
            &photos,
            saliency.as_ref(),
            &SimplePlacer,
            &app.history,
            &ht,
            &|p| app.events().progress("auto_place", p.done, p.total, p.eta),
            &core_common::progress::Cancel::new(),
        )?;
        app.sessions().autosave(s, &r.placed)?;
        app.events().emit(Ev::SaveState {
            session: s.id.to_string(),
            saved_at: crate::rfc3339(crate::now()),
            ok: true,
        });
        Ok(())
    })
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn bulk_edit(app: &App, id: &Uuid, photos: &[u32], op: &BulkOp) -> Result<(), Event> {
    let fonts = app.fonts();
    let lang = app.lang();
    let saliency: Option<Box<dyn SaliencyModel>> = app
        .onnx
        .as_ref()
        .map(|o| Box::new(U2netp::new(o.clone())) as Box<dyn SaliencyModel>);
    with_session(app, id, |s| {
        let ctx = render_ctx(app, &fonts, lang);
        let ht = core_work::history::HistoryTarget::Session(*id);
        app.history
            .open(ht.clone(), &app.sessions().dir_of(id).join(LOG_FILE))?;
        Editor::apply_bulk(
            &ctx,
            s,
            photos,
            op,
            &app.history,
            &ht,
            saliency.as_deref(),
            Some(&SimplePlacer),
        )?;
        app.sessions().autosave(s, photos)
    })
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn adopt_template_version(app: &App, id: &Uuid) -> Result<SessionView, Event> {
    let t = with_session(app, id, |s| app.templates().load(&s.template.source_id))?;
    // 取り込みは履歴の1段（第4章 10.2。core-work の段2設計 Y13）
    let ht = core_work::history::HistoryTarget::Session(*id);
    app.history
        .open(ht.clone(), &app.sessions().dir_of(id).join(LOG_FILE))?;
    with_session(app, id, |s| {
        Editor::adopt_template_version(s, &t, &app.history, &ht)?;
        app.sessions().save(s)?;
        Ok(view(app, s))
    })
}

fn deed_of(app: &App, scope: &PermittedScope, bundle: &core_ref::bundle::RefBundle) -> DeedTable {
    Deed::deed(scope, app.lang_code(), bundle).unwrap_or_default()
}

/// P1・P2 と A1〜A3 の「できること・できないこと」（第5章 2）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn get_scope_options(app: &App) -> Result<ScopeOptions, Event> {
    let bundle = app.bundle()?;
    let bases = [Base::P1, Base::P2]
        .into_iter()
        .map(|b| {
            let s = PermittedScope::new(b, &[]);
            let d = deed_of(app, &s, &bundle);
            ScopeOption {
                id: b.id().into(),
                deed: d.can,
                cannot: d.cannot,
            }
        })
        .collect();
    let addons = [Addon::A1, Addon::A2, Addon::A3]
        .into_iter()
        .map(|a| {
            let s = PermittedScope::new(Base::P2, &[a]);
            let d = deed_of(app, &s, &bundle);
            ScopeOption {
                id: a.id().into(),
                deed: d.can,
                cannot: d.cannot,
            }
        })
        .collect();
    Ok(ScopeOptions {
        bases,
        addons,
        countries: available_countries(app),
        current_countries: current_countries(app),
    })
}

/// 同封文書を用意している国（参照情報の `texts/country/<国>.<言語>.md`）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn available_countries(app: &App) -> Vec<String> {
    let Ok(b) = app.bundle() else {
        return Vec::new();
    };
    let mut v: Vec<String> = b
        .index
        .files
        .iter()
        .filter_map(|f| {
            f.path
                .strip_prefix("texts/country/")
                .and_then(|r| r.split('.').next())
                .map(|c| c.to_ascii_uppercase())
        })
        .collect();
    v.sort();
    v.dedup();
    v
}

pub fn current_countries(app: &App) -> Vec<String> {
    app.settings
        .get(COUNTRIES_KEY)
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn set_scope(
    app: &App,
    id: &Uuid,
    scope: &str,
    countries: &[String],
) -> Result<SessionView, Event> {
    let s = PermittedScope::parse(scope)?;
    app.settings.set(
        COUNTRIES_KEY,
        serde_json::to_value(countries).map_err(|_| inp(1))?,
    )?;
    with_session(app, id, |sess| {
        sess.rights = Some(s.clone());
        sess.stage = Stage::Rights;
        app.sessions().save(sess)?;
        Ok(view(app, sess))
    })
}

fn holder_of(app: &App, s: &Session) -> Result<Holder, Event> {
    let id = app
        .identity
        .current()
        .ok_or_else(|| Event::new(core_common::error::Category::AUT, 2))?;
    let party = |p: &Party| core_rights::enclosure::Party {
        handle: p.handle.clone(),
        notice_code: p.notice_code.clone(),
    };
    Ok(Holder {
        handle: id.handle.clone(),
        notice_code: id.notice_code.clone(),
        accounts: id
            .accounts
            .iter()
            .filter_map(|a| url::Url::parse(&a.url.canonical).ok())
            .collect(),
        grantor: s.inserts.grantor.as_ref().map(party),
        co_rights_holder: s.coholder.as_ref().map(party),
    })
}

fn pinned_bundle(app: &App, s: &Session) -> Result<core_ref::bundle::RefBundle, Event> {
    app.ref_store
        .pinned(s.reference.version)
        .or_else(|| app.ref_store.current())
        .ok_or_else(|| Event::new(core_common::error::Category::REF, 11))
}

fn build_enclosure(
    app: &App,
    s: &Session,
    scope: &PermittedScope,
    work_ids: &[WorkId],
) -> Result<Enclosure, Event> {
    let bundle = pinned_bundle(app, s)?;
    EnclosureBuilder::build(
        scope,
        &current_countries(app),
        &holder_of(app, s)?,
        &s.id,
        work_ids,
        &bundle,
    )
}

/// 同封文書の見本（名前と中身。第5章 3）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn preview_enclosure(app: &App, id: &Uuid) -> Result<Vec<(String, String)>, Event> {
    with_session(app, id, |s| {
        let scope = s.rights.clone().unwrap_or_else(PermittedScope::sns_default);
        let enc = build_enclosure(app, s, &scope, &[WorkId::random()])?;
        Ok(enc
            .files
            .iter()
            .map(|f| {
                (
                    f.name.clone(),
                    String::from_utf8_lossy(&f.bytes).into_owned(),
                )
            })
            .collect())
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct PrecheckView {
    pub issues: Vec<String>,
    pub stop20: bool,
    pub grant_revoked: bool,
    pub can_start: bool,
}

/// 書き出しの前の確かめ（第4章 12.2・14.5・16、第2章 3.4・5.4）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn precheck(app: &App, id: &Uuid, out_dir: Option<&Path>) -> Result<PrecheckView, Event> {
    let free = out_dir.and_then(|d| core_store::space::free_space(d).ok());
    with_session(app, id, |s| {
        let issues: Vec<Issue> = app.sessions().precheck(s, out_dir, free);
        let stop20 = app.identity.expiry_status() == ExpiryStatus::Stop20;
        let revoked = s
            .grant
            .map(|g| core_identity::grants::Grants::new(&app.identity).is_revoked(&g.to_string()))
            .unwrap_or(false);
        let blocking = issues
            .iter()
            .any(|i| matches!(i, Issue::NeedsFix(_) | Issue::NotEnoughSpace { .. }));
        Ok(PrecheckView {
            issues: issues.iter().map(|i| format!("{i:?}")).collect(),
            stop20,
            grant_revoked: revoked,
            can_start: !blocking && !stop20 && !revoked,
        })
    })
}

fn export_env(
    app: &App,
    lang: core_common::text::Lang,
    rights_fields: Option<core_rights::RightsFields>,
) -> Result<ExportEnv, Event> {
    let watermark = app
        .watermark
        .clone()
        .ok_or_else(|| Event::new(core_common::error::Category::SIG, 2))?;
    Ok(ExportEnv {
        paths: app.paths.clone(),
        chain: app.chain.clone(),
        work_index: app.work_index.clone(),
        identity: app.identity.clone(),
        keystore: app.keystore.clone(),
        watermark,
        color: core_image::color::default_engine(),
        color_engine_name: "moxcms".into(),
        fonts: app.fonts(),
        keep: Default::default(),
        app_version: app.app_version.clone(),
        pdq_threshold: 31,
        http: app.http(),
        tsa_set: super::cases::tsa_set(app, true),
        timestamps: app.timestamps.clone(),
        // 一括処理の ID は書き出しの1回ごとに作る（core-sign の段1設計 決め30。再開で同じ ID を使うのは待ち行列の配線の時）
        batch_id: uuid::Uuid::now_v7(),
        lang,
        rights_fields,
        known_roots: app.known_roots(),
        assets_dir: app.templates().assets_dir(),
    })
}

/// 一括の書き出し（第3章 8・9）。裏のスレッドで動き、進みを知らせる。続きからは済んだ分を飛ばす。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn start_export(app: &App, id: &Uuid, out_dir: &Path) -> Result<(), Event> {
    // C2PA署名の一括は開始の1回だけ OS の本人の確かめ（第2章 7.4。段1設計 決め35）
    crate::osbridge::os_verify(app, "export")?;
    // 第1章 10.5：同じ種類の長い処理は1つ（INP-022）
    if app
        .export_running
        .compare_exchange(
            false,
            true,
            std::sync::atomic::Ordering::AcqRel,
            std::sync::atomic::Ordering::Acquire,
        )
        .is_err()
    {
        return Err(inp(22));
    }
    Guard::allow(app, std::slice::from_ref(&out_dir.to_path_buf()));
    let pre = match precheck(app, id, Some(out_dir)) {
        Ok(p) => p,
        Err(e) => {
            app.export_running
                .store(false, std::sync::atomic::Ordering::Release);
            return Err(e);
        }
    };
    if !pre.can_start {
        app.export_running
            .store(false, std::sync::atomic::Ordering::Release);
        return Err(inp(1));
    }
    *app.cancel.lock().unwrap() = core_common::progress::Cancel::new();
    let app2 = app.arc();
    let id = *id;
    let out = out_dir.to_path_buf();
    std::thread::spawn(move || {
        // データの門の読みの鍵（控えの取り込みが待つ。core-backup の段1設計 決め41）
        let _gate = app2.data_gate.read().unwrap_or_else(|e| e.into_inner());
        if let Err(e) = run_export(&app2, &id, &out) {
            app2.events()
                .notice("notice.export_failed", Some(&e.number_text()), vec![]);
        }
        // 一括の終わり：作品の索引の写しを書く（core-store の段1設計 決め44）。書けなくても次に開く時に連鎖から
        // 畳み込むので、一括を失敗にしない
        if let Err(e) = app2.work_index.flush() {
            tracing::warn!(error_number = %e.number_text(), "works/index.json を書かずに続ける");
        }
        app2.export_running
            .store(false, std::sync::atomic::Ordering::Release);
    });
    Ok(())
}

fn run_export(app: &App, id: &Uuid, out_dir: &Path) -> Result<(), Event> {
    let sessions = app.sessions();
    let _lock = sessions.lock(id)?;
    let mut s = sessions.open(id)?.session;
    let lang = app.lang();
    let exists = |w: WorkId| app.work_index.lookup(w).ok().flatten().is_some();
    let items = Exporting::export_plan(&s, &exists);
    let date = crate::today();
    let date_str = format!(
        "{:04}{:02}{:02}",
        date.year(),
        u8::from(date.month()),
        date.day()
    );
    let planned = Naming::plan_names(out_dir, &s, &items, &date_str, &OsNameSanitizer)?;
    let scope = s.rights.clone().unwrap_or_else(PermittedScope::sns_default);
    let has_delivery = items.iter().any(|i| i.preset.is_delivery());
    let (enclosure, rights_fields) = if has_delivery {
        let bundle = pinned_bundle(app, &s)?;
        let work_ids: Vec<WorkId> = items
            .iter()
            .filter(|i| i.preset.is_delivery())
            .map(|i| i.work_id)
            .collect();
        let enc = build_enclosure(app, &s, &scope, &work_ids)?;
        let fields = RightsText::rights_fields(
            &scope,
            core_guidance::lang_code(lang),
            &holder_of(app, &s)?,
            None,
            date.year(),
            &bundle,
        )?;
        (Some(enc), Some(fields))
    } else {
        (None, None)
    };
    let env = export_env(app, lang, rights_fields)?;
    app.keystore.begin_batch()?;
    let total = items.len() as u32;
    let mut failures = Vec::new();
    let mut notes: Vec<ExportNoteView> = Vec::new();
    let mut delivery_rows: Vec<(u32, String, String, Option<String>)> = Vec::new();
    // 写真ごとの並列（第17稿 2.2、第4章 14.4。段1設計 28）：`parallelism` の数ずつ `std::thread::scope` で並行し、
    // 記録への書き込み（済みの印・自動の保存・同封の行）は束の境で1本に戻す。取り消しは束の境。
    // 1画素のバイト数は8ビットの RGBA で4、16ビットで8（第4章 14.4）。見出しだけ読む。読めなければ8
    let sizes: Vec<(u32, u32, u32)> = s
        .photos
        .iter()
        .map(|p| {
            let b = match core_image::Decoder::probe(Path::new(&p.path)) {
                Ok(h) if h.bit_depth <= 8 => 4,
                _ => 8,
            };
            (p.width, p.height, b)
        })
        .collect();
    let par = Exporting::parallelism(&sizes, None).max(1) as usize;
    let done = std::sync::atomic::AtomicU32::new(0);
    let mut start = 0usize;
    while start < items.len() {
        if app.cancel.lock().unwrap().is_requested() {
            break;
        }
        let end = (start + par).min(items.len());
        let results: Vec<(usize, Result<core_sign::exporter::Exported, ExportFailure>)> =
            std::thread::scope(|sc| {
                let handles: Vec<_> = (start..end)
                    .map(|k| {
                        let item = &items[k];
                        let planned = &planned[k];
                        let enc = if item.preset.is_delivery() {
                            enclosure.as_ref()
                        } else {
                            None
                        };
                        let (env, s, scope) = (&env, &s, &scope);
                        sc.spawn(move || {
                            let r = Exporter::export_one(
                                env,
                                &app.export_queue,
                                s,
                                item,
                                planned,
                                scope,
                                enc,
                            );
                            (k, r)
                        })
                    })
                    .collect();
                handles
                    .into_iter()
                    .map(|h| {
                        h.join().unwrap_or_else(|_| {
                            // スレッドの panic は異常検出（SIG-000）。原本と記録は無事（段14の前で止まる）
                            (
                                usize::MAX,
                                Err(ExportFailure {
                                    stage: ExportStage::Load,
                                    event: Event::new(core_common::error::Category::SIG, 0),
                                }),
                            )
                        })
                    })
                    .collect()
            });
        for (k, r) in results {
            let item = &items[if k == usize::MAX { start } else { k }];
            let i = if k == usize::MAX { start } else { k };
            // 進みは記録の書き込みの後に知らせる（`done == total` を見た側が結果を読める。2026-10-12 の競合）
            let n = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            match r {
                Ok(exported) => {
                    // 処理の一覧の知らせ（core-sign の段2設計 B1）
                    for n in &exported.notes {
                        notes.push(ExportNoteView {
                            session: *id,
                            photo: item.photo,
                            preset: format!("{:?}", item.preset),
                            key: n.key.clone(),
                        });
                    }
                    let data = exported.data;
                    Exporting::mark_exported(
                        &mut s,
                        item.photo,
                        &item.preset,
                        item.work_id,
                        &data.output.sha256,
                    );
                    if item.preset.is_delivery() {
                        delivery_rows.push((
                            planned[i].seq,
                            data.id.display.clone(),
                            data.output.original_name.clone(),
                            s.inserts.shoot.clone(),
                        ));
                    }
                    let _ = sessions.autosave(&mut s, &[item.photo]);
                }
                Err(f) => failures.push(ExportFailureView {
                    session: *id,
                    photo: item.photo,
                    preset: format!("{:?}", item.preset),
                    stage: format!("{:?}", f.stage),
                    number: f.event.number_text(),
                }),
            }
            app.events().progress("export", n, total, None);
        }
        start = end;
    }
    app.keystore.end_batch();
    if let Some(folder) = planned
        .iter()
        .find(|p| p.seq > 0)
        .and_then(|p| p.final_path.parent().map(|d| d.to_path_buf()))
    {
        if !delivery_rows.is_empty() {
            let _ = Naming::write_index(&folder, &delivery_rows);
            if let Some(enc) = &enclosure {
                for f in &enc.files {
                    let _ = core_common::atomic::replace_file(&folder.join(&f.name), &f.bytes);
                }
            }
        }
    }
    let all_done = s.photos.iter().all(|p| {
        s.export_presets.iter().all(|pr| p.exported(&pr.id))
            || p.status == core_work::model::PhotoStatus::Unreadable
    });
    if all_done && failures.is_empty() {
        s.stage = Stage::Exported;
    }
    sessions.save(&mut s)?;
    app.open_sessions.lock().unwrap().insert(*id, s);
    *app.export_failures.lock().unwrap() = failures;
    *app.export_notes.lock().unwrap() = notes;
    app.events().progress("export", total, total, None);
    app.os.notify("export", "export.done");
    Ok(())
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn cancel_export(app: &App) {
    app.cancel.lock().unwrap().request();
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn export_result(app: &App, id: &Uuid) -> Result<ExportResult, Event> {
    let s = app.sessions().open(id)?.session;
    let exported = Exporting::exported(&s)
        .into_iter()
        .map(|(photo, r)| (photo, format!("{:?}", r.preset), r.work_id))
        .collect();
    let mut dirs: Vec<PathBuf> = Vec::new();
    for p in &s.photos {
        for e in &p.exports {
            if let Some(w) = app.works.work(&e.work_id) {
                for loc in &w.data.output.locations {
                    let d = PathBuf::from(loc);
                    if !dirs.contains(&d) {
                        dirs.push(d);
                    }
                }
            }
        }
    }
    Ok(ExportResult {
        exported,
        failures: app
            .export_failures
            .lock()
            .unwrap()
            .iter()
            .filter(|f| &f.session == id)
            .cloned()
            .collect(),
        notes: app
            .export_notes
            .lock()
            .unwrap()
            .iter()
            .filter(|n| &n.session == id)
            .cloned()
            .collect(),
        pending_timestamps: app.works.pending_timestamps_count(),
        output_dirs: dirs,
        running: app
            .export_running
            .load(std::sync::atomic::Ordering::Acquire),
    })
}

/// 出力先ごとの C2PA署名の残り方（第3章 10.3）。真＝残る、偽＝消える、無し＝不明。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn platform_residual(app: &App, preset: &PresetId) -> Option<bool> {
    let pid = match preset {
        PresetId::X => "x",
        PresetId::Instagram => "instagram",
        PresetId::Weibo => "weibo",
        PresetId::Xiaohongshu => "xiaohongshu",
        PresetId::Pixiv => "pixiv",
        PresetId::Patreon => "patreon",
        PresetId::Delivery => return Some(true),
        PresetId::Custom(_) => return None,
    };
    app.bundle()
        .ok()?
        .platforms()
        .into_iter()
        .find(|r| r.id == pid)
        .and_then(|r| r.c2pa_survives)
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn open_output_folder(app: &App, dir: &Path) -> Result<(), Event> {
    let p = Guard::scope(app, dir)?;
    app.os.open_url(&format!("file://{}", p.to_string_lossy()))
}
