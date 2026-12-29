// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-160・B-166：既存の C2PA署名の検証と分類、読み戻しの検証（第3章 2、10.2、8.1 段13。段1設計 9・16）。

use serde::Serialize;
use std::path::Path;

use c2pa::Reader;
use core_common::error::Event;
use core_common::ids::{NoticeCode, WorkId};
use core_identity::identity::IdentityStore;
use core_identity::validator::Validator;
use core_mark::{Embedder, Watermark};
use der::oid::AssociatedOid;
use der::Decode;
use x509_cert::ext::pkix::name::GeneralName;
use x509_cert::ext::pkix::SubjectAltName;
use x509_cert::Certificate;

use crate::manifest::context;
use crate::model::WorkData;
use crate::sig;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ExistingSignature {
    None,
    /// ①今か過去の個人のルート。
    OwnRoot,
    /// ②身元の記録を持たない（カメラ・現像ソフト）。
    ToolOnly,
    /// ③承認書・共同の権利の書面のある相手。
    KnownParty,
    /// ④関係のない他人の身元。
    Stranger,
    /// ⑤改ざんの番号。
    Tampered,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SignerInfo {
    pub handle: String,
    pub accounts: Vec<String>,
    /// 境界には出さない（画面は handle・accounts・serial・time・root_sha256 を見る。第2章 4.4）。
    #[serde(skip)]
    #[cfg_attr(feature = "specta", specta(skip))]
    pub cert_chain_der: Vec<Vec<u8>>,
    pub serial: String,
    pub time: Option<String>,
    /// 個人のルートの指紋（公開鍵の SubjectPublicKeyInfo の SHA-256 の16進。第2章 2.4。段1設計 決め42）。
    pub root_sha256: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IngredientInfo {
    pub title: String,
    /// 素材の関係の名：`parent_of`・`component_of`・`input_to`（C2PA 2.2 の 18.15.3 の表10。画面は文言の鍵
    /// `ingredient_relationship.<名>` を引く。段1設計 決め52）。
    pub relationship: String,
    pub has_identity: bool,
    /// 素材の署名者の個人のルートの指紋（公開鍵の SHA-256。段1設計 決め42）。第2章 4.4 の「素材の履歴」。
    pub signer_root_sha256: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Inspection {
    pub existing: ExistingSignature,
    /// 検証の状態ごとに（番号、通ったか、表にない番号（「その他」）の英語の説明）。説明は c2pa-rs の `explanation` で、
    /// 表にある番号と説明の無い状態は空（第3章 10.2「番号と英語の説明を示す」。段1設計 決め63・69：同じ番号が記録ごとに
    /// 別の説明で出るので、番号でまとめない）。
    pub validation_codes: Vec<(String, bool, Option<String>)>,
    /// 番号ごとの言葉の鍵（第3章 10.2 の表。`status_word_key`。段1設計 決め33）。画面は鍵で言葉を出し番号を添える。
    pub status_words: std::collections::BTreeMap<String, String>,
    pub state: Option<String>,
    pub signer: Option<SignerInfo>,
    pub expected_notice_code: Option<NoticeCode>,
    /// 自分の（今か過去の）ルートなら期間（今のルートは空。同じ鍵で見る。core-identity の `is_own_root`）。
    pub own_root: Option<(String, String)>,
    /// 自分のルートで、署名用の証明書の通し番号が今の物か変更の履歴にあれば、その期間（第2章 3.6。段1設計 決め43）。
    pub own_cert: Option<core_identity::identity::SerialPeriod>,
    pub ingredients: Vec<IngredientInfo>,
    pub watermark_id: Option<WorkId>,
    pub pdq: Option<String>,
    /// `pdq` の画質の点（0〜100。第3章 6 の「50未満は照合に使わず」を手がかりが見る。core-case の段2設計 DA2）。
    pub pdq_quality: Option<u8>,
    pub similar_handle: bool,
    pub has_identity_assertion: bool,
    /// マニフェストの `c2pa.soft-binding` の値（16進）。第2章 4.4 の食い違いの判定。
    pub soft_binding_value: Option<String>,
    /// 自分の出した（または取り込んだ）承認書による出力なら、その承認書の番号（`jp.nrsd.rights.grant.sha256` を
    /// core-identity の `Grants::by_hash` で引く。第2章 5.1。段1設計 決め23）。G-13 が示す。
    pub own_grant: Option<String>,
    /// `own_grant` の承認書が取り消し済み（この端末に取り消し書がある。第13章 H-23。段1設計 決め45）。
    pub own_grant_revoked: bool,
}

/// 出力の承認書の要旨の SHA-256（16進）から、この端末にある承認書の番号と取り消し済みか（第2章 5.1、第13章 H-23。
/// 段1設計 決め23・45）。
pub(crate) fn own_grant_of(identity: &IdentityStore, sha256_hex: &str) -> (Option<String>, bool) {
    let g = core_identity::grants::Grants::new(identity);
    match g.by_hash(sha256_hex) {
        Some(d) => {
            let revoked = g.is_revoked(&d.id);
            (Some(d.id), revoked)
        }
        None => (None, false),
    }
}

/// 改ざんを示さない失敗の番号（第3章 2 ⑤の除外。c2pa が Valid の判定で許す物と同じ）。
const NOT_TAMPER: [&str; 3] = [
    "signingCredential.untrusted",
    "timeStamp.untrusted",
    "claimSignature.outsideValidity",
];

/// 改ざんの印でない失敗：上の3つと、CAWG の身元の記録に閉じた失敗（`cawg.*`）、OCSP の省略。
pub fn tolerated(code: &str) -> bool {
    NOT_TAMPER.contains(&code)
        || code.starts_with("cawg.")
        || code.starts_with("signingCredential.ocsp")
}

pub struct Inspector;

/// PEM の連なりを DER に。
pub fn pem_chain_to_der(pem: &str) -> Vec<Vec<u8>> {
    Certificate::load_pem_chain(pem.as_bytes())
        .map(|v| {
            v.iter()
                .filter_map(|c| der::Encode::to_der(c).ok())
                .collect()
        })
        .unwrap_or_default()
}

/// 素材の関係の決まった名（段1設計 決め52）。c2pa の Debug の字は部品の版で変わり得るので使わない。関係が増えれば
/// ここが組めずに止まる（漏れの無い match）。
fn relationship_name(r: &c2pa::Relationship) -> &'static str {
    match r {
        c2pa::Relationship::ParentOf => "parent_of",
        c2pa::Relationship::ComponentOf => "component_of",
        c2pa::Relationship::InputTo => "input_to",
    }
}

fn cn_of(cert: &Certificate) -> Option<String> {
    const CN: der::asn1::ObjectIdentifier = der::asn1::ObjectIdentifier::new_unwrap("2.5.4.3");
    for atv in cert.tbs_certificate().subject().iter() {
        if atv.oid == CN {
            if let Ok(s) =
                der::asn1::Utf8StringRef::from_der(&der::Encode::to_der(&atv.value).ok()?)
            {
                return Some(s.to_string());
            }
            if let Ok(s) =
                der::asn1::PrintableStringRef::from_der(&der::Encode::to_der(&atv.value).ok()?)
            {
                return Some(s.to_string());
            }
        }
    }
    None
}

fn san_uris(cert: &Certificate) -> Vec<String> {
    let Some(exts) = cert.tbs_certificate().extensions() else {
        return Vec::new();
    };
    exts.iter()
        .filter(|e| e.extn_id == SubjectAltName::OID)
        .filter_map(|e| SubjectAltName::from_der(e.extn_value.as_bytes()).ok())
        .flat_map(|san| san.0.into_iter())
        .filter_map(|g| match g {
            GeneralName::UniformResourceIdentifier(u) => Some(u.to_string()),
            _ => None,
        })
        .collect()
}

fn serial_hex(cert: &Certificate) -> String {
    core_common::hash::hex(cert.tbs_certificate().serial_number().as_bytes())
}

impl Inspector {
    /// B-160。`identity` は自分のルートの判定、`known_roots` は承認書・共同の権利の書面の発行者の個人のルート（SHA-256）、`own_handle` は似た名前の注意。
    pub fn inspect(
        path: &Path,
        identity: Option<&IdentityStore>,
        watermark: Option<&dyn Watermark>,
        known_roots: &[String],
        own_handle: Option<&str>,
    ) -> Result<Inspection, Event> {
        let (watermark_id, pdq) = match core_image::Decoder::decode(path) {
            Ok(img) => {
                let wm =
                    watermark.and_then(|w| Embedder::extract_image(w, &img, true).ok().flatten());
                (wm, core_hash::pdq::Pdq::hash(&img.to_pixels8()).ok())
            }
            Err(_) => (None, None),
        };
        let pdq_quality = pdq.as_ref().map(|p| p.quality);
        let pdq = pdq.map(|p| p.to_hex());
        let mut out = Inspection {
            existing: ExistingSignature::None,
            validation_codes: Vec::new(),
            status_words: Default::default(),
            state: None,
            signer: None,
            expected_notice_code: None,
            own_root: None,
            own_cert: None,
            ingredients: Vec::new(),
            watermark_id,
            pdq,
            pdq_quality,
            similar_handle: false,
            has_identity_assertion: false,
            soft_binding_value: None,
            own_grant: None,
            own_grant_revoked: false,
        };
        let reader = match Reader::from_context(context()?).with_file(path) {
            Ok(r) => r,
            Err(e) => {
                tracing::info!(error = %e, "no manifest");
                return Ok(out);
            }
        };
        out.state = Some(format!("{:?}", reader.validation_state()));
        if let Some(results) = reader.validation_results() {
            if let Some(active) = results.active_manifest() {
                for s in active.success() {
                    Self::note_status(&mut out, s, true);
                }
                for s in active.informational() {
                    Self::note_status(&mut out, s, true);
                }
                for s in active.failure() {
                    Self::note_status(&mut out, s, false);
                }
            }
        }
        for (c, _, _) in &out.validation_codes {
            out.status_words.insert(c.clone(), Self::status_word_key(c));
        }
        // 改ざんは許されない失敗の番号で見る（state は信頼されない TSA でも Invalid になるため使わない）。
        let tampered = out
            .validation_codes
            .iter()
            .any(|(c, ok, _)| !ok && !tolerated(c));
        if let Some(m) = reader.active_manifest() {
            out.has_identity_assertion = m.assertions().iter().any(|a| {
                a.label().starts_with("cawg.identity") || a.label().starts_with("jp.nrsd.rights")
            });
            out.soft_binding_value = m
                .assertions()
                .iter()
                .find(|a| a.label().starts_with("c2pa.soft-binding"))
                .and_then(|a| a.to_assertion::<c2pa::assertions::SoftBinding>().ok())
                .and_then(|sb| sb.blocks.first().map(|b| core_common::hash::hex(&b.value)));
            let (grant, revoked) = m
                .find_assertion::<crate::model::NrsdRights>("jp.nrsd.rights")
                .ok()
                .and_then(|r| r.grant)
                .zip(identity)
                .map(|(g, ids)| own_grant_of(ids, &g.sha256))
                .unwrap_or((None, false));
            out.own_grant = grant;
            out.own_grant_revoked = revoked;
            out.ingredients = m
                .ingredients()
                .iter()
                .map(|i| IngredientInfo {
                    title: i.title().unwrap_or("").to_string(),
                    relationship: relationship_name(i.relationship()).to_string(),
                    has_identity: i.active_manifest().is_some(),
                    signer_root_sha256: i
                        .active_manifest()
                        .and_then(|label| reader.get_manifest(label))
                        .and_then(|im| im.signature_info().cloned())
                        .map(|si| pem_chain_to_der(&si.cert_chain))
                        .and_then(|chain| {
                            chain
                                .last()
                                .and_then(|r| crate::root_fingerprint_hex(r).ok())
                        }),
                })
                .collect();
            if let Some(si) = m.signature_info() {
                let chain = pem_chain_to_der(&si.cert_chain);
                let handle = chain
                    .first()
                    .and_then(|d| Certificate::from_der(d).ok())
                    .and_then(|c| cn_of(&c))
                    .unwrap_or_else(|| si.common_name.clone().unwrap_or_default());
                let accounts = chain
                    .first()
                    .and_then(|d| Certificate::from_der(d).ok())
                    .map(|c| san_uris(&c))
                    .unwrap_or_default();
                let serial = chain
                    .first()
                    .and_then(|d| Certificate::from_der(d).ok())
                    .map(|c| serial_hex(&c))
                    .unwrap_or_else(|| si.cert_serial_number.clone().unwrap_or_default());
                // 個人のルートの指紋（公開鍵の SHA-256。段1設計 決め42）
                let root_sha256 = chain
                    .last()
                    .and_then(|r| crate::root_fingerprint_hex(r).ok());
                out.expected_notice_code = core_identity::identity::expected_notice_code(&chain);
                if let (Some(id), Some(root)) = (identity, chain.last()) {
                    out.own_root = id.is_own_root(root);
                    // 自分の署名用の証明書なら期間（第2章 3.6。段1設計 決め43）
                    if out.own_root.is_some() {
                        out.own_cert = id.serial_period(&serial, root);
                    }
                }
                if let Some(h) = own_handle {
                    out.similar_handle = !handle.is_empty()
                        && Validator::skeleton(&handle) == Validator::skeleton(h)
                        && out.own_root.is_none();
                }
                out.signer = Some(SignerInfo {
                    handle,
                    accounts,
                    cert_chain_der: chain,
                    serial,
                    time: si.time.clone(),
                    root_sha256,
                });
            }
        }
        out.existing = if tampered {
            ExistingSignature::Tampered
        } else if out.own_root.is_some() {
            ExistingSignature::OwnRoot
        } else if !out.has_identity_assertion {
            ExistingSignature::ToolOnly
        } else if out
            .signer
            .as_ref()
            .and_then(|s| s.root_sha256.as_ref())
            .is_some_and(|r| known_roots.contains(r))
        {
            ExistingSignature::KnownParty
        } else {
            ExistingSignature::Stranger
        };
        Ok(out)
    }

    /// 検証の状態1つを答えに入れる。表にない番号は、その状態の c2pa-rs の英語の説明も入れる（第3章 10.2。段1設計
    /// 決め63・69）。
    pub(crate) fn note_status(
        out: &mut Inspection,
        s: &c2pa::validation_status::ValidationStatus,
        ok: bool,
    ) {
        let code = s.code().to_string();
        let why = (Self::status_word_key(&code) == "core.sign.status.other")
            .then(|| s.explanation().map(str::to_string))
            .flatten();
        out.validation_codes.push((code, ok, why));
    }

    /// B-166：第3章 10.2 の表の番号を文言の鍵に。
    pub fn status_word_key(code: &str) -> String {
        const KNOWN: [&str; 10] = [
            "claimSignature.validated",
            "assertion.dataHash.match",
            "assertion.dataHash.mismatch",
            "claimSignature.mismatch",
            "signingCredential.trusted",
            "signingCredential.untrusted",
            "claimSignature.outsideValidity",
            "claimSignature.insideValidity",
            "timeStamp.validated",
            "timeStamp.untrusted",
        ];
        if KNOWN.contains(&code) {
            format!("core.sign.status.{code}")
        } else {
            "core.sign.status.other".to_string()
        }
    }

    /// 第3章 8.1 段13：C2PA署名、透かし（元の向き）、XMP・EXIF の権利の項目、PDQ。通らなければ SIG-006 に通らなかった
    /// 確かめの名（`manifest`、`validation:<番号,…>`、`watermark`、`rights`、`pdq`）を添える（失敗の一覧で理由が分かる。
    /// 段1設計 決め57）。
    pub fn verify_readback(
        temp_path: &Path,
        expected: &WorkData,
        watermark: &dyn Watermark,
    ) -> Result<(), Event> {
        let sig6 = |why: String| {
            tracing::warn!(why = %why, "readback");
            #[cfg(test)]
            eprintln!("readback: {why}");
            let mut e = sig(6);
            e.args.push(core_common::error::Arg::Text(why));
            e
        };
        let reader = Reader::from_context(context()?)
            .with_file(temp_path)
            .map_err(|e| {
                tracing::warn!(error = %e, "readback: manifest");
                sig6("manifest".into())
            })?;
        if let Some(results) = reader.validation_results() {
            if let Some(active) = results.active_manifest() {
                let bad: Vec<String> = active
                    .failure()
                    .iter()
                    .filter(|s| !tolerated(s.code()))
                    .map(|s| s.code().to_string())
                    .collect();
                if !bad.is_empty() {
                    return Err(sig6(format!("validation:{}", bad.join(","))));
                }
            }
        }
        // 透かしの理由は、読めない・見つからない・別の番号・復号器の誤り（種類つき）に分ける（段1設計 決め71）
        let img =
            core_image::Decoder::decode(temp_path).map_err(|_| sig6("watermark:read".into()))?;
        match Embedder::extract_image(watermark, &img, false) {
            Ok(Some(id)) if id.display() == expected.id.display => {}
            Ok(Some(other)) => {
                return Err(sig6(format!("watermark:other:{}", other.display())));
            }
            Ok(None) => return Err(sig6("watermark:none".into())),
            Err(e) => {
                let kind = match e.args.first() {
                    Some(core_common::error::Arg::Text(t)) => t.clone(),
                    _ => "unknown".into(),
                };
                return Err(sig6(format!("watermark:decode:{kind}")));
            }
        }
        let bytes = std::fs::read(temp_path).map_err(|_| sig6("rights".into()))?;
        let (fields, _) = core_image::metadata::Metadata::read_rights_metadata(&bytes)
            .map_err(|_| sig6("rights".into()))?;
        if fields.dc_creator.is_empty() || fields.dc_rights.is_empty() {
            return Err(sig6("rights".into()));
        }
        let pdq = core_hash::pdq::Pdq::hash(&img.to_pixels8()).map_err(|_| sig6("pdq".into()))?;
        if pdq.to_hex() != expected.output.pdq {
            return Err(sig6("pdq".into()));
        }
        Ok(())
    }
}
