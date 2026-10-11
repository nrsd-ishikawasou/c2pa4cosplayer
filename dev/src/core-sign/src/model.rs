// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 作品データの行（`nrsd.work/1`。第3章 7.2。段1設計 1）とマニフェストの `jp.nrsd.rights`（第3章 3.1）。

use core_common::ids::WorkId;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const SCHEMA_WORK: &str = "nrsd.work/1";
pub const SCHEMA_EXPORT_QUEUE: &str = "nrsd.export_queue/1";
pub const SCHEMA_ERS: &str = "nrsd.ers/1";
pub const SCHEMA_CHAIN_HEADS: &str = "nrsd.chain_heads/1";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "kebab-case")]
pub enum Stream {
    Delivery,
    Sns,
}

/// 識別番号（表示の13文字と16進）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct WorkIdRecord {
    pub display: String,
    pub hex: String,
}

impl WorkIdRecord {
    pub fn of(id: WorkId) -> WorkIdRecord {
        WorkIdRecord {
            display: id.display(),
            hex: format!("{:016x}", id.to_bits()),
        }
    }
    pub fn work_id(&self) -> Option<WorkId> {
        u64::from_str_radix(&self.hex, 16)
            .ok()
            .map(WorkId::from_bits)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct OriginalVersion {
    pub sha256: String,
    pub path: String,
    /// `redeveloped`（現像し直し）・`raw`（現像前）。
    pub kind: String,
    pub at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Original {
    pub sha256: String,
    pub format: String,
    pub width: u32,
    pub height: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pdq: Option<String>,
    pub path: String,
    #[serde(default)]
    pub versions: Vec<OriginalVersion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_time_original: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct NameFixRecord {
    pub from: String,
    pub to: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Output {
    pub sha256: String,
    pub format: String,
    pub width: u32,
    pub height: u32,
    pub pdq: String,
    /// ISCC-CODE（3つを組んだもの）。
    pub iscc: String,
    /// Content-Code（第6章 4.1 の照合はこれで比べる）。
    #[serde(default)]
    pub iscc_content: String,
    pub file_name: String,
    pub original_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_fix: Option<NameFixRecord>,
    #[serde(default)]
    pub locations: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Rights {
    pub scope_id: String,
    pub scope_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enclosure_hashes: Option<Vec<(String, String)>>,
    pub ref_version: u32,
    #[serde(default)]
    pub text_file_hashes: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CoRights {
    pub handle: String,
    pub root_sha256: String,
    pub document_sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SignerRecord {
    pub cert_serial: String,
    pub root_sha256: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "kebab-case")]
pub enum TsaState {
    Attached,
    Pending,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct TsResponseRecord {
    pub tsa_id: String,
    pub gen_time: String,
    /// `TimeStampResp` の DER（base64）。
    pub response_b64: String,
    /// 照合に使った信頼の起点の証明書（DER）の SHA-256（第3章 4。古い行には無い）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_sha256: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct TsaRecord {
    pub state: TsaState,
    #[serde(default)]
    pub responses: Vec<TsResponseRecord>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AppInfo {
    pub app_version: String,
    pub c2pa_version: String,
    pub watermark_variant: String,
    pub watermark_model_version: String,
    pub color_engine: String,
    pub pdq_threshold: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IngredientRecord {
    pub title: String,
    pub relationship: String,
    /// 第3章 2 の表の①〜③。
    pub classification: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signer_root_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signer_handle: Option<String>,
}

/// `kind: work` の行（`kind` は `WorkRow` の印が付ける）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct WorkData {
    pub schema: String,
    pub id: WorkIdRecord,
    pub stream: Stream,
    pub original: Original,
    pub output: Output,
    /// JUMBF の base64。
    pub manifest: String,
    pub rights: Rights,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub co_rights: Option<CoRights>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grantor: Option<String>,
    pub signer: SignerRecord,
    pub tsa: TsaRecord,
    pub app: AppInfo,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duplicate_of: Option<String>,
    #[serde(default)]
    pub ingredients: Vec<IngredientRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shoot: Option<String>,
    pub batch_id: String,
}

/// 表示の訂正（`kind: correction`。XMP の ResourceEvent の形）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Correction {
    pub action: String,
    pub when: String,
    #[serde(rename = "softwareAgent")]
    pub software_agent: String,
    pub changed: Vec<Changed>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Changed {
    pub field: String,
    #[cfg_attr(feature = "specta", specta(type = core_common::specta::Unknown))]
    pub before: Value,
    #[cfg_attr(feature = "specta", specta(type = core_common::specta::Unknown))]
    pub after: Value,
}

/// 元の投稿（`kind: published`）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Published {
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub posted_on: Option<String>,
}

/// マニフェストの `jp.nrsd.rights`（第3章 3.1）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NrsdRights {
    pub work_id: String,
    pub iscc: String,
    pub original_sha256: String,
    pub original_px: (u32, u32),
    pub scope_id: String,
    pub scope_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enclosure_sha256: Option<Vec<(String, String)>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub co_rights_holder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grantor: Option<String>,
    pub ref_version: u32,
    #[serde(default)]
    pub text_file_hashes: Vec<(String, String)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shoot: Option<String>,
    /// 透かしがあること（第3章 DD-3-3）。
    pub watermark: bool,
}

/// 連鎖の1行の本文（`kind` で分ける）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WorkRow {
    Work(Box<WorkData>),
    Correction {
        schema: String,
        work_id: String,
        correction: Correction,
    },
    Published {
        schema: String,
        work_id: String,
        published: Published,
    },
    Timestamp {
        schema: String,
        work_id: String,
        tsa: TsaRecord,
    },
    OriginalVersion {
        schema: String,
        work_id: String,
        version: OriginalVersion,
    },
}

impl WorkRow {
    pub fn work_id(&self) -> &str {
        match self {
            WorkRow::Work(w) => &w.id.display,
            WorkRow::Correction { work_id, .. }
            | WorkRow::Published { work_id, .. }
            | WorkRow::Timestamp { work_id, .. }
            | WorkRow::OriginalVersion { work_id, .. } => work_id,
        }
    }
}

/// 作品の畳んだ姿（`work` の行に追記の行を当てたもの）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct WorkView {
    pub data: WorkData,
    pub corrections: Vec<Correction>,
    pub published: Vec<Published>,
    /// 連鎖の中の場所（stream、seq）。
    pub stream: String,
    #[cfg_attr(feature = "specta", specta(type = core_common::specta::Num64))]
    pub seq: u64,
}
