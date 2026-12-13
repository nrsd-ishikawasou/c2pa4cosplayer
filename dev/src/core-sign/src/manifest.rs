// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! マニフェストの作成と C2PA署名（第3章 3.1・3.4・3.8。段1設計 6〜8）。

use std::io::Cursor;
use std::path::Path;

use c2pa::assertions::{
    Action, Actions, DigitalSourceType, SoftBinding, SoftBindingBlock, SoftBindingScope,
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
        // 第3章 3.4「全体」：操作の記録の allActionsIncluded を真に。c2pa 0.92 は足した操作を始まりの操作（c2pa.opened。
        // 設定で真になる）と別の記録に置き、そちらには設定の真を付けないので、自分で組んで真にする（段1設計 決め64 の PS9）
        let mut acts = Actions::new();
        for spec in &input.actions {
            for action in actions_of(spec)? {
                acts = acts.add_action(action);
            }
        }
        if !acts.actions().is_empty() {
            acts.all_actions_included = Some(true);
            b.add_assertion(Actions::LABEL_VERSIONED, &acts)
                .map_err(|e| {
                    tracing::warn!(error = %e, "action");
                    sig(7)
                })?;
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

    /// 墨消しの URI（第3章 3.8 の「墨消しの対象」）：原本が持ち込む全マニフェストの、名と中身で選ぶアサーションと、
    /// claim と素材のサムネイル。同じ名の2つ目からは番号つきの名（`stds.exif__1`）で指す（c2pa-rs の読み手は元の名と
    /// 番号を分けて持つ。manifest.rs の `ManifestAssertion::new(base_label…).set_instance(…)`。段1設計 決め62）。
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
                if redact_by(a.label(), a.value().ok()) {
                    out.push(assertion_uri(label, &a.label_with_instance()));
                }
            }
            // サムネイル：識別子は c2pa-rs の絶対の URI（素材のサムネイルは素材のマニフェストの claim のサムネイルを
            // 指すことがある）
            let thumbs = m
                .thumbnail_ref()
                .into_iter()
                .chain(m.ingredients().iter().filter_map(|i| i.thumbnail_ref()));
            for t in thumbs {
                if let Some((ml, al)) = split_assertion_uri(&t.identifier) {
                    if al.starts_with("c2pa.thumbnail.") {
                        out.push(assertion_uri(&ml, &al));
                    }
                }
            }
        }
        out.sort();
        out.dedup();
        out
    }
}

/// 名の頭で、中身を見ずに残すアサーション（第3章 3.8）。
const KEEP_PREFIXES: &[&str] = &[
    "c2pa.actions",
    "c2pa.hash.",
    "c2pa.ingredient",
    "c2pa.soft-binding",
    "cawg.identity",
    "c2pa.training-mining",
    "cawg.training-mining",
    "jp.nrsd.",
];

/// 名の頭で墨消しするアサーション（メタデータとサムネイル。第3章 3.8）。
const REDACT_PREFIXES: &[&str] = &[
    "c2pa.metadata",
    "stds.exif",
    "stds.iptc",
    "stds.schema-org.CreativeWork",
    "cawg.metadata",
    "c2pa.thumbnail.",
];

/// 中身で選ぶ鍵（名前空間の前置きを除いた名。大文字と小文字は問わない。第3章 3.8）：位置、機器、人の名。
const IDENTIFYING_KEYS: &[&str] = &[
    "latitude",
    "longitude",
    "altitude",
    "locationcreated",
    "locationshown",
    "city",
    "sublocation",
    "provincestate",
    "countryname",
    "countrycode",
    "lensmake",
    "lensmodel",
    "serialnumber",
    "bodyserialnumber",
    "lensserialnumber",
    "cameraserialnumber",
    "cameraownername",
    "ownername",
    "artist",
    "creator",
    "author",
    "copyright",
];

/// 前置きつきでだけ当てる場所の鍵（XMP の photoshop と IPTC Core。前置きの無い `State` 等の一般の語と分ける）。
const PREFIXED_LOCATION_KEYS: &[(&str, &str)] = &[
    ("photoshop", "State"),
    ("photoshop", "Country"),
    ("Iptc4xmpCore", "Location"),
];

/// 素材のマニフェストのアサーションを墨消しするか（第3章 3.8。名の頭で決まらなければ中身の鍵で）。
pub(crate) fn redact_by(label: &str, value: Option<&Value>) -> bool {
    if KEEP_PREFIXES.iter().any(|p| label.starts_with(p)) {
        return false;
    }
    if REDACT_PREFIXES.iter().any(|p| label.starts_with(p)) {
        return true;
    }
    value.is_some_and(identifying_keys)
}

/// 値の中に、位置・機器・人の名の鍵が1つでもあるか（入れ子もたどる）。`GPS` は頭の一致、`Make`・`Model` は EXIF の
/// 書き方（頭が大文字）だけ（AI の型の名の `model` 等と分ける）。
pub(crate) fn identifying_keys(v: &Value) -> bool {
    match v {
        Value::Object(map) => map.iter().any(|(k, v)| {
            let (prefix, name) = match k.rsplit_once(':') {
                Some((p, n)) => (Some(p), n),
                None => (None, k.as_str()),
            };
            let lower = name.to_ascii_lowercase();
            lower.starts_with("gps")
                || IDENTIFYING_KEYS.contains(&lower.as_str())
                || name == "Make"
                || name == "Model"
                || prefix.is_some_and(|p| PREFIXED_LOCATION_KEYS.contains(&(p, name)))
                || identifying_keys(v)
        }),
        Value::Array(a) => a.iter().any(identifying_keys),
        _ => false,
    }
}

/// アサーションの URI（c2pa-rs の `to_assertion_uri` と同じ絶対の形）。
fn assertion_uri(manifest: &str, assertion: &str) -> String {
    format!("self#jumbf=/c2pa/{manifest}/c2pa.assertions/{assertion}")
}

/// `self#jumbf=/c2pa/<マニフェストの名>/c2pa.assertions/<名>`（先頭の `/` の無い形も）をマニフェストの名とアサーションの
/// 名に分ける。
fn split_assertion_uri(uri: &str) -> Option<(String, String)> {
    let path = uri
        .split_once('=')
        .map_or(uri, |(_, p)| p)
        .trim_start_matches('/');
    let rest = path.strip_prefix("c2pa/")?;
    let (manifest, assertion) = rest.split_once("/c2pa.assertions/")?;
    Some((manifest.to_string(), assertion.to_string()))
}
