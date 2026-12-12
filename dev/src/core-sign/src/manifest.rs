// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! マニフェストの作成と C2PA署名（第3章 3.1・3.4・3.8。段1設計 6〜8）。

use std::io::Cursor;
use std::path::Path;

use c2pa::assertions::{
    Action, DigitalSourceType, SoftBinding, SoftBindingBlock, SoftBindingScope,
};
use c2pa::{Builder, BuilderIntent, ClaimGeneratorInfo, Context, Signer};
use core_common::error::Event;
use core_image::Format;
use serde_json::{json, Value};

use crate::model::NrsdRights;
use crate::{sig, APP_NAME, SOFT_BINDING_ALG};

pub fn mime_of(f: Format) -> &'static str {
    match f {
        Format::Jpeg => "image/jpeg",
        Format::Png => "image/png",
        Format::Tiff => "image/tiff",
        Format::WebP => "image/webp",
    }
}

/// 第3章 3.4 の操作。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActionSpec {
    Resized,
    VisibleSignature,
    Watermarked,
    EditedMetadata,
    Orientation,
    AdjustedColor,
    Transcoded,
    Redacted(Vec<String>),
}

pub struct ManifestInput<'a> {
    pub format: Format,
    pub title: String,
    pub app_version: String,
    pub original_path: &'a Path,
    pub original_format: Format,
    pub actions: Vec<ActionSpec>,
    pub soft_binding_value: Vec<u8>,
    pub rights: NrsdRights,
    pub cawg_metadata: Value,
    pub ai_allowed: bool,
    pub date_time_original: Option<String>,
    pub thumbnail_jpeg: Vec<u8>,
    pub redactions: Vec<String>,
    /// 承認を受けた者の出力に添える承認書（書類のファイルの名前とバイト。第2章 5.1。段1設計 決め23）。
    pub grant_doc: Option<(String, Vec<u8>)>,
    /// `tsa.json` の起点（PEM）。時刻証明を付ける時だけ。
    pub tsa_roots_pem: Vec<String>,
}

pub struct ManifestBuilder;

/// c2pa の設定（段1設計 6）。`tsa_roots_pem` は `tsa.json` の起点（署名の時に c2pa が時刻証明を確かめるため）。
pub fn settings_json_with(tsa_roots_pem: &[String]) -> String {
    let mut trust = json!({"trust_config": "1.3.6.1.4.1.62558.2.1\n1.3.6.1.5.5.7.3.36\n"});
    if !tsa_roots_pem.is_empty() {
        trust["anchors"] =
            json!([{"trust_anchors": tsa_roots_pem.join("\n"), "trust_kind": "tsa"}]);
    }
    json!({
        // 署名用の証明書の EKU（第2章 3.2：c2pa-kp-claimSigning と id-kp-documentSigning）を許す（store.cfg の形）。
        "trust": trust,
        "verify": {"verify_after_sign": true, "verify_after_reading": true, "ocsp_fetch": false, "remote_manifest_fetch": false},
        "builder": {"thumbnail": {"enabled": false}, "actions": {"all_actions_included": true}}
    })
    .to_string()
}

pub fn settings_json() -> String {
    settings_json_with(&[])
}

pub fn context() -> Result<Context, Event> {
    context_with(&[])
}

pub fn context_with(tsa_roots_pem: &[String]) -> Result<Context, Event> {
    Context::new()
        .with_settings(settings_json_with(tsa_roots_pem))
        .map_err(|e| {
            tracing::warn!(error = %e, "c2pa settings");
            sig(7)
        })
}

/// `cawg.training-mining`（第3章 3.1）。
pub fn training_mining(ai_allowed: bool) -> Value {
    let v = if ai_allowed { "allowed" } else { "notAllowed" };
    json!({"entries": {
        "cawg.data_mining": {"use": v},
        "cawg.ai_inference": {"use": v},
        "cawg.ai_training": {"use": v},
        "cawg.ai_generative_training": {"use": v}
    }})
}

/// `cawg.metadata`（JSON-LD。第3章 3.1、3.6）。
pub fn cawg_metadata(
    creators: &[String],
    rights: &str,
    usage_terms: &[(String, String)],
    web_statement: &str,
    credit: &str,
) -> Value {
    json!({
        "@context": {
            "dc": "http://purl.org/dc/elements/1.1/",
            "xmpRights": "http://ns.adobe.com/xap/1.0/rights/",
            "photoshop": "http://ns.adobe.com/photoshop/1.0/"
        },
        "dc:creator": creators,
        "dc:rights": rights,
        "xmpRights:UsageTerms": usage_terms.iter().map(|(l, t)| json!({"@language": l, "@value": t})).collect::<Vec<_>>(),
        "xmpRights:WebStatement": web_statement,
        "photoshop:Credit": credit
    })
}

/// 操作の仕様を c2pa の操作にする。墨消しは URI ごとに1つの操作（`parameters.redacted` は1つの JUMBF の URI。C2PA 2.4 の
/// 18.15.4.7、c2pa-rs の `ActionParameters::redacted`。段1設計 決め60）。ほかは1つ。
fn actions_of(spec: &ActionSpec) -> Result<Vec<Action>, Event> {
    if let ActionSpec::Redacted(uris) = spec {
        return uris
            .iter()
            .map(|u| {
                Action::new("c2pa.redacted")
                    .set_reason("c2pa.PII.present")
                    .set_parameter("redacted", u.clone())
                    .map_err(|_| sig(7))
            })
            .collect();
    }
    Ok(vec![action_of(spec)?])
}

fn action_of(spec: &ActionSpec) -> Result<Action, Event> {
    let human = DigitalSourceType::HumanEdits;
    Ok(match spec {
        ActionSpec::Resized => Action::new("c2pa.resized.proportional"),
        ActionSpec::VisibleSignature => Action::new("c2pa.edited").set_source_type(human),
        ActionSpec::Watermarked => Action::new("c2pa.watermarked.bound"),
        ActionSpec::EditedMetadata => Action::new("c2pa.edited.metadata"),
        ActionSpec::Orientation => Action::new("c2pa.orientation").set_source_type(human),
        ActionSpec::AdjustedColor => Action::new("c2pa.adjustedColor")
            .set_source_type(human)
            .set_description("sRGB への変換"),
        ActionSpec::Transcoded => Action::new("c2pa.transcoded"),
        // 墨消しは `actions_of` が URI ごとに作る（ここには来ない）
        ActionSpec::Redacted(_) => return Err(sig(7)),
    })
}

impl ManifestBuilder {
    /// 第3章 3.1 のアサーションと 3.4 の操作を積む。親の素材は原本。
    pub fn build(input: &ManifestInput<'_>) -> Result<Builder, Event> {
        let mut b = Builder::from_context(context_with(&input.tsa_roots_pem)?);
        b.set_intent(BuilderIntent::Edit);
        b.set_format(mime_of(input.format));
        b.definition.title = Some(input.title.clone());
        b.definition.instance_id = format!("xmp:iid:{}", uuid::Uuid::now_v7());
        b.definition.claim_version = Some(crate::CLAIM_VERSION);
        let mut gen = ClaimGeneratorInfo::new(APP_NAME);
        gen.version = Some(input.app_version.clone());
        b.set_claim_generator_info(gen);
        // 親の素材（原本）。既に C2PA署名があればその来歴も取り込まれる。
        let mut f = std::fs::File::open(input.original_path).map_err(|_| sig(7))?;
        b.add_ingredient_from_stream(
            json!({"relationship": "parentOf", "title": input.original_path.file_name().and_then(|n| n.to_str()).unwrap_or("original")}).to_string(),
            mime_of(input.original_format),
            &mut f,
        )
        .map_err(|e| {
            tracing::warn!(error = %e, "ingredient");
            sig(7)
        })?;
        // 承認書を素材として添える（第2章 5.1。段1設計 決め23、段2設計 項2）：関係 inputTo、形式 application/json、本文は
        // 素材の data（c2pa 0.91.1 の builder.rs の試験の prompt の素材と同じ形）
        if let Some((name, bytes)) = &input.grant_doc {
            const ID: &str = "nrsd-grant.json";
            b.add_resource(ID, std::io::Cursor::new(bytes.clone()))
                .map_err(|e| {
                    tracing::warn!(error = %e, "grant resource");
                    sig(7)
                })?;
            let ing = c2pa::Ingredient::from_json(
                &json!({
                    "title": name,
                    "format": "application/json",
                    "relationship": "inputTo",
                    "data": {"format": "application/json", "identifier": ID}
                })
                .to_string(),
            )
            .map_err(|_| sig(7))?;
            b.add_ingredient(ing);
        }
        if !input.redactions.is_empty() {
            b.definition.redactions = Some(input.redactions.clone());
        }
        for spec in &input.actions {
            for action in actions_of(spec)? {
                b.add_action(action).map_err(|e| {
                    tracing::warn!(error = %e, "action");
                    sig(7)
                })?;
            }
        }
        let mut soft = SoftBinding::default();
        soft.alg = Some(SOFT_BINDING_ALG.to_string());
        soft.blocks = vec![SoftBindingBlock {
            scope: SoftBindingScope::default(),
            value: input.soft_binding_value.clone(),
        }];
        b.add_assertion(SoftBinding::LABEL, &soft)
            .map_err(|_| sig(7))?;
        b.add_assertion_json("cawg.metadata", &input.cawg_metadata)
            .map_err(|_| sig(7))?;
        b.add_assertion_json("cawg.training-mining", &training_mining(input.ai_allowed))
            .map_err(|_| sig(7))?;
        b.add_assertion_json("jp.nrsd.rights", &input.rights)
            .map_err(|_| sig(7))?;
        if let Some(d) = &input.date_time_original {
            b.add_assertion_json(
                "c2pa.metadata",
                &json!({"@context": {"exif": "http://ns.adobe.com/exif/1.0/"}, "exif:DateTimeOriginal": d}),
            )
            .map_err(|_| sig(7))?;
        }
        if !input.thumbnail_jpeg.is_empty() {
            b.set_thumbnail("image/jpeg", &mut Cursor::new(input.thumbnail_jpeg.clone()))
                .map_err(|_| sig(7))?;
        }
        Ok(b)
    }

    /// 署名して埋め込む。`source` は符号化と権利の記載を終えたバイト。返すのは（出力、マニフェスト）。
    pub fn sign_with_timestamp(
        b: &mut Builder,
        signer: &dyn Signer,
        format: Format,
        source: &[u8],
    ) -> Result<(Vec<u8>, Vec<u8>), Event> {
        let mut src = Cursor::new(source.to_vec());
        let mut dest = Cursor::new(Vec::new());
        let manifest = b
            .sign(signer, mime_of(format), &mut src, &mut dest)
            .map_err(|e| {
                tracing::warn!(error = %e, "c2pa sign");
                #[cfg(test)]
                if let c2pa::Error::InvalidManifest(r) = &e {
                    eprintln!(
                        "c2pa sign failures: {:?}",
                        r.active_manifest().map(|a| a
                            .failure()
                            .iter()
                            .map(|s| format!("{} ({})", s.code(), s.explanation().unwrap_or("")))
                            .collect::<Vec<_>>())
                    );
                } else {
                    eprintln!("c2pa sign: {e}");
                }
                sig(7)
            })?;
        Ok((dest.into_inner(), manifest))
    }

    /// 墨消しの URI（第3章 3.8）：原本の全マニフェストのメタデータのアサーション。
    pub fn redaction_uris(original_path: &Path) -> Vec<String> {
        let Ok(ctx) = context() else {
            return Vec::new();
        };
        let Ok(reader) = c2pa::Reader::from_context(ctx).with_file(original_path) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (label, m) in reader.manifests() {
            for a in m.assertions() {
                let l = a.label();
                if l.starts_with("c2pa.metadata")
                    || l.starts_with("stds.exif")
                    || l.starts_with("stds.iptc")
                {
                    out.push(format!("self#jumbf=c2pa/{label}/c2pa.assertions/{l}"));
                }
            }
        }
        out
    }
}
