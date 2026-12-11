// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 照合（第6章 4.1）、手がかり（第2章 4.4）、抵触の候補（第6章 4.2）。

use std::path::Path;

use core_common::error::Event;
use core_common::ids::WorkId;
use core_common::qr::Pixels8;
use core_hash::iscc::{Iscc, IsccCode};
use core_hash::pdq::{Pdq, PdqHash};
use core_identity::identity::IdentityStore;
use core_mark::embedder::Embedder;
use core_mark::Watermark;
use core_rights::scope::PermittedScope;
use core_rights::violations::{Chapter5Rules, PlatformC2paSurvival, RepostFacts, ViolationRules};
use core_sign::inspector::{ExistingSignature, Inspection, Inspector};
use core_sign::model::WorkView;
use core_sign::works::WorkSource;
use serde::{Deserialize, Serialize};

use crate::model::CommercialKind;
use crate::model::{MatchLevel, UserNotes, Violation, WorkRef};

/// 一致度のしきい値（第6章 4.1。初期値の定数）。
pub const PDQ_NEAR: u32 = 15;
pub const PDQ_SIMILAR: u32 = 31;
/// 照合に使う PDQ の画質の点の下限（第3章 6。初期値の定数。段1設計 決め30）。
pub const PDQ_QUALITY_MIN: u8 = 50;

/// 画質の点が照合に使える（点が無い記録は使える物とみなす。core-hash の段1設計 K5）。
fn pdq_usable(quality: Option<u8>) -> bool {
    quality.is_none_or(|q| q >= PDQ_QUALITY_MIN)
}

/// 転載の画像の ISCC。部品の誤りでは無しにして照合を続ける（台帳 IMG-002。異常検出の記録は core-hash。段1設計 決め31）。
pub(crate) fn repost_iscc(pixels: &Pixels8, bytes: &[u8]) -> Option<IsccCode> {
    Iscc::compute(pixels, bytes).ok()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Group {
    pub original_sha256: String,
    pub work_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct MatchResult {
    pub level: MatchLevel,
    pub work_refs: Vec<WorkRef>,
    pub groups: Vec<Group>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub watermark_id: Option<String>,
    pub pdq: String,
    /// 転載の画像の PDQ の画質の点が下限より低く、PDQ では照合しなかった（照合に向かない画像。第3章 6）。
    pub pdq_unusable: bool,
    /// 転載の画像の ISCC の Content-Code（部品の誤りの時は無し）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iscc: Option<String>,
    pub width: u32,
    pub height: u32,
}

/// 第2章 4.4 の5つの手がかり（判定はしない）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Clues {
    pub watermark_id: Option<String>,
    pub watermark_in_works: bool,
    /// マニフェストの `c2pa.soft-binding` と透かしの食い違い（どちらかが無ければ None）。
    pub soft_binding_mismatch: Option<bool>,
    pub work_timestamp: Option<String>,
    pub image_signature_time: Option<String>,
    pub ingredients_with_own_signature: bool,
    pub original_sha256: Option<String>,
    pub pdq_distance: Option<u32>,
    /// 確かめた画像か作品の PDQ の画質の点が下限より低く、距離を出さなかった（第3章 6）。
    pub pdq_unusable: bool,
    pub signer_handle: Option<String>,
    /// 署名者の名が利用者の名と見分けにくく、鍵が違う（第2章 4 の「似た名前の別の署名者です」。判定は core-sign の
    /// inspector。段1設計 決め46）。
    pub similar_handle: bool,
    pub signer_accounts: Vec<String>,
    pub expected_notice_code: Option<String>,
    pub own_notice_code: Option<String>,
    pub existing: String,
}

pub struct Matcher;

/// 一致の行を原本の SHA-256 で束ねる（第6章 4.1。並びは一致の並び、束は最初の一致の順）。照合の結果と事件の見え方の
/// 両方が使う（段1設計 決め43 (e)）。
pub fn group_refs(refs: &[WorkRef]) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for r in refs {
        match groups
            .iter_mut()
            .find(|g| g.original_sha256 == r.original_sha256)
        {
            Some(g) => g.work_ids.push(r.work_id.clone()),
            None => groups.push(Group {
                original_sha256: r.original_sha256.clone(),
                work_ids: vec![r.work_id.clone()],
            }),
        }
    }
    groups
}

impl Matcher {
    fn min_distance(orient: &[PdqHash; 8], hex: &str) -> Option<u32> {
        let target = PdqHash::from_hex(hex, 100)?;
        orient.iter().map(|o| Pdq::distance(o, &target)).min()
    }

    /// B-183：透かし → PDQ → ISCC の順（第6章 4.1）。候補は照合の値（作品の要約）から探し、作品の詳細を読まない
    /// （段1設計 決め43 (a)）。一致の行は識別番号ごとに1つ（重複の行は同じ識別番号。第3章 9。決め43 (f)）。
    pub fn match_image<W: WorkSource + ?Sized>(
        path: &Path,
        works: &W,
        watermark: Option<&dyn Watermark>,
    ) -> Result<MatchResult, Event> {
        let img = core_image::Decoder::decode(path)?;
        let pixels = img.to_pixels8();
        let bytes = std::fs::read(path).map_err(|_| crate::sto(7))?;
        let wm_id = watermark
            .and_then(|w| Embedder::extract_image(w, &img, true).ok().flatten())
            .map(|id| id.display());
        let orient = Pdq::hash_all_orientations(&pixels)?;
        let pdq_hex = orient[0].to_hex();
        // 8方向とも同じ画質の点（core-hash の `hash_all_orientations`）
        let pdq_unusable = !pdq_usable(Some(orient[0].quality));
        let iscc = repost_iscc(&pixels, &bytes);
        let mut refs: Vec<WorkRef> = Vec::new();
        let mut level = MatchLevel::Unconfirmed;
        // 照合の値は作品ごとに1つ（重複の行は core-sign が最初の行だけにする。段1設計 決め43 (f)）
        for k in works.match_keys() {
            let by_wm = wm_id.as_deref() == Some(k.id.as_str());
            let dist = if pdq_unusable || !pdq_usable(k.pdq_quality) {
                None
            } else {
                Self::min_distance(&orient, &k.pdq)
            };
            // 記録に ISCC が無い作品（部品の誤り。core-sign の段1設計 決め32）は ISCC で合わせない
            let iscc_match = match (&iscc, k.iscc_content.as_deref()) {
                (Some(code), Some(c)) => !c.is_empty() && c == code.content,
                _ => false,
            };
            let lv = if by_wm {
                Some(MatchLevel::Watermark)
            } else if dist.is_some_and(|d| d <= PDQ_NEAR) {
                Some(MatchLevel::PdqNear)
            } else if dist.is_some_and(|d| d <= PDQ_SIMILAR) {
                Some(MatchLevel::PdqSimilar)
            } else if iscc_match {
                Some(MatchLevel::Iscc)
            } else {
                None
            };
            if let Some(lv) = lv {
                refs.push(WorkRef {
                    work_id: k.id,
                    original_sha256: k.original_sha256,
                    level: lv,
                    pdq_distance: dist,
                    created_at: k.created_at,
                    stream: Some(k.stream),
                });
            }
        }
        // 透かしの一致 → PDQ の距離 → 新しい順
        refs.sort_by(|a, b| {
            let r = |l: MatchLevel| match l {
                MatchLevel::Watermark => 0,
                MatchLevel::PdqNear => 1,
                MatchLevel::PdqSimilar => 2,
                MatchLevel::Iscc => 3,
                _ => 4,
            };
            r(a.level)
                .cmp(&r(b.level))
                .then(
                    a.pdq_distance
                        .unwrap_or(u32::MAX)
                        .cmp(&b.pdq_distance.unwrap_or(u32::MAX)),
                )
                .then(b.created_at.cmp(&a.created_at))
        });
        if let Some(first) = refs.first() {
            level = first.level;
        } else if wm_id.is_some() {
            level = MatchLevel::OtherOwner;
        }
        let groups = group_refs(&refs);
        Ok(MatchResult {
            level,
            work_refs: refs,
            groups,
            watermark_id: wm_id,
            pdq: pdq_hex,
            pdq_unusable,
            iscc: iscc.map(|c| c.content),
            width: img.width,
            height: img.height,
        })
    }

    /// B-189：第2章 4.4 の表を並べる。自分の作品は透かしの識別番号の1件だけを引く（段1設計 決め43 (b)）。
    pub fn clues<W: WorkSource + ?Sized>(
        path: &Path,
        works: &W,
        identity: Option<&IdentityStore>,
        watermark: Option<&dyn Watermark>,
        known_roots: &[String],
    ) -> Result<Clues, Event> {
        let own_handle = identity.and_then(|i| i.current()).map(|c| c.handle);
        let insp: Inspection = Inspector::inspect(
            path,
            identity,
            watermark,
            known_roots,
            own_handle.as_deref(),
        )?;
        let wm = insp.watermark_id.map(|id: WorkId| id.display());
        let matched_work = wm.as_deref().and_then(|id| works.work(id));
        let matched = matched_work.as_ref();
        let soft_binding_mismatch = match (&insp.soft_binding_value, &insp.watermark_id_hex()) {
            (Some(sb), Some(wmh)) => Some(sb != wmh),
            _ => None,
        };
        let own_roots: Vec<String> = identity
            .map(|i| i.signer().own_root_fingerprints())
            .unwrap_or_default();
        // 第3章 6：どちらかの画質の点が下限より低ければ距離を出さない（段1設計 決め37）
        let pdq_unusable = !pdq_usable(insp.pdq_quality)
            || matched.is_some_and(|w| !pdq_usable(w.data.output.pdq_quality));
        let pdq_distance = match (&insp.pdq, matched) {
            (Some(p), Some(w)) if !pdq_unusable => match (
                PdqHash::from_hex(p, 100),
                PdqHash::from_hex(&w.data.output.pdq, 100),
            ) {
                (Some(a), Some(b)) => Some(Pdq::distance(&a, &b)),
                _ => None,
            },
            _ => None,
        };
        Ok(Clues {
            watermark_id: wm,
            watermark_in_works: matched.is_some(),
            soft_binding_mismatch,
            work_timestamp: matched
                .and_then(|w| w.data.tsa.responses.first().map(|r| r.gen_time.clone())),
            image_signature_time: insp.signer.as_ref().and_then(|s| s.time.clone()),
            ingredients_with_own_signature: insp.ingredients.iter().any(|i| {
                i.signer_root_sha256
                    .as_ref()
                    .is_some_and(|r| own_roots.contains(r))
            }),
            original_sha256: matched.map(|w| w.data.original.sha256.clone()),
            pdq_distance,
            pdq_unusable,
            signer_handle: insp.signer.as_ref().map(|s| s.handle.clone()),
            similar_handle: insp.similar_handle,
            signer_accounts: insp
                .signer
                .as_ref()
                .map(|s| s.accounts.clone())
                .unwrap_or_default(),
            expected_notice_code: insp.expected_notice_code.map(|c| c.display()),
            own_notice_code: identity
                .and_then(|i| i.current())
                .map(|c| c.notice_code.display()),
            existing: format!("{:?}", insp.existing),
        })
    }

    /// 第6章 4.2：第5章 2.3 の規則に転載の態様を渡す。
    pub fn violations(
        work: &WorkView,
        notes: &UserNotes,
        public: bool,
        c2pa_missing: bool,
        pixels_identical_to_delivery: bool,
        survival: Option<bool>,
    ) -> Result<Vec<Violation>, Event> {
        let scope = PermittedScope::parse(&work.data.rights.scope_id)?;
        let facts = RepostFacts {
            paid: notes.commercial.contains(&CommercialKind::PaidDistribution),
            public,
            c2pa_missing,
            pixels_identical_to_delivery,
            survival: PlatformC2paSurvival::from_row(survival),
        };
        Ok(Chapter5Rules
            .violations(&scope, &facts)
            .into_iter()
            .map(|v| match v {
                core_rights::violations::ViolationCandidate::OutOfScopePublication { a1_check } => {
                    Violation::OutOfScopePublication { a1_check }
                }
                core_rights::violations::ViolationCandidate::CommercialUse => {
                    Violation::CommercialUse
                }
                core_rights::violations::ViolationCandidate::RemovedProvenance => {
                    Violation::RemovedProvenance
                }
            })
            .collect())
    }

    /// 転載の画像が、照合した作品の出力（出力の場所に残っていれば。場所は訂正の後：段1設計 決め44）と画素まで同じか。
    /// 無ければ偽。
    pub(crate) fn pixels_identical(repost: &Path, work: &WorkView) -> bool {
        let Ok(a) = core_image::Decoder::decode(repost) else {
            return false;
        };
        for loc in &core_sign::works::output_locations(work) {
            let p = Path::new(loc).join(&work.data.output.file_name);
            if !p.exists() {
                continue;
            }
            if let Ok(b) = core_image::Decoder::decode(&p) {
                let pa = a.to_pixels8();
                let pb = b.to_pixels8();
                return pa.width == pb.width && pa.height == pb.height && pa.rgb == pb.rgb;
            }
        }
        false
    }

    /// 転載の画像に C2PA署名が無いか（第5章 2.3 の「照合データの除去」の材料）。
    pub(crate) fn c2pa_missing(path: &Path) -> bool {
        Inspector::inspect(path, None, None, &[], None)
            .map(|i| i.existing == ExistingSignature::None)
            .unwrap_or(true)
    }
}

/// `Inspection` の透かしの値を16進に（soft-binding の値と比べる）。
pub trait WatermarkHex {
    fn watermark_id_hex(&self) -> Option<String>;
}

impl WatermarkHex for Inspection {
    fn watermark_id_hex(&self) -> Option<String> {
        self.watermark_id.map(|id| {
            core_common::hash::hex(&core_mark::watermark::SoftBindingValue::from_work_id(id).bits)
        })
    }
}

/// 個人のルートの指紋（今と過去。公開鍵の SHA-256 の16進。core-identity の段1設計 決め23、本ブロックの決め39）。
pub trait OwnRootsHex {
    fn own_root_fingerprints(&self) -> Vec<String>;
}

impl OwnRootsHex for core_identity::signer::IdentitySigner {
    fn own_root_fingerprints(&self) -> Vec<String> {
        use core_store::jws::RecordSigner as _;
        self.own_roots()
            .iter()
            .filter_map(|r| core_store::jws::root_fingerprint(r).ok())
            .map(|f| core_common::hash::hex(&f))
            .collect()
    }
}
