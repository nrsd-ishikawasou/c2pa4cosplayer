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
    /// PDQ の画質の点 0〜100（第3章 6。照合は50未満を使わない。段1設計 決め31）。古い行には無い。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pdq_quality: Option<u8>,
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
    /// PDQ の画質の点 0〜100（段1設計 決め31）。古い行には無い。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pdq_quality: Option<u8>,
    /// ISCC-CODE（3つを組んだもの）。部品の誤りの時は無し（台帳 IMG-002。段1設計 決め32）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iscc: Option<String>,
    /// Content-Code（第6章 4.1 の照合はこれで比べる）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iscc_content: Option<String>,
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
    /// 共同の権利者の個人のルートの指紋（公開鍵の SHA-256 の16進。第3章 7.2。段1設計 決め42）。
    pub root_sha256: String,
    pub document_sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SignerRecord {
    pub cert_serial: String,
    /// 署名者の個人のルートの指紋（公開鍵の SHA-256 の16進。同じ鍵で延ばしても変わらない。第3章 7.2。段1設計 決め42）。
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
    /// 素材の署名者の個人のルートの指紋（公開鍵の SHA-256 の16進。段1設計 決め42）。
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

/// 承認書の要旨（第2章 5.1「主たる権利者のハンドルネームと告知コード、範囲、期限、承認書のハッシュ」。段1設計 決め23）。
/// ハッシュは書類のファイルの SHA-256（core-identity の `Grants::by_hash` と同じ）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrantSummary {
    pub handle: String,
    pub notice_code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<core_identity::grants::Scope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub term: Option<core_identity::grants::Term>,
    pub sha256: String,
}

/// マニフェストの `jp.nrsd.rights`（第3章 3.1）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NrsdRights {
    pub work_id: String,
    /// 部品の誤りの時は無し（段1設計 決め32）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iscc: Option<String>,
    pub original_sha256: String,
    pub original_px: (u32, u32),
    pub scope_id: String,
    pub scope_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enclosure_sha256: Option<Vec<(String, String)>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub co_rights_holder: Option<String>,
    /// 共同の権利の書面のハッシュ（第2章 5.1。段1設計 決め23）。書面が無ければ共同の権利者も記名しない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub co_rights_document_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grantor: Option<String>,
    /// 承認を受けた者の出力の承認書の要旨（第2章 5.1。段1設計 決め23）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grant: Option<GrantSummary>,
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
    /// 訂正の後の撮影の名前（第3章 7.2 の表示の訂正を順に当てた値。訂正が無ければ `data.shoot`。段1設計 決め46 (c)）。
    pub shoot_now: Option<String>,
    /// 訂正の後の共同の権利者の名（表示の訂正を順に当てた値。`data.co_rights` が無ければ無し。段1設計 決め47）。
    pub coholder_now: Option<String>,
    /// 許可範囲の表記が読めない（新しい版のアプリが書いた等。G-12 の印。台帳 INP-013。段1設計 決め56）。
    pub scope_unreadable: bool,
    /// 原本のファイル（本体と RAW・現像し直しの版。今の場所とそれを記録した端末。段1設計 決め50）。
    #[serde(default)]
    pub originals: Vec<OriginalFile>,
    /// 連鎖の中の場所（stream、seq）。
    pub stream: String,
    #[cfg_attr(feature = "specta", specta(type = core_common::specta::Num64))]
    pub seq: u64,
    /// 作った日時の推定（作品の行の時刻の、壁の時計＋学んだずれ。RFC 3339。G-12 は時刻証明の保留の間に「推定」の印で
    /// 出す。第1章 10.7。段1設計 決め58）。
    #[serde(default)]
    pub created_estimated: Option<String>,
    /// 作品の行に「時計が変わった」印がある（第1章 10.7。決め58）。
    #[serde(default)]
    pub clock_jumped: bool,
}

/// 作品の一覧の要約（段1設計 決め46 (a)。G-12 の一覧と検索、`Query` の絞り、保留の時刻証明に要る欄だけ）。作品データの
/// 索引に畳み込んだ写しとして持ち（core-store の決め59）、一覧は連鎖の行を読まない。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct WorkSummary {
    /// 識別番号の表示（13文字）。
    pub id: String,
    pub created_at: String,
    /// 訂正の後の撮影の名前。
    pub shoot: Option<String>,
    /// 出力のファイル名。
    pub file_name: String,
    pub tsa_state: TsaState,
    pub original_sha256: String,
    pub output_sha256: String,
}

impl WorkSummary {
    /// 作品の行から（撮影の名前は訂正の前。訂正は畳み方が当てる）。
    pub fn of(w: &WorkData) -> WorkSummary {
        WorkSummary {
            id: w.id.display.clone(),
            created_at: w.created_at.clone(),
            shoot: w.shoot.clone(),
            file_name: w.output.file_name.clone(),
            tsa_state: w.tsa.state,
            original_sha256: w.original.sha256.clone(),
            output_sha256: w.output.sha256.clone(),
        }
    }
}

/// 作品の原本のファイル（段1設計 決め50）：本体の原本と原本の版（RAW・現像し直し）。どれも SHA-256 で見分け、今の場所は
/// 同じ SHA-256 の最後の結び付け直しの場所（無ければ記録した場所）、`device` はその場所を書いた行の端末。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct OriginalFile {
    pub sha256: String,
    /// `original`（本体）・`raw`（現像前）・`redeveloped`（現像し直し）。
    pub kind: String,
    /// 今の場所。
    pub path: String,
    /// 今の場所を記録した端末の番号（表示の形）。
    pub device: String,
}

/// 照合の候補の値（段1設計 決め48。作品の要約から引き、core-case の照合が候補を探すのに使う。画面へは送らない）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchKey {
    /// 識別番号の表示（13文字）。
    pub id: String,
    pub created_at: String,
    pub original_sha256: String,
    /// 出力の PDQ（16進）。
    pub pdq: String,
    /// その画質の点（古い行には無い）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pdq_quality: Option<u8>,
    /// ISCC の Content-Code（部品の誤りの時は無し）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iscc_content: Option<String>,
    /// 書き出しの型（受け渡し用・SNS 用）。
    pub stream: Stream,
}

impl MatchKey {
    pub fn of_data(w: &WorkData) -> MatchKey {
        MatchKey {
            id: w.id.display.clone(),
            created_at: w.created_at.clone(),
            original_sha256: w.original.sha256.clone(),
            pdq: w.output.pdq.clone(),
            pdq_quality: w.output.pdq_quality,
            iscc_content: w.output.iscc_content.clone(),
            stream: w.stream,
        }
    }
    pub fn of(v: &WorkView) -> MatchKey {
        Self::of_data(&v.data)
    }
}

/// 訂正版の判定の値（段1設計 決め48。作品の要約から引き、app-client の訂正版の列挙が core-rights の `errata_applies` に
/// 当てる。画面へは送らない）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrataKey {
    /// 識別番号の表示（13文字）。
    pub id: String,
    /// 同封文書がある（受け渡し用）。
    pub enclosure: bool,
    /// 書き出しの時の参照情報の版。
    pub ref_version: u32,
    /// 使った文言のファイルのパス（`texts::text_path` の形）。
    pub text_files: Vec<String>,
    /// 記録した訂正版の参照情報の版（無ければ 0）。
    pub errata_done: u32,
}

impl ErrataKey {
    pub fn of(v: &WorkView) -> ErrataKey {
        ErrataKey {
            id: v.data.id.display.clone(),
            enclosure: v.data.rights.enclosure_hashes.is_some(),
            ref_version: v.data.rights.ref_version,
            text_files: v
                .data
                .rights
                .text_file_hashes
                .iter()
                .map(|(p, _)| p.clone())
                .collect(),
            errata_done: crate::works::errata_recorded(v),
        }
    }
}
