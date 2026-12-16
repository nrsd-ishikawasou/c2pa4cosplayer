// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 記録の形（第6章 2.3・2.4・2.5・5・6.1）と、呼ぶ側と受け渡す型。

use std::path::PathBuf;

use core_common::url::{PlatformRule, TrackingRules};
use core_sign::timestamps::TsaCredential;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{SCHEMA_PROGRESS, SCHEMA_STATUS};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Manual,
    /// 第2段のために予約（第6章 2.6）。
    Auto,
}

/// 第6章 3.3 の表。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum FetchOutcome {
    Ok,
    Gone,
    LoginRedirect,
    Unreachable,
    TooLarge,
    /// 取らなかった（「この登録では取らない」、またはオフライン）。
    NotFetched,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum EvidenceKind {
    Wacz,
    Warc,
    Screenshot,
    Image,
}

impl EvidenceKind {
    pub fn extension(self, original_name: &str) -> String {
        match self {
            EvidenceKind::Wacz => "wacz".to_string(),
            EvidenceKind::Warc => "warc.gz".to_string(),
            EvidenceKind::Screenshot | EvidenceKind::Image => original_name
                .rsplit('.')
                .next()
                .filter(|e| e.len() <= 5 && e.chars().all(|c| c.is_ascii_alphanumeric()))
                .map(|e| e.to_ascii_lowercase())
                .unwrap_or_else(|| "bin".to_string()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Provenance {
    UserProvided,
    AppFetched,
    Extension,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum DateSource {
    Exif,
    FileMtime,
    None,
}

/// 証拠のファイル1つ（第6章 2.4 の `evidence`）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Evidence {
    /// 元の名前（一覧にだけ残す）。
    pub original_name: String,
    pub kind: EvidenceKind,
    pub sha256: String,
    #[cfg_attr(feature = "specta", specta(type = core_common::specta::Num64))]
    pub size: u64,
    pub provenance: Provenance,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taken_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_source: Option<DateSource>,
    #[serde(default)]
    pub truncated: bool,
}

impl Evidence {
    pub fn file_name(&self) -> String {
        format!(
            "{}.{}",
            self.sha256,
            self.kind.extension(&self.original_name)
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum CommercialKind {
    PaidDistribution,
    Advertising,
    Merchandise,
    AiTraining,
    NoneOrUnknown,
}

/// 取っておくべき証拠の入力欄（第6章 2.3）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct UserNotes {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub posted_at_shown: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counts: Option<String>,
    #[serde(default)]
    pub commercial: Vec<CommercialKind>,
    #[serde(default)]
    pub other_posts: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub free_text: Option<String>,
}

impl UserNotes {
    /// 第7章 6.2 の「優先」の印。
    pub(crate) fn is_commercial(&self) -> bool {
        self.commercial
            .iter()
            .any(|c| *c != CommercialKind::NoneOrUnknown)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum TsaChoice {
    #[default]
    Free,
    Paid(String),
}

impl TsaChoice {
    pub fn is_free(&self) -> bool {
        matches!(self, TsaChoice::Free)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ImageInput {
    File(PathBuf),
    Url(String),
}

/// 登録の入力（第6章 2.1 の段1〜5）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CaseInput {
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<ImageInput>,
    #[serde(default)]
    pub screenshots: Vec<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wacz: Option<PathBuf>,
    /// 既定は真（段4）。
    pub capture_page: bool,
    #[serde(default)]
    pub notes: UserNotes,
    pub tsa: TsaChoice,
    /// 登録の画面を開いた時刻（収集の開始。第6章 2.5）。
    pub screen_opened_at: String,
}

/// 第6章 2.5 の `extension`。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ExtensionInfo {
    pub software: String,
    pub wacz_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created: Option<String>,
    #[serde(default)]
    pub page_ts: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct FetchedImage {
    pub url: String,
    pub sha256: String,
    #[cfg_attr(feature = "specta", specta(type = core_common::specta::Num64))]
    pub size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pdq: Option<String>,
}

/// 収集の記録（第6章 2.5。Berkeley Protocol 附属書 IV の用紙）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Collection {
    pub collector_handle: String,
    pub collector_code: String,
    pub started_at: String,
    pub finished_at: String,
    pub target_urls: Vec<String>,
    #[serde(default)]
    pub server_ips: Vec<String>,
    #[serde(default)]
    pub dns: DnsRecord,
    #[serde(default)]
    pub fetched_images: Vec<FetchedImage>,
    /// （証拠の名前、SHA-256）。名前の順。
    pub evidence_hashes: Vec<(String, String)>,
    /// 時刻証明の対象。
    pub evidence_hashes_sha256: String,
    pub app_version: String,
    pub tool_version: String,
    // 時計のずれは行の時計の記録（`clock.skew`）が持つ（第1章 10.7。段1設計 決め34）。証拠一式の
    // `collection.json` は事件記録の行と時刻証明の行のずれを添える。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extension: Option<ExtensionInfo>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DnsRecord {
    #[serde(default)]
    pub a: Vec<String>,
    #[serde(default)]
    pub aaaa: Vec<String>,
    #[serde(default)]
    pub ptr: Vec<(String, Vec<String>)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IpRdap {
    pub ip: String,
    pub rdap_url: String,
    pub http_status: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub org: Option<String>,
    #[serde(default)]
    pub abuse_email: Vec<String>,
    #[serde(default)]
    pub abuse_tel: Vec<String>,
    /// RIR が応答に含める場合だけ（ARIN の `arin_originas0_originautnums`）。
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(type = Vec<core_common::specta::Num64>))]
    pub asn: Vec<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DomainRdap {
    pub rdap_url: String,
    pub http_status: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ldh_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registrar: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registrar_rdap_url: Option<String>,
    #[serde(default)]
    pub abuse_email: Vec<String>,
    #[serde(default)]
    pub abuse_tel: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registered: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires: Option<String>,
    #[serde(default)]
    pub status: Vec<String>,
}

/// ④の調査の結果（第6章 5）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct WhoisResult {
    pub host: String,
    #[serde(default)]
    pub dns: DnsRecord,
    #[serde(default)]
    pub ip_rdap: Vec<IpRdap>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain_rdap: Option<DomainRdap>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icp: Option<String>,
    /// 取れなかった問い合わせ（エラーの番号つき）。
    #[serde(default)]
    pub failures: Vec<String>,
}

/// 第6章 4.1 の表。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum MatchLevel {
    Watermark,
    PdqNear,
    PdqSimilar,
    Iscc,
    OtherOwner,
    Unconfirmed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct WorkRef {
    pub work_id: String,
    pub original_sha256: String,
    pub level: MatchLevel,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pdq_distance: Option<u32>,
    pub created_at: String,
    /// 書き出しの型（第6章 4.1 の「受け渡し用」の表示。段1設計 決め43 (e)）。古い事件の行には無い。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream: Option<core_sign::model::Stream>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RightsRef {
    pub work_id: String,
    pub scope_id: String,
    pub scope_version: u32,
    pub ref_version: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Violation {
    OutOfScopePublication { a1_check: bool },
    CommercialUse,
    RemovedProvenance,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SignerRef {
    pub cert_serial: String,
    pub notice_code: String,
}

/// 事件記録（`nrsd.case/1`。第6章 2.4）。`clock`・`chain`・`created_at` は連鎖の行（core-store の `Row`）が持つ。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Case {
    pub schema: String,
    pub case_id: String,
    pub source: Source,
    pub url: String,
    pub url_normalized: String,
    /// punycode のホスト（一覧の束ね）。
    pub host: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    pub fetch_outcome: FetchOutcome,
    pub page_capture_declined: bool,
    pub match_level: MatchLevel,
    #[serde(default)]
    pub work_refs: Vec<WorkRef>,
    pub evidence: Vec<Evidence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub whois: Option<WhoisResult>,
    #[serde(default)]
    pub user_notes: UserNotes,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rights_ref: Option<RightsRef>,
    #[serde(default)]
    pub violations: Vec<Violation>,
    pub signer: SignerRef,
    pub collection: Collection,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icp: Option<String>,
    /// 証拠用の時刻証明の選び（第6章 3.2）。登録と今の状態の確かめ（6.2）の時刻証明に使う。無料だけの時は書かない
    /// （段1設計 決め60）。
    #[serde(default, skip_serializing_if = "TsaChoice::is_free")]
    pub tsa: TsaChoice,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum StatusKind {
    Registered,
    Filed,
    Response,
    Removed,
    Reposted,
    Checked,
    Timestamped,
    Withdrawn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum FilingMethod {
    Form,
    Email,
}

/// 第7章 3.4 の立場。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Standing {
    CopyrightHolder,
    Subject,
    Agent,
}

/// 申し出た時の窓口の写し（第6章 6.1。段1設計 決め38）。窓口の定義は core-guidance の `Venue` で、
/// core-case はその下のブロックなので文字列で持つ。期限（第7章 6.3）は core-guidance がこれを読む。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct VenueInfo {
    /// `platform`・`cdn`・`hosting`。
    pub kind: String,
    /// `copyright`・`portrait`。
    pub notice: String,
    /// 申出の法の国（ISO 3166-1 の2字）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
    /// 第22条の方法による窓口か。
    pub jp_article22: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Filing {
    /// 窓口（参照情報の番号。`<platform>:<copyright|copyright_jp|portrait>`、または `rdap:<宛先>`）。
    pub venue: String,
    pub method: FilingMethod,
    pub sent_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receipt_no: Option<String>,
    pub standing: Standing,
    /// `filings/<UUID v7>.txt` の SHA-256。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_sha256: Option<String>,
    /// 申し出た時の窓口の写し（古い行には無い）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub venue_info: Option<VenueInfo>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ResponseResult {
    Accepted,
    Removed,
    Rejected,
    CounterForwarded,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ResponseRec {
    pub responded_at: String,
    pub result: ResponseResult,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memo: Option<String>,
    /// どの窓口の申立てへの応答か（参照情報の番号。第6章 6.1。古い行には無い）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub venue: Option<String>,
}

/// 第6章 6.2 の記録。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CheckResult {
    pub outcome: FetchOutcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http_status: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_sha256: Option<String>,
    pub has_images: bool,
    pub warc_sha256: String,
    #[serde(default)]
    pub truncated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct TsRecord {
    pub tsa_id: String,
    pub gen_time: String,
    /// `TimeStampResp` の DER（base64）。
    pub response_b64: String,
    /// 照合に使った信頼の起点の証明書（DER）の SHA-256（第3章 4。古い行には無い）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_sha256: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum WithdrawReason {
    Mistaken,
    AlreadyLicensed,
    Other,
}

/// 状況の追記の1行（`nrsd.status/1`。第6章 6.1）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct StatusRow {
    pub schema: String,
    pub kind: StatusKind,
    pub at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filing: Option<Filing>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response: Option<ResponseRec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<CheckResult>,
    #[serde(default)]
    pub timestamps: Vec<TsRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<WithdrawReason>,
    /// 時刻証明の対象（登録の時は収集の記録の値、確かめの時は `check` の JCS の SHA-256）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_hashes_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memo: Option<String>,
}

impl StatusRow {
    pub fn new(kind: StatusKind, at: String) -> StatusRow {
        StatusRow {
            schema: SCHEMA_STATUS.to_string(),
            kind,
            at,
            filing: None,
            response: None,
            check: None,
            timestamps: Vec::new(),
            reason: None,
            evidence_hashes_sha256: None,
            memo: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Step {
    Intake,
    Capture,
    Match,
    Record,
    Timestamp,
}

/// `state/case-<番号>.json`（`nrsd.case_progress/1`。第1章 7.8）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    pub schema: String,
    pub case_id: String,
    pub started_at: String,
    pub input: CaseInput,
    #[serde(default)]
    pub done: Vec<Step>,
    #[serde(default)]
    pub evidence: Vec<Evidence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<Case>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extension: Option<ExtensionInfo>,
    #[serde(default)]
    pub date_confirm_needed: bool,
}

impl Progress {
    pub fn new(case_id: &str, input: CaseInput, started_at: String) -> Progress {
        Progress {
            schema: SCHEMA_PROGRESS.to_string(),
            case_id: case_id.to_string(),
            started_at,
            input,
            done: Vec::new(),
            evidence: Vec::new(),
            draft: None,
            extension: None,
            date_confirm_needed: false,
        }
    }
    pub(crate) fn is_done(&self, s: Step) -> bool {
        self.done.contains(&s)
    }
}

/// プラットフォームの表の1行のうち本ブロックが使う部分（判定の規則と C2PA が残るか）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlatformInfo {
    pub rule: PlatformRule,
    pub c2pa_survives: Option<bool>,
}

/// RDAP のブートストラップ（IANA の形。RFC 9224）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RdapBootstrap {
    pub ipv4: Value,
    pub ipv6: Value,
    pub dns: Value,
}

/// 参照情報から要る表だけ（呼ぶ側が core-ref から写す）。
#[derive(Clone, Debug, Default)]
pub struct CaseRefs {
    pub platforms: Vec<PlatformInfo>,
    pub clearurls: TrackingRules,
    pub rdap: RdapBootstrap,
    pub tsa_free: Vec<TsaCredential>,
    pub tsa_paid: Vec<TsaCredential>,
}

impl CaseRefs {
    pub fn rules(&self) -> Vec<PlatformRule> {
        self.platforms.iter().map(|p| p.rule.clone()).collect()
    }
    /// 選んだ有料の TSA は `order` 0 で先頭に（第3章 4 の3つに入れる）。
    pub fn tsa_set(&self, choice: &TsaChoice) -> Vec<TsaCredential> {
        let mut set = self.tsa_free.clone();
        if let TsaChoice::Paid(id) = choice {
            if let Some(p) = self.tsa_paid.iter().find(|p| p.id == *id) {
                let mut p = p.clone();
                p.order = 0;
                set.insert(0, p);
            }
        }
        set
    }
    pub(crate) fn survival(&self, platform: Option<&str>) -> Option<bool> {
        platform.and_then(|id| {
            self.platforms
                .iter()
                .find(|p| p.rule.id.0 == id)
                .and_then(|p| p.c2pa_survives)
        })
    }
}

/// 登録の画面に返す（第6章 2.1 の段1）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Hint {
    pub url_normalized: String,
    pub url_as_entered: String,
    pub host_unicode: String,
    pub mixed_script: bool,
    pub platform: Option<String>,
    pub same_domain: u32,
    pub same_url: u32,
    /// 相手のサイトに IP アドレスが見える旨を示す（常に真。第6章 2.1 の段4）。
    pub ip_visible: bool,
}

/// 取り下げの戻り（第1章 8.4、法務 L-20）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RetentionNotice {
    pub case_id: String,
    /// 文言の鍵（`case.retention.jp_cn`、`case.retention.us`、`case.retention.export`）。
    pub message_keys: Vec<String>,
    pub evidence_trashed: bool,
    /// OS のごみ箱へ移せずに残った証拠のフォルダーの場所（無ければ None。上が利用者に知らせる。段1設計 決め55）。
    pub evidence_left: Option<String>,
}
