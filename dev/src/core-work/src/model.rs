// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 記録の形（第4章 15.1・15.2。段1設計 1・5）。`Block`・`Layer`・書式は core-render の型。

use std::collections::BTreeMap;

use core_common::ids::WorkId;
use core_render::snapshot::{Block, Layer};
use core_render::style::{Anchor, ColorSpec};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::presets::{ExportPreset, PresetId};

pub(crate) const SCHEMA_TEMPLATE: &str = "nrsd.template/2";
pub(crate) const SCHEMA_TEMPLATE_LOCAL: &str = "nrsd.template_local/1";
pub(crate) const SCHEMA_SESSION: &str = "nrsd.session/1";
pub(crate) const SCHEMA_SESSION_PHOTO: &str = "nrsd.session_photo/1";
pub(crate) const SCHEMA_SESSION_SNAPSHOT: &str = "nrsd.session_snapshot/1";
/// 作業の控えの版（保存の前の作業の全体を1つのファイルに。段1設計 決め49）。
pub(crate) const SCHEMA_SESSION_VERSION: &str = "nrsd.session_version/1";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "kebab-case")]
pub enum AssetKind {
    Image,
    Font,
}

/// 素材の参照（画像の層の画像、持ち込みのフォント）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AssetRef {
    pub sha256: String,
    pub kind: AssetKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Template {
    pub schema: String,
    pub id: Uuid,
    pub name: String,
    pub version: u32,
    pub created_at: String,
    pub updated_at: String,
    pub delivery_too: bool,
    pub blocks: Vec<Block>,
    #[serde(default)]
    pub assets: Vec<AssetRef>,
}

/// 層が指す素材の SHA-256：画像の層の素材と、文字の層の書式のフォントの `sha256`（持ち込みのフォント。第4章 6.4。
/// 段2設計 項23）。
pub fn layer_asset_refs(l: &Layer) -> Vec<String> {
    match &l.kind {
        core_render::snapshot::LayerKind::Image { image: i } => vec![i.asset.clone()],
        core_render::snapshot::LayerKind::Text { text: t } => t
            .style
            .fonts
            .iter()
            .filter_map(|f| f.sha256.clone())
            .collect(),
    }
}

impl Template {
    /// 層が指す素材の SHA-256（重複なし。保存で `assets` の行を除く時の基準。段2設計 WA6）。
    pub fn layer_assets(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .blocks
            .iter()
            .flat_map(|b| b.layers.iter())
            .flat_map(layer_asset_refs)
            .collect();
        v.sort();
        v.dedup();
        v
    }

    /// 層が指す素材と `assets` の行の SHA-256（重複なし）。
    pub fn referenced_assets(&self) -> Vec<String> {
        let mut v = self.layer_assets();
        v.extend(self.assets.iter().map(|a| a.sha256.clone()));
        v.sort();
        v.dedup();
        v
    }
}

/// 端末ごとの設定（受け渡しのファイルに入れない。第4章 9.2）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TemplateLocal {
    #[serde(default = "local_schema")]
    pub schema: String,
    /// `kind`（bright・dark・portrait・landscape）→ 見本の写真の場所。
    #[serde(default)]
    pub sample_photos: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_used_at: Option<String>,
    /// 並べ替えた順（無ければ最近使った順）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<u32>,
}

fn local_schema() -> String {
    SCHEMA_TEMPLATE_LOCAL.to_string()
}

impl Default for TemplateLocal {
    fn default() -> Self {
        TemplateLocal {
            schema: local_schema(),
            sample_photos: BTreeMap::new(),
            last_used_at: None,
            order: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Role {
    Cosplayer,
    Photographer,
    Authorized,
}

impl Role {
    pub fn key(self) -> &'static str {
        match self {
            Role::Cosplayer => "cosplayer",
            Role::Photographer => "photographer",
            Role::Authorized => "authorized",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct WorkParty {
    pub handle: String,
    pub notice_code: String,
}

/// 差し込みの値の元（第4章 3.1）。呼ぶ側が集める。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InsertContext {
    pub handle: String,
    pub role: Role,
    #[serde(default)]
    pub accounts: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grantor: Option<WorkParty>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grant_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coholder: Option<WorkParty>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coholder_role: Option<Role>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shoot: Option<String>,
    /// 書き出した日（`YYYY-MM-DD`）。
    pub export_date: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license_short: Option<String>,
    /// 見本 `00000-00000-000` または実際の番号（表示の形）。
    pub work_id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "kebab-case")]
pub enum Stage {
    Photos,
    Apply,
    Rights,
    Export,
    Exported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "kebab-case")]
pub enum PhotoStatus {
    /// 置く前（作業に入って、まだ自動配置していない。第4章 7.2 の「時間」の1、12.2。段1設計 決め50）。
    Pending,
    Auto,
    Edited,
    NeedsFix,
    Reposition,
    Unreadable,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BlockOverride {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<Anchor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inset: Option<(f32, f32)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation: Option<f32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LayerOverride {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visible: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<ColorSpec>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Overrides {
    #[serde(default)]
    pub blocks: BTreeMap<String, BlockOverride>,
    #[serde(default)]
    pub layers: BTreeMap<String, LayerOverride>,
    /// その写真だけの層（まとまりの id → 層）。
    #[serde(default)]
    pub extra_layers: Vec<ExtraLayer>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExtraLayer {
    pub block: String,
    pub layer: Layer,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportRecord {
    pub preset: PresetId,
    pub work_id: String,
    pub output_sha256: String,
    pub at: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Photo {
    #[serde(default = "photo_schema")]
    pub schema: String,
    pub index: u32,
    pub path: String,
    pub sha256: String,
    pub bytes: u64,
    pub mtime: String,
    pub width: u32,
    pub height: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taken_at: Option<String>,
    pub status: PhotoStatus,
    #[serde(default)]
    pub overrides: Overrides,
    #[serde(default)]
    pub exports: Vec<ExportRecord>,
}

fn photo_schema() -> String {
    SCHEMA_SESSION_PHOTO.to_string()
}

impl Photo {
    pub fn exported(&self, preset: &PresetId) -> bool {
        self.exports.iter().any(|e| &e.preset == preset)
    }
}

/// 作業が持つテンプレートの写し（第4章 8.2、15.2）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TemplateCopy {
    pub source_id: Uuid,
    pub source_version: u32,
    pub template: Template,
}

/// 固定した参照情報（第4章 11.2、第5章 4）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefPin {
    pub version: u32,
    /// 文言のファイル（path、SHA-256）。
    #[serde(default)]
    pub files: Vec<(String, String)>,
}

/// `work.json`（ヘッダ。`photos`・`history` は別のファイル）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub schema: String,
    pub id: Uuid,
    pub name: String,
    pub created_at: String,
    pub updated_at: String,
    pub stage: Stage,
    /// 保存の連番（版の控えの名前。段1設計 7）。
    #[serde(default)]
    pub save_seq: u32,
    pub template: TemplateCopy,
    #[serde(default)]
    pub export_presets: Vec<ExportPreset>,
    pub id_in_filename: bool,
    /// 許可範囲の選択（第5章。core-rights の型）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rights: Option<core_rights::PermittedScope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coholder: Option<WorkParty>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grant: Option<Uuid>,
    /// 書き出し先（G-08 で選んだ場所、または既定の出力フォルダー。続きから書き出す時に使う。第4章 11.2・15.2。
    /// 段1設計 決め46）。書くのは app-client（作る時・1枚の書き出しの設定の時）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dest: Option<std::path::PathBuf>,
    #[serde(default)]
    pub reference: RefPin,
    pub inserts: InsertContext,
    /// 写真の数（`photos/` の記録の数。写真そのものは別のファイル）。
    #[serde(default)]
    pub photo_count: u32,
    #[serde(skip)]
    pub photos: Vec<Photo>,
    /// 読むだけで開いた（他のアプリが使っている、または新しい版のアプリが書いた記録。記録しない。第4章 11.7、
    /// 段1設計 決め27）。書く口は STO-016 で断る。
    #[serde(skip)]
    pub read_only: bool,
}

/// 履歴の文書（第4章 10.1・10.3。段2設計 Y3）：ヘッダに写真の記録を番号を鍵にした表 `photos` で足した物。
/// 表なので差分は変わった写真だけになる（並びにすると丸ごと置き換えになる）。
pub fn session_doc(s: &Session) -> serde_json::Value {
    let mut v = serde_json::to_value(s).expect("session");
    let photos: serde_json::Map<String, serde_json::Value> = s
        .photos
        .iter()
        .map(|p| (p.index.to_string(), serde_json::to_value(p).expect("photo")))
        .collect();
    if let Some(m) = v.as_object_mut() {
        m.insert("photos".into(), serde_json::Value::Object(photos));
    }
    v
}

/// 履歴の文書から作業へ（写真は番号の順。読むだけの印は呼ぶ側が戻す）。
pub fn session_from_doc(mut doc: serde_json::Value) -> Option<Session> {
    let photos = doc.as_object_mut().and_then(|m| m.remove("photos"));
    let mut s: Session = serde_json::from_value(doc).ok()?;
    if let Some(serde_json::Value::Object(m)) = photos {
        let mut v: Vec<Photo> = m
            .into_iter()
            .filter_map(|(_, p)| serde_json::from_value(p).ok())
            .collect();
        v.sort_by_key(|p| p.index);
        s.photos = v;
    }
    Some(s)
}

/// `snapshot.json`：一覧の索引（作り直せる）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SessionSnapshot {
    #[serde(default = "snapshot_schema")]
    pub schema: String,
    pub photos: Vec<SnapshotRow>,
}

fn snapshot_schema() -> String {
    SCHEMA_SESSION_SNAPSHOT.to_string()
}

impl Default for SessionSnapshot {
    fn default() -> Self {
        SessionSnapshot {
            schema: snapshot_schema(),
            photos: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SnapshotRow {
    pub index: u32,
    pub name: String,
    pub status: PhotoStatus,
    pub exported: Vec<PresetId>,
    /// 写真の記録の撮影日（1枚の書き出しの承認書の候補に使う。第2章 5.4。段1設計 決め47）。前の索引には無い。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taken_at: Option<String>,
}

impl SnapshotRow {
    pub fn of(p: &Photo) -> SnapshotRow {
        SnapshotRow {
            index: p.index,
            name: std::path::Path::new(&p.path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string(),
            status: p.status,
            exported: p.exports.iter().map(|e| e.preset.clone()).collect(),
            taken_at: p.taken_at.clone(),
        }
    }
}

pub fn work_id_text(id: &WorkId) -> String {
    id.display()
}
