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
    /// 原本の指紋だけで書き出せない写真の案内の種類（`format`：RAW・HEIC・形式の分からない物、`cmyk`：CMYK の TIFF。
    /// 第3章 2、第10章 G-08 の R-3-1-1。段1設計 決め107）。
    #[serde(default)]
    pub unusable: Option<String>,
}

/// 見出しが原本の指紋だけの時の案内の種類（決め107）。
pub(crate) fn unusable_of(h: &core_image::header::Header) -> Option<&'static str> {
    use core_image::header::{ColorModel, InputKind};
    match (h.kind, h.color_model) {
        (InputKind::Decodable, _) => None,
        (InputKind::FingerprintOnly, ColorModel::Cmyk) => Some("cmyk"),
        (InputKind::FingerprintOnly, _) => Some("format"),
    }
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
    /// G-25 の「写真を開く」で作る作業（段を写真の選択にする。偽は G-08 の「次へ」で一括適用。第4章 11.2。
    /// 段1設計 決め70）。
    #[serde(default)]
    pub editing: bool,
    /// この作業の役割（第2章 2.3、G-08。無ければ署名の情報の役割。マニフェストの CAWG の役割になる。段1設計 決め92）。
    #[serde(default)]
    pub role: Option<core_identity::validator::Role>,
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
    /// 開いた時に記録の場所に無かった写真（選び直すか除く。第4章 11.6。段1設計 決め45）。
    pub missing: Vec<u32>,
    /// 中身が変わっていた写真（11.6 の2行目）。
    pub changed: Vec<u32>,
    /// 記録が読めず控えにも無かった写真（外した）。
    pub broken: Vec<u32>,
    /// work.json が読めず控えの版で開いた（その連番）。
    pub restored_from: Option<u32>,
    /// 読むだけで開いた（別の窓・別の処理が使用中の印を持つ。第4章 11.7。core-work の決め27）。
    pub read_only: bool,
    /// 作業に記録した書き出し先（無い作業は G-11 で選ぶ。第4章 11.2・15.2。段1設計 決め70）。
    pub dest: Option<PathBuf>,
    /// 同封文書を作る参照情報の版（作業が固定した版、固定の前は今の版。`pinned_bundle` と同じ道。第10章 4 の R-5-3-1。
    /// 段1設計 決め94）。
    pub reference_version: u32,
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
    /// 誤りの引数の字（読み戻しのどの確かめか等。core-sign の段1設計 決め57。段1設計 決め103）。
    #[serde(default)]
    pub detail: Option<String>,
}

/// 書き出しの失敗の行（段1設計 決め103）：誤りの引数の `Text` を「、」でつないで `detail` に。
pub fn failure_view(
    session: Uuid,
    photo: u32,
    preset: &PresetId,
    f: &core_sign::exporter::ExportFailure,
) -> ExportFailureView {
    let texts: Vec<String> = f
        .event
        .args
        .iter()
        .filter_map(|a| match a {
            core_common::error::Arg::Text(t) => Some(t.clone()),
            _ => None,
        })
        .collect();
    ExportFailureView {
        session,
        photo,
        preset: format!("{preset:?}"),
        stage: format!("{:?}", f.stage),
        number: f.event.number_text(),
        detail: (!texts.is_empty()).then(|| texts.join("、")),
    }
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
    /// 書き出した写真の番号・書き出しの型・識別番号（型の名は画面が付ける。段1設計 決め89）。
    pub exported: Vec<(u32, PresetId, String)>,
    pub failures: Vec<ExportFailureView>,
    /// 一括の終わりの書き（索引・配るファイル・作品の索引）の失敗の番号（写真に結び付かない。段2設計 DA4）。
    pub finish_failures: Vec<String>,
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
        missing: Vec::new(),
        changed: Vec::new(),
        broken: Vec::new(),
        restored_from: None,
        // 書き出しが動いている作業は読むだけ（第4章 11.7。段1設計 決め171）
        read_only: s.read_only || exporting(app, &s.id),
        dest: s.dest.clone(),
        reference_version: if s.reference.version > 0 {
            s.reference.version
        } else {
            app.ref_store.current_version()
        },
    }
}

/// G-08 で選べる写真のファイルの種類（拡張子。小文字）。フォルダーを広げる時も同じ並び（第4章 12.1。段1設計 決め52）。
pub const PHOTO_EXTS: [&str; 11] = [
    "jpg", "jpeg", "png", "tif", "tiff", "webp", "heic", "cr2", "nef", "arw", "dng",
];

/// 画面の写真の選びの絞り（`PHOTO_EXTS`。画面と中心で同じ並びを使う。段2設計 項17）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn photo_extensions() -> Vec<String> {
    PHOTO_EXTS.iter().map(|s| s.to_string()).collect()
}

/// フォルダーは直下の写真（`PHOTO_EXTS`。`.` で始まる物を除く）を名前の順に広げ、下のフォルダーは含めない
/// （前の書き出しのフォルダーを写真として拾わない。第4章 12.1。段1設計 決め52）。
fn expand_folder(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|f| f.is_file() && !crate::file_name(f).starts_with('.'))
        .filter(|f| {
            f.extension()
                .and_then(|x| x.to_str())
                .is_some_and(|x| PHOTO_EXTS.contains(&x.to_ascii_lowercase().as_str()))
        })
        .collect();
    v.sort();
    v
}

fn bad_probe(p: &Path, e: Event) -> PhotoProbe {
    PhotoProbe {
        path: p.to_path_buf(),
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
        unusable: None,
    }
}

/// 写真の確かめ（形式・大きさ・既存の C2PA署名）。同じ写真は SHA-256 で1度だけ。受けたパスは範囲を確かめ（選んだ・
/// 落とした物。第1章 6.2）、フォルダーは広げる（決め52）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn probe_photos(app: &App, paths: &[PathBuf]) -> Vec<PhotoProbe> {
    let mut targets: Vec<Result<PathBuf, PhotoProbe>> = Vec::new();
    for p in paths {
        match Guard::scope(app, p) {
            Err(e) => targets.push(Err(bad_probe(p, e))),
            Ok(_) if p.is_dir() => targets.extend(expand_folder(p).into_iter().map(Ok)),
            Ok(_) => targets.push(Ok(p.clone())),
        }
    }
    let mut seen: Vec<String> = Vec::new();
    let own_handle = app.identity.current().map(|i| i.handle);
    let known = app.known_roots();
    let watermark = app.watermark().ok();
    targets
        .into_iter()
        .filter_map(|t| {
            let p = match t {
                Ok(p) => p,
                Err(bad) => return Some(bad),
            };
            let p = &p;
            let probe = match core_image::Decoder::probe(p) {
                Ok(h) => h,
                Err(e) => return Some(bad_probe(p, e)),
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
                watermark.as_deref(),
                &known,
                own_handle.as_deref(),
            )
            .ok();
            let existing = insp
                .as_ref()
                .map(|i| i.existing)
                .unwrap_or(ExistingSignature::None);
            // 原本の指紋だけの写真は書き出せない（第3章 2。IMG-006。決め107）
            let unusable = unusable_of(&probe);
            Some(PhotoProbe {
                path: p.clone(),
                ok: unusable.is_none(),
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
                error: unusable.map(|_| "IMG-006".to_string()),
                unusable: unusable.map(str::to_string),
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
    // 作業の役割は入力の役割、無ければ署名の情報の役割（第2章 2.3。段1設計 決め92）
    let role = match input.role.unwrap_or(id.role) {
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

/// 作業の既定の書き出し先（最初の写真のフォルダーの親。第10章 10 の既定。写真は選んだ物なので、その親も選んだ物から
/// 決まる。段1設計 決め37）。親が無ければ無し。
pub(crate) fn default_dest(photos: &[PathBuf]) -> Option<PathBuf> {
    photos.first()?.parent()?.parent().map(Path::to_path_buf)
}

/// 書き出し先の範囲（第1章 6.2。段1設計 決め37・75）：選んだ物・アプリの場所・設定の書き出し先の下か、範囲を確かめた写真
/// から決まる既定（`default_dest`）と同じなら範囲に足して通す。それ以外は INP-020。作る・選び直す・始める命令が使う。
fn dest_in_scope(app: &App, dest: &Path, photos: &[PathBuf]) -> Result<PathBuf, Event> {
    if let Ok(p) = Guard::scope(app, dest) {
        return Ok(p);
    }
    let abs = std::path::absolute(dest).map_err(|_| inp(20))?;
    let same =
        default_dest(photos).is_some_and(|d| std::path::absolute(&d).ok() == Some(abs.clone()));
    if !same {
        return Err(inp(20));
    }
    Guard::allow(app, std::slice::from_ref(&abs));
    Ok(abs)
}

/// 書き出しの選びの確かめ（書き出し先・型・差し込みの文脈）。`create_session` と `configure_session` が使う
/// （1枚の書き出しだけ確かめが抜けないように。段2設計 項10・DC9）。`photos` は書き出し先の既定に使う写真。戻りの
/// 書き出し先（絶対のパス）は作業に記録する（段1設計 決め70）。
fn resolve_settings(
    app: &App,
    input: &CreateSessionInput,
    photos: &[PathBuf],
) -> Result<(Vec<ExportPreset>, InsertContext, PathBuf), Event> {
    let dest = match &input.dest {
        // 画面は既定（写真のフォルダーの親）も明示で送る（G-08 の `effectiveDest`。決め75）
        Some(d) => dest_in_scope(app, d, photos)?,
        None => {
            let d = default_dest(photos).ok_or_else(|| inp(24))?;
            Guard::allow(app, std::slice::from_ref(&d));
            std::path::absolute(&d).unwrap_or(d)
        }
    };
    let all = list_presets(app);
    let mut presets: Vec<ExportPreset> = Vec::new();
    if matches!(input.purpose, Purpose::Sns | Purpose::Both) {
        // 型を選ばなければ設定の既定の型（第10章 10。段2設計 項11）
        let wanted: Vec<PresetId> = if input.presets.is_empty() {
            vec![app
                .settings
                .get("export.default_preset")
                .and_then(|v| serde_json::from_value::<PresetId>(v).ok())
                .unwrap_or(PresetId::X)]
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
        return Err(inp(24));
    }
    Ok((presets, insert_context(app, input)?, dest))
}

/// 作業を作る（第4章 11）。参照情報の文言を固定する（第5章 4）。写真と書き出し先は範囲を確かめ（第1章 6.2）、書き出し先が
/// 無ければ既定（`default_dest`）を範囲に足す。既定も無ければ INP-024（画面は書き出し先を選ばせる。段2設計 DA2）。
/// 段（G-08 は一括適用、G-25 の「写真を開く」は写真の選択）と書き出し先を記録する（第4章 11.2。段1設計 決め70）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn create_session(app: &App, input: &CreateSessionInput) -> Result<SessionView, Event> {
    for p in &input.photos {
        Guard::scope(app, p)?;
    }
    let (presets, ctx, dest) = resolve_settings(app, input, &input.photos)?;
    let templates = app.templates();
    let template = templates.load(&input.template_id)?;
    let sessions = app.sessions();
    let mut s = sessions.create(
        &input.name,
        &input.photos,
        &template,
        presets,
        input.id_in_filename,
        ctx,
    )?;
    s.stage = if input.editing {
        Stage::Photos
    } else {
        Stage::Apply
    };
    s.dest = Some(dest);
    if let Ok(b) = app.bundle() {
        sessions.pin_reference(&mut s, &b)?;
    }
    sessions.save(&mut s)?;
    let v = view(app, &s);
    // 作った作業も表にある間は使用中の印を持つ（core-work の決め27。表にある作業は必ず印を持つ）
    if let Ok(l) = sessions.lock(&s.id) {
        app.open_locks.lock().unwrap().insert(s.id, l);
    }
    app.open_sessions.lock().unwrap().insert(s.id, s);
    Ok(v)
}

/// 1枚の書き出し（第10章 3.5 G-08）：G-08 の選び（用途・型・撮影の名前・番号の付け方・共同の権利者・承認書・
/// 書き出し先）を既にある作業に入れる。写真とテンプレートは替えない（段1設計 決め63、段2設計 項10）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn configure_session(
    app: &App,
    id: &Uuid,
    input: &CreateSessionInput,
) -> Result<SessionView, Event> {
    let photos: Vec<PathBuf> = with_session(app, id, |s| {
        Ok(s.photos.iter().map(|p| PathBuf::from(&p.path)).collect())
    })?;
    let (presets, ctx, dest) = resolve_settings(app, input, &photos)?;
    with_session(app, id, |s| {
        core_work::sessions::Sessions::writable(s)?;
        s.export_presets = presets;
        s.id_in_filename = input.id_in_filename;
        s.coholder = ctx.coholder.clone();
        s.grant = ctx.grant_id;
        s.inserts = ctx;
        // 写真と用途を選び終えたので一括適用へ。書き出し先は G-08 の選びに替える（段1設計 決め70、段2設計 DC14・DC16）
        s.stage = Stage::Apply;
        s.dest = Some(dest);
        app.sessions().save(s)?;
        Ok(view(app, s))
    })
}

/// 既定のテンプレート（第10章 10。段1設計 決め64、段2設計 項11）：設定のテンプレートが有ればそれ、無ければ最後に
/// 使った物（並べ替えの順と別に `last_used_at`。初回は「名前だけ」。core-work の WA8）、無ければ一覧の先頭。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn default_template_id(app: &App) -> Option<Uuid> {
    let templates = app.templates();
    let list = templates.list();
    if let Some(id) = app
        .settings
        .get("export.default_template")
        .and_then(|v| v.as_str().and_then(|s| Uuid::parse_str(s).ok()))
    {
        if list.iter().any(|t| t.id == id) {
            return Some(id);
        }
    }
    list.iter()
        .filter_map(|t| templates.local(&t.id).last_used_at.map(|u| (u, t.id)))
        .max()
        .map(|(_, id)| id)
        .or_else(|| list.first().map(|t| t.id))
}

/// 自前の型の長辺の上限（JPEG の寸法の上限。ITU-T T.81 の16ビットの寸法）。
const MAX_LONG_EDGE: u32 = 65_535;

/// 自分で決める型（第4章 14.1、第10章 10。段1設計 決め65、段2設計 項12）。戻りは型の一覧（`list_presets`）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn save_custom_preset(app: &App, preset: &ExportPreset) -> Result<Vec<ExportPreset>, Event> {
    let PresetId::Custom(name) = &preset.id else {
        return Err(inp(24));
    };
    let name = name.trim();
    const BUILTIN: &[&str] = &[
        "x",
        "instagram",
        "weibo",
        "xiaohongshu",
        "pixiv",
        "patreon",
        "delivery",
    ];
    if name.is_empty() || BUILTIN.iter().any(|b| b.eq_ignore_ascii_case(name)) {
        return Err(inp(24));
    }
    if preset
        .long_edge
        .is_some_and(|e| e == 0 || e > MAX_LONG_EDGE)
        || preset.format.is_none()
    {
        return Err(inp(24));
    }
    let mut custom: Vec<ExportPreset> = app
        .settings
        .get(PRESETS_KEY)
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    if custom
        .iter()
        .any(|p| matches!(&p.id, PresetId::Custom(n) if n.trim().eq_ignore_ascii_case(name)))
    {
        return Err(inp(24));
    }
    custom.push(ExportPreset {
        id: PresetId::Custom(name.to_string()),
        long_edge: preset.long_edge,
        width: None,
        format: preset.format,
        max_bytes: None,
        aspect_range: None,
        ..preset.clone()
    });
    app.settings.set(
        PRESETS_KEY,
        serde_json::to_value(&custom).map_err(|_| inp(24))?,
    )?;
    Ok(list_presets(app))
}

/// 作業を開く（使用中の印を取り、取れなければ読むだけ。第4章 11.7。core-work の決め27）。読めるようになった写真は
/// 自動配置で置き直す（第4章 12.2。core-work の Y9。読むだけでは書かない。段1設計 決め45）。
pub(crate) fn open_fresh(app: &App, id: &Uuid) -> Result<core_work::sessions::Opened, Event> {
    // 書き出しが動いている作業は、写真のファイルを確かめず何も書かない読み方で開く（`Sessions::open` は確かめで触れた写真の
    // 記録を書くため。欠け等は終わった後に開く時に確かめる。第4章 11.7。段1設計 決め171、段2設計 IB5 の改め）
    let mut o = if exporting(app, id) {
        core_work::sessions::Opened {
            session: app.sessions().load(id)?,
            missing: Vec::new(),
            changed: Vec::new(),
            readable_again: Vec::new(),
            broken: Vec::new(),
            restored_from: None,
        }
    } else {
        app.sessions().open(id)?
    };
    // 記録の書き出し先は記録する時に範囲を確かめた物か写真の既定なので、読めた後に範囲に足す（再起動の後の続きから。
    // 作業を読むのはここだけで、`open_session` と `with_session` の両方が通る。段1設計 決め70、段2設計 AU16・DC15）
    if let Some(d) = &o.session.dest {
        Guard::allow(app, std::slice::from_ref(d));
    }
    {
        let mut locks = app.open_locks.lock().unwrap();
        if !locks.contains_key(id) {
            match app.sessions().lock(id) {
                Ok(l) => {
                    locks.insert(*id, l);
                }
                Err(_) => o.session.read_only = true,
            }
        }
    }
    // 書き出しが動いている作業には書かない（終われば次に開く時に置く。第4章 11.7。段1設計 決め171、段2設計 IB5）
    if !o.readable_again.is_empty() && !o.session.read_only && !exporting(app, id) {
        let again = o.readable_again.clone();
        // 読めるようになった写真の最初の配置は段にしない（段1設計 決め87）
        if let Err(e) = place_unrecorded(app, &mut o.session, &again) {
            tracing::warn!(error_number = %e.number_text(), "place readable photos");
        }
    }
    Ok(o)
}

/// 開いている作業の使用中の印は表が持つので取り直さない（取り直すと自分の印に当たる。core-work の決め27）。開いて
/// いなければ取る（書き出し・作業の削除）。
pub(crate) fn session_lock_for(
    app: &App,
    id: &Uuid,
) -> Result<Option<core_store::session_lock::SessionLock>, Event> {
    if app.open_locks.lock().unwrap().contains_key(id) {
        return Ok(None);
    }
    app.sessions().lock(id).map(Some)
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn open_session(app: &App, id: &Uuid) -> Result<SessionView, Event> {
    // 表にあればそれを使う（同じ App で2度開いても自分の印に当たらない。段2設計 DA5）。欠けは写真のファイルの
    // 有無から引き直す（G-25 から戻っても選び直しの道を残す。段1設計 決め57）
    if let Some(s) = app.open_sessions.lock().unwrap().get(id) {
        let mut v = view(app, s);
        v.missing = s
            .photos
            .iter()
            .filter(|p| !std::path::Path::new(&p.path).exists())
            .map(|p| p.index)
            .collect();
        return Ok(v);
    }
    // 無い・変わった・読めない写真と控えの版で開いた事を画面へ渡す（第4章 11.4・11.6。段1設計 決め45）
    let o = open_fresh(app, id)?;
    let mut v = view(app, &o.session);
    v.missing = o.missing;
    v.changed = o.changed;
    v.broken = o.broken;
    v.restored_from = o.restored_from;
    app.open_sessions.lock().unwrap().insert(*id, o.session);
    Ok(v)
}

/// 作業の書き出しが動いているか（`session_ops`。錠は短く持つ。段1設計 決め171）。
pub(crate) fn exporting(app: &App, id: &Uuid) -> bool {
    app.session_ops.lock().unwrap().get(id) == Some(&crate::LongOp::Export)
}

pub(crate) fn with_session<T>(
    app: &App,
    id: &Uuid,
    f: impl FnOnce(&mut Session) -> Result<T, Event>,
) -> Result<T, Event> {
    // 書き出しが動いている作業は、この呼びの間だけ読むだけにする（書く口は core-work の `writable` で STO-016。写しに印を
    // 残さないので、書き出しが終われば次の呼びは書ける。第4章 11.7。段1設計 決め171）。`session_ops` の錠は表の錠の前に放す
    let exporting = exporting(app, id);
    let mut open = app.open_sessions.lock().unwrap();
    if !open.contains_key(id) {
        let o = open_fresh(app, id)?;
        open.insert(*id, o.session);
    }
    let s = open.get_mut(id).ok_or_else(|| crate::sto(14))?;
    if exporting && !s.read_only {
        s.read_only = true;
        let r = f(s);
        s.read_only = false;
        return r;
    }
    f(s)
}

/// 写真の場所の選び直し（第4章 11.6 の1行目。SHA-256 が記録と同じ時だけ。core-work の決め20）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn relink_photo(app: &App, id: &Uuid, index: u32, file: &Path) -> Result<(), Event> {
    Guard::scope(app, file)?;
    with_session(app, id, |s| app.sessions().relink_photo(s, index, file))
}

/// フォルダーの中の写真を SHA-256 でまとめて探して選び直す（第4章 11.6）。戻りは選び直した写真の番号。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn relink_folder(app: &App, id: &Uuid, folder: &Path) -> Result<Vec<u32>, Event> {
    Guard::scope(app, folder)?;
    with_session(app, id, |s| app.sessions().relink_folder(s, folder))
}

/// 写真を作業から除く（第4章 11.6 の3行目）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn remove_photo(app: &App, id: &Uuid, index: u32) -> Result<(), Event> {
    with_session(app, id, |s| app.sessions().remove_photo(s, index))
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
    // 自動配置は種類ごとに1つ（第1章 10.5。INP-022）で取り消せる（core-work の Y。段1設計 決め38）
    let _running = crate::RunFlag::take(&app.auto_place_running).ok_or_else(|| inp(22))?;
    // 同じ作業の書き出しが動いている間は置かない（段1設計 決め170）
    let _claim =
        crate::SessionClaim::take(app, id, crate::LongOp::AutoPlace).ok_or_else(|| inp(22))?;
    let cancel = core_common::progress::Cancel::new();
    *app.auto_place_cancel.lock().unwrap() = cancel.clone();
    with_session(app, id, |s| {
        let photos: Vec<u32> = s.photos.iter().map(|p| p.index).collect();
        app.events()
            .progress("auto_place", 0, photos.len() as u32, None);
        // 1枚ごとの進みと取り消し（第1章 10.5。取り消した時は置いた分だけが1段に残る。core-work の決め29）
        place_photos(
            app,
            s,
            &photos,
            &|p| app.events().progress("auto_place", p.done, p.total, p.eta),
            &cancel,
        )?;
        app.events().save_state(&s.id.to_string(), &Ok(()));
        Ok(())
    })
}

/// 最初の自動配置（第4章 7.2 の「時間」の1〜3・5。段1設計 決め86、core-work の決め50）：作業の置く前の写真を、並行の数
/// （14.4）の枚数ずつ作業の錠の外で顕著性を求め、束ごとに錠を短く取って置く前の写真だけに置いて自動保存し、保存の知らせを
/// 出す（画面は置けた写真から格子に描く）。履歴の段にしない。「自動で置き直す」と同じ印で種類ごとに1つ（INP-022）、
/// 取り消しは束の境。戻りは置いた写真の数（置く前が無ければ0）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn place_pending(app: &App, id: &Uuid) -> Result<u32, Event> {
    let _running = crate::RunFlag::take(&app.auto_place_running).ok_or_else(|| inp(22))?;
    // 同じ作業の書き出しが動いている間は置かない（段1設計 決め170）
    let _claim =
        crate::SessionClaim::take(app, id, crate::LongOp::AutoPlace).ok_or_else(|| inp(22))?;
    let cancel = core_common::progress::Cancel::new();
    *app.auto_place_cancel.lock().unwrap() = cancel.clone();
    // 作業の錠は置く前の写真の記録を写す間だけ（見出しを読む並行の数の見積もりは錠の外）
    let todo: Vec<core_work::model::Photo> = with_session(app, id, |s| {
        core_work::sessions::Sessions::writable(s)?;
        Ok(s.photos
            .iter()
            .filter(|p| p.status == core_work::model::PhotoStatus::Pending)
            .cloned()
            .collect())
    })?;
    if todo.is_empty() {
        return Ok(0);
    }
    let par = Editor::parallelism_for(&todo.iter().collect::<Vec<_>>());
    let fonts = app.fonts();
    let lang = app.lang();
    let saliency = saliency_model(app);
    let ctx = render_ctx(app, &fonts, lang);
    let photos: Vec<(u32, PathBuf)> = todo
        .iter()
        .map(|p| (p.index, PathBuf::from(&p.path)))
        .collect();
    let total = photos.len() as u32;
    let started = std::time::Instant::now();
    let mut done = 0u32;
    let mut placed = 0u32;
    app.events().progress("auto_place", 0, total, None);
    for chunk in photos.chunks(par) {
        if cancel.is_requested() {
            break;
        }
        let base = done;
        let report = |n: u32| {
            let d = base + n;
            let eta = (d < total).then(|| {
                let per = started.elapsed().as_secs_f64() / d.max(1) as f64;
                (per * (total - d) as f64).ceil() as u64
            });
            app.events().progress("auto_place", d, total, eta);
        };
        let prepared = Editor::prepare_batch(chunk, saliency.as_ref(), par, &cancel, &report);
        done += chunk.len() as u32;
        let changed = with_session(app, id, |s| {
            let changed = Editor::place_prepared(&ctx, s, prepared, &SimplePlacer, true);
            app.sessions().autosave(s, &changed)?;
            Ok(changed)
        })?;
        placed += changed.len() as u32;
        app.events().save_state(&id.to_string(), &Ok(()));
    }
    app.events().progress("auto_place", total, total, None);
    Ok(placed)
}

/// 顕著性のモデル（u2netp。モデルが無い端末では一様。段2設計）。
fn saliency_model(app: &App) -> Box<dyn SaliencyModel> {
    match &app.onnx {
        Some(o) => Box::new(U2netp::new(o.clone())),
        None => Box::new(FlatSaliency),
    }
}

/// 開く時に読めるようになった写真を、履歴の段にしない置き方で置き、置いた写真と読めなくなった写真を自動保存する
/// （その写真の最初の配置。第4章 7.2 の「時間」の5、12.2。段1設計 決め87）。戻りは置いた写真の番号。
fn place_unrecorded(app: &App, s: &mut Session, photos: &[u32]) -> Result<Vec<u32>, Event> {
    let fonts = app.fonts();
    let lang = app.lang();
    let saliency = saliency_model(app);
    let ctx = render_ctx(app, &fonts, lang);
    let chosen: Vec<&core_work::model::Photo> = s
        .photos
        .iter()
        .filter(|p| photos.contains(&p.index))
        .collect();
    let par = Editor::parallelism_for(&chosen);
    let r = Editor::auto_place(
        &ctx,
        s,
        photos,
        saliency.as_ref(),
        &SimplePlacer,
        par,
        &|_| {},
        &Default::default(),
    )?;
    let changed: Vec<u32> = s
        .photos
        .iter()
        .filter(|p| {
            photos.contains(&p.index)
                && (r.placed.contains(&p.index)
                    || p.status == core_work::model::PhotoStatus::Unreadable)
        })
        .map(|p| p.index)
        .collect();
    app.sessions().autosave(s, &changed)?;
    Ok(r.placed)
}

/// 写真を絞って自動配置し、履歴の1段に残して自動保存する（第4章 7.2・10.2。利用者が選ぶ全部の置き直し。core-work の
/// 段1設計 決め29・Y9）。戻りは置いた写真の番号。
fn place_photos(
    app: &App,
    s: &mut Session,
    photos: &[u32],
    progress: &(dyn Fn(core_common::progress::Progress) + Sync),
    cancel: &core_common::progress::Cancel,
) -> Result<Vec<u32>, Event> {
    let fonts = app.fonts();
    let lang = app.lang();
    let saliency = saliency_model(app);
    let ctx = render_ctx(app, &fonts, lang);
    let ht = core_work::history::HistoryTarget::Session(s.id);
    app.history
        .open(ht.clone(), &app.sessions().dir_of(&s.id).join(LOG_FILE))?;
    // 写真ごとに並べて求める（第4章 7.2 の「時間」の4。core-work の決め51）
    let chosen: Vec<&core_work::model::Photo> = s
        .photos
        .iter()
        .filter(|p| photos.contains(&p.index))
        .collect();
    let par = Editor::parallelism_for(&chosen);
    let r = Editor::auto_place_recorded(
        &ctx,
        s,
        photos,
        saliency.as_ref(),
        &SimplePlacer,
        &app.history,
        &ht,
        par,
        progress,
        cancel,
    )?;
    app.sessions().autosave(s, &r.placed)?;
    Ok(r.placed)
}

/// 動いている自動配置を取り消す（第1章 10.5。段1設計 決め38）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn cancel_auto_place(app: &App) {
    app.auto_place_cancel.lock().unwrap().request();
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
    // 国の文書は `texts/country.{国}.{言語}.md`（core-ref の bundle.rs の `text`、同封文書も名 `country.{国}` で引く。
    // 段1設計 決め174。前は `texts/country/` で絞り、一覧がいつも空だった）
    let mut v: Vec<String> = b
        .index
        .files
        .iter()
        .filter_map(|f| {
            f.path
                .strip_prefix("texts/country.")
                .and_then(|r| r.split('.').next())
                .filter(|c| !c.is_empty())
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
        serde_json::to_value(countries).map_err(|_| crate::sto(6))?,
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

/// 書き出しの前の確かめの知らせ1つ（第4章 12.2、第10章 G-11。段1設計 決め88）。`kind` は core-work の `Issue` の種類の
/// 名（画面の文言の鍵 `g11.issue.<kind>`）、`photos` は写真の番号、`preset` は縦横比の範囲の外の書き出しの型。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct PrecheckIssue {
    pub kind: String,
    pub photos: Vec<u32>,
    pub preset: Option<String>,
}

impl PrecheckIssue {
    fn of(i: &core_work::sessions::Issue) -> PrecheckIssue {
        use core_work::sessions::Issue as I;
        let (kind, photos, preset) = match i {
            I::Pending(v) => ("Pending", v.clone(), None),
            I::MissingGlyph(v) => ("MissingGlyph", v.clone(), None),
            I::NeedsFix(v) => ("NeedsFix", v.clone(), None),
            I::Unreadable(v) => ("Unreadable", v.clone(), None),
            I::Reposition(v) => ("Reposition", v.clone(), None),
            I::AspectOutOfRange(p, v) => (
                "AspectOutOfRange",
                v.clone(),
                serde_json::to_value(p)
                    .ok()
                    .and_then(|x| x.as_str().map(str::to_string)),
            ),
            I::NotEnoughSpace { .. } => ("NotEnoughSpace", Vec::new(), None),
            I::SameFolderAsOriginal => ("SameFolderAsOriginal", Vec::new(), None),
        };
        PrecheckIssue {
            kind: kind.to_string(),
            photos,
            preset,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct PrecheckView {
    pub issues: Vec<PrecheckIssue>,
    pub stop20: bool,
    pub grant_revoked: bool,
    /// 作業の承認書に合わない写真の番号（その写真は書き出さない。第2章 5.4。段1設計 決め39・AT10）。
    pub grant_mismatch: Vec<u32>,
    pub can_start: bool,
    /// 始めない理由の番号（`can_start` が偽の時。段2設計 項4 (c)・項18）。
    pub refuse: Option<String>,
}

/// 承認書の発行者の個人のルートの指紋（16進。core-store の `root_fingerprint`。読めなければ無し）。
pub(crate) fn issuer_fingerprint(d: &core_identity::grants::Document) -> Option<String> {
    use base64::Engine as _;
    let der = base64::engine::general_purpose::STANDARD
        .decode(&d.issuer.root_cert)
        .ok()?;
    core_store::jws::root_fingerprint(&der)
        .ok()
        .map(|f| core_common::hash::hex(&f))
}

/// 書き出しの前の確かめ（第4章 12.2・14.5・16、第2章 3.4・5.4）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn precheck(app: &App, id: &Uuid, out_dir: Option<&Path>) -> Result<PrecheckView, Event> {
    Ok(precheck_inner(app, id, out_dir)?.0)
}

/// 前の確かめの本体。始めない時はその理由の番号も返す：開始の時の取り消しと全部の写真が合わない承認書 → SIG-008、
/// 20年 → AUT-010、空き → STO-006、原本と同じフォルダー → INP-027（段2設計 項4 (c)・項18）。要手直しと置く前は止めずに
/// 知らせる（第4章 12.2。段1設計 決め88）。
fn precheck_inner(
    app: &App,
    id: &Uuid,
    out_dir: Option<&Path>,
) -> Result<(PrecheckView, Option<Event>), Event> {
    use core_common::error::Category;
    let free = out_dir.and_then(|d| core_store::space::free_space(d).ok());
    with_session(app, id, |s| {
        let mut issues: Vec<Issue> = app.sessions().precheck(s, out_dir, free);
        // 字の無い写真（第4章 3.4。要手直しの写真を組み直して見る。止める理由にはしない。段1設計 決め90）
        let fonts = app.fonts();
        let glyphs = Editor::missing_glyph_photos(&render_ctx(app, &fonts, app.lang()), s);
        if !glyphs.is_empty() {
            let at = issues
                .iter()
                .position(|i| matches!(i, Issue::NeedsFix(_)))
                .unwrap_or(issues.len());
            issues.insert(at, Issue::MissingGlyph(glyphs));
        }
        let stop20 = app.identity.expiry_status() == ExpiryStatus::Stop20;
        let grants = core_identity::grants::Grants::new(&app.identity);
        let readable: Vec<&core_work::model::Photo> = s
            .photos
            .iter()
            .filter(|p| p.status != core_work::model::PhotoStatus::Unreadable)
            .collect();
        let (revoked, mismatch) = match s.grant {
            None => (false, Vec::new()),
            Some(g) => {
                let gid = g.to_string();
                let issuer = grants.by_id(&gid).and_then(|d| issuer_fingerprint(&d));
                let shoot = s.inserts.shoot.clone().unwrap_or_default();
                // 写真ごとの比べ（撮影日の違う物ごとに1回。段2設計 DA3）
                let mut seen: std::collections::BTreeMap<Option<time::Date>, bool> =
                    std::collections::BTreeMap::new();
                let mismatch = readable
                    .iter()
                    .filter(|p| {
                        let day = p
                            .taken_at
                            .as_deref()
                            .and_then(core_identity::grants::shot_day);
                        !*seen.entry(day).or_insert_with(|| {
                            issuer
                                .as_deref()
                                .is_some_and(|i| grants.fits(&gid, i, &shoot, day))
                        })
                    })
                    .map(|p| p.index)
                    .collect::<Vec<u32>>();
                (grants.is_revoked(&gid), mismatch)
            }
        };
        let all_mismatch =
            s.grant.is_some() && !readable.is_empty() && mismatch.len() == readable.len();
        let has = |f: fn(&Issue) -> bool| issues.iter().any(f);
        let refuse = if revoked || all_mismatch {
            Some(Event::new(Category::SIG, 8))
        } else if stop20 {
            Some(Event::new(Category::AUT, 10))
        } else if has(|i| matches!(i, Issue::NotEnoughSpace { .. })) {
            Some(crate::sto(6))
        } else if has(|i| matches!(i, Issue::SameFolderAsOriginal)) {
            // 要手直しは止めずに知らせる（第4章 12.2「書き出しは止めない。利用者が選ぶ」。段1設計 決め88 で決め53 を改め、
            // INP-026 は退役）
            Some(inp(27))
        } else {
            None
        };
        Ok((
            PrecheckView {
                issues: issues.iter().map(PrecheckIssue::of).collect(),
                stop20,
                grant_revoked: revoked,
                grant_mismatch: mismatch,
                can_start: refuse.is_none(),
                refuse: refuse.as_ref().map(|e| e.number_text()),
            },
            refuse,
        ))
    })
}

/// 撮影情報の除去で残す項目（第3章 8.4「残す（利用者が切れる）」、第10章 10。段1設計 決め123）。設定が無い・形が違う時は残す。
pub(crate) fn keep_fields(app: &App) -> core_image::metadata::KeepFields {
    let on = |key: &str| {
        app.settings
            .get(key)
            .and_then(|v| v.as_bool())
            .unwrap_or(true)
    };
    core_image::metadata::KeepFields {
        date_time: on("export.keep_capture_date"),
        camera_model: on("export.keep_camera_model"),
    }
}

fn export_env(
    app: &App,
    lang: core_common::text::Lang,
    rights_fields: Option<core_rights::RightsFields>,
) -> Result<ExportEnv, Event> {
    // 透かしは一括の間だけ持つ。照合に通らなければ起動の報告と同じ番号で断る（SIG-003。段1設計 決め41）
    let watermark = app.watermark()?;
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
        keep: keep_fields(app),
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
    // 書き出し先の範囲（選んだ物・設定の書き出し先、または作業の既定。再起動の後の続きは既定で通る。段1設計 決め37）
    if Guard::scope(app, out_dir).is_err() {
        let photos = with_session(app, id, |s| {
            Ok(s.photos
                .iter()
                .map(|p| PathBuf::from(&p.path))
                .collect::<Vec<_>>())
        })?;
        dest_in_scope(app, out_dir, &photos)?;
    }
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
    // 同じ作業の自動配置が動いている間は始めない（同じ作業の写真の記録を2つの処理が書く。第4章 7.2 の「時間」の3。
    // 別の作業の配置とは並べて動かせる。第1章 10.5。段1設計 決め170）
    if !crate::claim_session(app, id, crate::LongOp::Export) {
        app.export_running
            .store(false, std::sync::atomic::Ordering::Release);
        return Err(inp(22));
    }
    let refuse = match precheck_inner(app, id, Some(out_dir)) {
        Ok((_, refuse)) => refuse,
        Err(e) => Some(e),
    };
    if let Some(e) = refuse {
        crate::release_session(app, id);
        app.export_running
            .store(false, std::sync::atomic::Ordering::Release);
        return Err(e);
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
            tracing::warn!(error_number = %e.number_text(), "continue without writing works/index.json");
        }
        crate::release_session(&app2, &id);
        app2.export_running
            .store(false, std::sync::atomic::Ordering::Release);
    });
    Ok(())
}

fn run_export(app: &App, id: &Uuid, out_dir: &Path) -> Result<(), Event> {
    let sessions = app.sessions();
    // 開いている作業なら表の印を使う（取り直さない。core-work の決め27）。取った印は終わりに作業と一緒に表へ移す
    let lock = session_lock_for(app, id)?;
    let mut s = sessions.open(id)?.session;
    let lang = app.lang();
    let exists = |w: WorkId| app.work_index.lookup(w).ok().flatten().is_some();
    // 番号の出どころは App（本番は OS の乱数。L1 の試験は種を選べる。段1設計 決め132）
    let items = Exporting::export_plan(&s, &exists, &mut || app.work_ids.next());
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
                Err(f) => failures.push(failure_view(*id, item.photo, &item.preset, &f)),
            }
            app.events().progress("export", n, total, None);
        }
        start = end;
    }
    app.keystore.end_batch();
    // 一括の終わりの書き（索引・配るファイル・作品の索引）の失敗は、写真の失敗と分けて結果と知らせに出す（段2設計 項4・DA4）
    let mut finish: Vec<String> = Vec::new();
    if let Some(folder) = planned
        .iter()
        .find(|p| p.seq > 0)
        .and_then(|p| p.final_path.parent().map(|d| d.to_path_buf()))
    {
        if !delivery_rows.is_empty() {
            if let Err(e) = Naming::write_index(&folder, &delivery_rows) {
                finish.push(e.number_text());
            }
            if let Some(enc) = &enclosure {
                for f in &enc.files {
                    if core_common::atomic::replace_file(&folder.join(&f.name), &f.bytes).is_err() {
                        finish.push(crate::sto(6).number_text());
                    }
                }
            }
        }
    }
    // 一括の終わりに作品の索引を書く（`add` は記憶だけ。core-store の決め34〜46）
    if let Err(e) = app.work_index.flush() {
        finish.push(e.number_text());
    }
    if let Some(first) = finish.first() {
        app.events()
            .notice("notice.export_finish_failed", Some(first), vec![]);
    }
    {
        let mut ff = app.export_finish_failures.lock().unwrap();
        ff.retain(|(sid, _)| sid != id);
        ff.extend(finish.into_iter().map(|n| (*id, n)));
    }
    let all_done = s.photos.iter().all(|p| {
        s.export_presets.iter().all(|pr| p.exported(&pr.id))
            || p.status == core_work::model::PhotoStatus::Unreadable
    });
    if all_done && failures.is_empty() {
        s.stage = Stage::Exported;
    }
    sessions.save(&mut s)?;
    if let Some(l) = lock {
        app.open_locks.lock().unwrap().insert(*id, l);
    }
    app.open_sessions.lock().unwrap().insert(*id, s);
    *app.export_failures.lock().unwrap() = failures;
    *app.export_notes.lock().unwrap() = notes;
    app.events().progress("export", total, total, None);
    crate::osbridge::notify_text(app, "export");
    Ok(())
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn cancel_export(app: &App) {
    app.cancel.lock().unwrap().request();
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn export_result(app: &App, id: &Uuid) -> Result<ExportResult, Event> {
    export_result_after(app, id, &|| {})
}

/// `export_result` の本体。`between` は試験だけが使う口（読みの間に書き出しの終わりを差し込む。段1設計 決め176）。
pub(crate) fn export_result_after(
    app: &App,
    id: &Uuid,
    between: &dyn Fn(),
) -> Result<ExportResult, Event> {
    // 走りの印を先に読む（Acquire）。偽を読めば、書き出しの糸が印を下ろす前（Release）に書いた済みの印・失敗・注記は全部
    // この後の読みに入る。記録を先に読むと、読んだ後に終わった書き出しの下ろした印と古い記録が1つの答えになり、G-11 は
    // 問い合わせを止めて古い数を出し続けた（段1設計 決め176）
    let running = app
        .export_running
        .load(std::sync::atomic::Ordering::Acquire);
    between();
    // 読むだけ（G-11 が書き出しの間に呼び続ける。`Sessions::open` は触れた写真の記録を書くので、書き出しの済みの印を古い
    // 記録で上書きし得る。段1設計 決め171、段2設計 IB6）
    let s = app.sessions().load(id)?;
    let exported = Exporting::exported(&s)
        .into_iter()
        .map(|(photo, r)| (photo, r.preset, r.work_id))
        .collect();
    let mut dirs: Vec<PathBuf> = Vec::new();
    for p in &s.photos {
        for e in &p.exports {
            if let Some(w) = app.works.work(&e.work_id) {
                // 訂正の後の出力の場所（開く命令が許す場所と同じ並び。段1設計 決め84）
                for d in super::works::output_locations(&w) {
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
        finish_failures: app
            .export_finish_failures
            .lock()
            .unwrap()
            .iter()
            .filter(|(sid, _)| sid == id)
            .map(|(_, n)| n.clone())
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
        running,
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
    // 作品データの出力の場所（訂正の行で足した場所も）か、範囲に通る場所だけを OS へ渡す（`file://` を開くので、記録に
    // 無い場所を開かない。再起動の後も過去の作品の場所は開ける。段2設計 項2）
    // 記録した場所かは作品の要約から（連鎖の行を読まない。段1設計 決め80 (d)）
    let abs = std::path::absolute(dir).map_err(|_| inp(20))?;
    let recorded = app.works.is_output_location(&abs);
    let p = if recorded {
        abs
    } else {
        Guard::scope(app, dir)?
    };
    app.os.open_url(&format!("file://{}", p.to_string_lossy()))
}
