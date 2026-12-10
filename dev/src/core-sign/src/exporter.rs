// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-161・B-168：書き出しの流れ（第3章 8.1 の14段、9、11。段1設計 13・14）。

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use base64::Engine as _;
use core_common::error::Event;
use core_common::text::Lang;
use core_identity::identity::IdentityStore;
use core_identity::keystore::Keystore;
use core_image::color::ColorEngine;
use core_image::encode::EncodeSettings;
use core_image::metadata::{KeepFields, Metadata};
use core_image::resample::{Lanczos3, Resampler, Size};
use core_image::{Decoder, Format, Image};
use core_mark::{Embedder, Watermark};
use core_net::http::Http;
use core_render::contrast::Wcag;
use core_render::render::Renderer;
use core_render::shape::HarfRustShaper;
use core_render::Fonts;
use core_rights::{Enclosure, PermittedScope};
use core_store::chain::Chain;
use core_store::paths::Paths;
use core_store::work_index::WorkIndex;
use core_work::{ExportItem, Exporting, PresetId, RenderCtx, Session};

use crate::fitter::{SizeFitter, StepDown};
use crate::inspector::{ExistingSignature, Inspector};
use crate::manifest::{cawg_metadata, ActionSpec, ManifestBuilder, ManifestInput};
use crate::model::*;
use crate::naming::PlannedName;
use crate::queue::ExportQueue;
use crate::signer::{cawg_role, NrsdSigner, TsHook};
use crate::timestamps::TsaCredential;
use crate::works::Works;
use crate::{now, rfc3339, sig, sto, C2PA_VERSION};

/// 第3章 8.1 の段（失敗の一覧に出す）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum Stage {
    Load,
    Fingerprint,
    Resize,
    VisibleSignature,
    StripMetadata,
    Watermark,
    OutputHash,
    Encode,
    Manifest,
    Sign,
    WriteTemp,
    Record,
    Readback,
    Finalize,
}

/// 呼ぶ側が1回作る環境（段1設計 13）。
pub struct ExportEnv {
    pub paths: Paths,
    pub chain: Arc<Chain>,
    pub work_index: Arc<WorkIndex>,
    pub identity: Arc<IdentityStore>,
    pub keystore: Arc<Keystore>,
    pub watermark: Arc<dyn Watermark>,
    pub color: Box<dyn ColorEngine>,
    /// 色の変換の部品の名前と版（作品データの `app`。呼ぶ側が渡す）。
    pub color_engine_name: String,
    pub fonts: Arc<Fonts>,
    pub keep: KeepFields,
    pub app_version: String,
    pub pdq_threshold: u32,
    pub http: Option<Arc<Http>>,
    pub tsa_set: Vec<TsaCredential>,
    /// 時刻証明の口（時計を持つ。段1設計 決め25）。
    pub timestamps: Arc<crate::timestamps::Timestamps>,
    /// 一括処理の ID（書き出しを始めた端末が1回ごとに作る UUID v7。作品の連鎖の名前。第1章 8.3、第3章 7.2。
    /// 段1設計 決め30）。
    pub batch_id: uuid::Uuid,
    pub lang: Lang,
    /// 権利の記載の値（core-rights の `rights_fields`。許可範囲は一括で1つなので呼ぶ側が1回作る）。
    pub rights_fields: Option<core_rights::RightsFields>,
    /// 承認書・共同の権利の書面の発行者の個人のルート（SHA-256）。素材の③の判定。
    pub known_roots: Vec<String>,
    pub assets_dir: PathBuf,
}

/// 処理の一覧に出す知らせ（第3章 2 の色の行、8.4「除去の結果を処理の一覧で示す」。段1設計 決め24、段2設計 B1）。
/// 誤りではないので `Event` にしない。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportNote {
    /// 文言の鍵（`core.sign.note.*`）。
    pub key: String,
}

/// 書き出しに使う承認書と共同の権利の書面（`Exporter::rights_documents`）。
pub(crate) struct RightsDocs {
    pub grant: Option<GrantSummary>,
    /// 素材として添える承認書（名前とファイルのバイト）。
    pub grant_doc: Option<(String, Vec<u8>)>,
    pub co_rights: Option<CoRights>,
}

/// 書き出した1枚：作品データと処理の一覧の知らせ。
#[derive(Clone, Debug)]
pub struct Exported {
    pub data: WorkData,
    pub notes: Vec<ExportNote>,
}

/// 除去の結果と色の知らせから、処理の一覧の知らせを作る（位置、機器の番号・所有者・メーカーの領域、読めない ICC）。
pub(crate) fn notes_of(
    strip: &core_image::metadata::StripReport,
    color: Option<&Event>,
) -> Vec<ExportNote> {
    use core_image::metadata::Removed;
    let note = |k: &str| ExportNote { key: k.into() };
    let mut v = Vec::new();
    if strip
        .removed
        .iter()
        .any(|r| matches!(r, Removed::Gps | Removed::PlaceNames))
    {
        v.push(note("core.sign.note.location_removed"));
    }
    if strip.removed.iter().any(|r| {
        matches!(
            r,
            Removed::Serials | Removed::OwnerName | Removed::MakerNote
        )
    }) {
        v.push(note("core.sign.note.device_removed"));
    }
    if color.is_some() {
        v.push(note("core.sign.note.icc_unusable"));
    }
    v
}

#[derive(Clone, Debug)]
pub struct ExportFailure {
    pub stage: Stage,
    pub event: Event,
}

pub struct Exporter;

fn year_of(iso: &str) -> i32 {
    iso.get(..4).and_then(|y| y.parse().ok()).unwrap_or(2026)
}

/// EXIF の DateTimeOriginal（`YYYY:MM:DD HH:MM:SS`）の日。
pub(crate) fn exif_day(s: &str) -> Option<time::Date> {
    let mut it = s.get(..10)?.split(':');
    let y: i32 = it.next()?.parse().ok()?;
    let m: u8 = it.next()?.parse().ok()?;
    let d: u8 = it.next()?.parse().ok()?;
    time::Date::from_calendar_date(y, time::Month::try_from(m).ok()?, d).ok()
}

impl Exporter {
    /// B-161：1枚の書き出し（第3章 8.1 段1〜14）。`enclosure` は受け渡し用（先に作る）。
    #[allow(clippy::too_many_arguments)]
    pub fn export_one(
        env: &ExportEnv,
        queue: &ExportQueue,
        session: &Session,
        item: &ExportItem,
        planned: &PlannedName,
        scope: &PermittedScope,
        enclosure: Option<&Enclosure>,
    ) -> Result<Exported, ExportFailure> {
        let fail = |stage: Stage, event: Event| ExportFailure { stage, event };
        let identity = env.identity.current().ok_or_else(|| {
            fail(
                Stage::Sign,
                Event::new(core_common::error::Category::AUT, 2),
            )
        })?;
        let photo = session
            .photos
            .iter()
            .find(|p| p.index == item.photo)
            .cloned()
            .ok_or_else(|| fail(Stage::Load, sto(15)))?;
        let original_path = PathBuf::from(&photo.path);
        let preset_id = item.preset.clone();
        let is_delivery = preset_id.is_delivery();

        // 段1：読み込み（向きの正規化）。既存の C2PA署名の分類（第3章 2）。
        let insp = Inspector::inspect(
            &original_path,
            Some(&env.identity),
            None,
            &env.known_roots,
            None,
        )
        .map_err(|e| fail(Stage::Load, e))?;
        match insp.existing {
            ExistingSignature::Stranger => return Err(fail(Stage::Load, sig(4))),
            ExistingSignature::Tampered => return Err(fail(Stage::Load, sig(5))),
            _ => {}
        }
        let header = Decoder::probe(&original_path).map_err(|e| fail(Stage::Load, e))?;
        let original_format = header.format.ok_or_else(|| {
            fail(
                Stage::Load,
                Event::new(core_common::error::Category::IMG, 6),
            )
        })?;
        let mut image = Decoder::decode(&original_path).map_err(|e| fail(Stage::Load, e))?;
        // 読めない ICC を sRGB とみなした知らせ（第3章 2 の色の行。IMG-009。処理の一覧へ）
        let color_note = image.color_notice();
        // 承認書と共同の権利の書面（第2章 5.1・5.4、第3章 3.1・7.2。段1設計 決め23、段2設計 項2・B2）。合わない承認書は
        // 重い段の前に止める（SIG-008）
        let RightsDocs {
            grant: grant_summary,
            grant_doc,
            co_rights,
        } = Self::rights_documents(&env.identity, session, &image.capture)
            .map_err(|e| fail(Stage::Load, e))?;
        let mut actions: Vec<ActionSpec> = Vec::new();
        if image.orientation_applied {
            actions.push(ActionSpec::Orientation);
        }

        // 段2：原本の指紋。
        let original_sha = core_common::hash::sha256_file(&original_path)
            .map_err(|_| fail(Stage::Fingerprint, sto(15)))?;
        let original_sha_hex = core_common::hash::hex(&original_sha);
        let original_pdq = core_hash::pdq::Pdq::hash(&image.to_pixels8()).ok();
        let (ow, oh) = (image.width, image.height);

        // 段3：縮小と色（SNS 用）。
        let format = if is_delivery {
            original_format
        } else {
            Format::Jpeg
        };
        if let Some(target) = item.target {
            if target.width != image.width || target.height != image.height {
                image = Lanczos3.resize(&image, target);
                actions.push(ActionSpec::Resized);
            }
        }
        if !is_delivery {
            let srgb = core_image::color::srgb_icc().map_err(|e| fail(Stage::Resize, e))?;
            let was_srgb = image.icc.as_ref().map(|i| *i == srgb).unwrap_or(true);
            if !was_srgb {
                image = env
                    .color
                    .to_srgb(&image)
                    .map_err(|e| fail(Stage::Resize, e))?;
                actions.push(ActionSpec::AdjustedColor);
            }
        }

        // 段4：可視署名。
        let mut ictx = session.inserts.clone();
        ictx.work_id = item.work_id.display();
        ictx.license_short = Some(scope.short());
        let rctx = RenderCtx {
            fonts: &env.fonts,
            shaper: &HarfRustShaper,
            contrast: &Wcag,
            lang: env.lang,
            assets_dir: env.assets_dir.clone(),
        };
        let bg = image.to_pixels8();
        let placed = Exporting::render_export(
            &rctx,
            session,
            &photo,
            &preset_id,
            Size {
                width: image.width,
                height: image.height,
            },
            &ictx,
            Some(&bg),
        )
        .map_err(|e| fail(Stage::VisibleSignature, e))?;
        if !placed.is_empty() {
            image = Renderer::composite(&image, &placed, env.color.as_ref())
                .map_err(|e| fail(Stage::VisibleSignature, e))?;
            actions.push(ActionSpec::VisibleSignature);
        }

        // 段6：不可視透かし（段5の除去は符号化の後のバイトに掛かる）。
        let (image, soft) = Embedder::embed_image(env.watermark.as_ref(), &image, item.work_id)
            .map_err(|e| fail(Stage::Watermark, e))?;
        actions.push(ActionSpec::Watermarked);
        let image = if is_delivery { image } else { image.to_8bit() };

        // 段7：出力の画素（ISCC の元）。PDQ は出力のファイルを読み戻した画素で取る（段12。再圧縮の後の画素が照合の対象）。
        let pixels8 = image.to_pixels8();

        // 段8：符号化と権利の記載。
        let rights_fields = match &env.rights_fields {
            Some(f) => f.clone(),
            None => core_rights::RightsFields {
                dc_creator: vec![identity.handle.clone()],
                credit: identity.handle.clone(),
                dc_rights: format!("© {} {}", now().year(), identity.handle),
                web_statement: format!("{}en/rights/", core_rights::BASE_URL),
                usage_terms: vec![("en".into(), scope.short())],
                licensor_urls: identity
                    .accounts
                    .iter()
                    .map(|a| a.url.canonical.clone())
                    .collect(),
                exif_artist: identity.handle.clone(),
                exif_copyright: format!("© {} {}", now().year(), identity.handle),
                title: session.inserts.shoot.clone(),
            },
        };
        let img_fields = core_image::xmp::RightsFields {
            dc_creator: rights_fields.dc_creator.clone(),
            photoshop_credit: rights_fields.credit.clone(),
            dc_rights: rights_fields.dc_rights.clone(),
            xmp_rights_web_statement: rights_fields.web_statement.clone(),
            xmp_rights_usage_terms: rights_fields.usage_terms.clone(),
            plus_licensor: rights_fields.licensor_urls.clone(),
            dc_title: rights_fields.title.clone().unwrap_or_default(),
            exif_artist: rights_fields.exif_artist.clone(),
            exif_copyright: rights_fields.exif_copyright.clone(),
        };
        let preset = session
            .export_presets
            .iter()
            .find(|p| p.id == preset_id)
            .cloned();
        let settings = if is_delivery {
            EncodeSettings::for_delivery(format).with_icc(image.icc.clone())
        } else {
            EncodeSettings::for_social().with_icc(core_image::color::srgb_icc().ok())
        };
        let keep_fields = core_image::exif::CaptureFields {
            date_time_original: if env.keep.date_time {
                image.capture.date_time_original.clone()
            } else {
                None
            },
            make: if env.keep.camera_model {
                image.capture.make.clone()
            } else {
                None
            },
            model: if env.keep.camera_model {
                image.capture.model.clone()
            } else {
                None
            },
        };
        let tiff_tags = (format == Format::Tiff)
            .then(|| core_image::encode::tiff_tags_of(&img_fields, &keep_fields));
        let fitted = StepDown
            .fit(
                &image,
                format,
                &settings,
                preset.as_ref().and_then(|p| p.max_bytes),
                preset.as_ref().map(|p| p.quality_floor).unwrap_or(80),
                tiff_tags.as_ref(),
            )
            .map_err(|e| fail(Stage::Encode, e))?;
        actions.push(ActionSpec::Transcoded);
        let mut bytes = fitted.bytes;
        if format != Format::Tiff {
            // 段5：撮影情報の除去と権利の記載（第3章 3.6・8.4）。出力は画素から書き直したので撮影の項目を持たない。
            // 残す項目は原本から（`keep_fields`）。前は出力のバイトから取っていて、撮影日時と機種が残らなかった（段2設計 Z2）
            bytes = Metadata::write_rights_metadata(&bytes, &img_fields, &keep_fields)
                .map_err(|e| fail(Stage::Encode, e))?;
        }
        // 除いた項目は原本の区画から求めて処理の一覧へ（8.4。段2設計 B1）。区画を読めない形式は報告なし
        let strip_report = std::fs::read(&original_path)
            .ok()
            .and_then(|b| Metadata::strip_capture_metadata(&b, env.keep).ok())
            .map(|(_, r, _)| r)
            .unwrap_or_default();
        actions.push(ActionSpec::EditedMetadata);
        let iscc = Self::output_iscc(&pixels8, &bytes);

        // 段9：マニフェスト。
        let redactions = if matches!(insp.existing, ExistingSignature::None) {
            Vec::new()
        } else {
            ManifestBuilder::redaction_uris(&original_path)
        };
        if !redactions.is_empty() {
            actions.push(ActionSpec::Redacted(redactions.clone()));
        }
        let text_hashes: Vec<(String, String)> = session.reference.files.clone();
        let enclosure_hashes = enclosure.map(|e| {
            e.hashes
                .iter()
                .map(|(n, h)| (n.clone(), core_common::hash::hex(h)))
                .collect::<Vec<_>>()
        });
        let nrsd = NrsdRights {
            work_id: item.work_id.display(),
            iscc: iscc.as_ref().map(|c| c.composite.clone()),
            original_sha256: original_sha_hex.clone(),
            original_px: (ow, oh),
            scope_id: scope.short(),
            scope_version: enclosure.map(|e| e.scope_version).unwrap_or(0),
            enclosure_sha256: enclosure_hashes.clone(),
            // 書面が無ければ記名しない（第2章 5.1「書面は作れない…記名せず」。段2設計 B2）
            co_rights_holder: co_rights.as_ref().map(|c| c.handle.clone()),
            co_rights_document_sha256: co_rights.as_ref().map(|c| c.document_sha256.clone()),
            grantor: session.inserts.grantor.as_ref().map(|p| p.handle.clone()),
            grant: grant_summary.clone(),
            ref_version: session.reference.version,
            text_file_hashes: text_hashes.clone(),
            shoot: session.inserts.shoot.clone(),
            watermark: true,
        };
        let title = planned
            .final_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("output")
            .to_string();
        let thumb = thumbnail_jpeg(&image).unwrap_or_default();
        let input = ManifestInput {
            format,
            title: title.clone(),
            app_version: env.app_version.clone(),
            original_path: &original_path,
            original_format,
            actions,
            soft_binding_value: soft.bits.clone(),
            rights: nrsd,
            cawg_metadata: cawg_metadata(
                &rights_fields.dc_creator,
                &rights_fields.dc_rights,
                &rights_fields.usage_terms,
                &rights_fields.web_statement,
                &rights_fields.credit,
            ),
            ai_allowed: scope.has(core_rights::Addon::A3),
            date_time_original: keep_fields.date_time_original.clone(),
            thumbnail_jpeg: thumb,
            redactions,
            grant_doc: grant_doc.clone(),
            tsa_roots_pem: env.tsa_set.iter().flat_map(|c| c.roots.clone()).collect(),
        };
        let mut builder = ManifestBuilder::build(&input).map_err(|e| fail(Stage::Manifest, e))?;

        // 段10：C2PA署名と時刻証明。
        let certs = vec![identity.signing_cert.clone(), identity.root_cert.clone()];
        let role = cawg_role(identity.role);
        let hook = env.http.as_ref().map(|h| TsHook {
            http: h.as_ref(),
            tsa_set: env.tsa_set.clone(),
            timestamps: env.timestamps.as_ref(),
        });
        let (output, manifest, ts_responses, pending) = env
            .keystore
            .with_signing_key(|pkcs8| {
                let signer = NrsdSigner::new(pkcs8, certs.clone(), Some(role), hook)?;
                let (o, m) =
                    ManifestBuilder::sign_with_timestamp(&mut builder, &signer, format, &bytes)?;
                let pending = signer.was_pending() || env.http.is_none();
                Ok((o, m, signer.take_responses(), pending))
            })
            .map_err(|e| fail(Stage::Sign, e))?;

        // 段11：一時の名前で書く（待ち行列に先に書く）。
        if let Some(dir) = planned.final_path.parent() {
            std::fs::create_dir_all(dir).map_err(|_| fail(Stage::WriteTemp, sto(6)))?;
        }
        queue
            .add_temp(&planned.temp_path)
            .map_err(|e| fail(Stage::WriteTemp, e))?;
        write_sync(&planned.temp_path, &output).map_err(|e| fail(Stage::WriteTemp, e))?;

        // 段12：出力の SHA-256・PDQ と作品データ。
        let output_sha = core_common::hash::sha256(&output);
        let pdq = Decoder::decode(&planned.temp_path)
            .and_then(|img| core_hash::pdq::Pdq::hash(&img.to_pixels8()))
            .map_err(|e| fail(Stage::OutputHash, e))?;
        let created_at = rfc3339(now());
        let data = WorkData {
            schema: SCHEMA_WORK.to_string(),
            id: WorkIdRecord::of(item.work_id),
            stream: if is_delivery {
                Stream::Delivery
            } else {
                Stream::Sns
            },
            original: Original {
                sha256: original_sha_hex,
                format: original_format.extension().to_string(),
                width: ow,
                height: oh,
                pdq: original_pdq.as_ref().map(|p| p.to_hex()),
                pdq_quality: original_pdq.as_ref().map(|p| p.quality),
                path: photo.path.clone(),
                versions: Works::paired_raw(&original_path)
                    .and_then(|raw| {
                        let h = core_common::hash::sha256_file(&raw).ok()?;
                        Some(vec![OriginalVersion {
                            sha256: core_common::hash::hex(&h),
                            path: raw.to_string_lossy().to_string(),
                            kind: "raw".into(),
                            at: created_at.clone(),
                        }])
                    })
                    .unwrap_or_default(),
                date_time_original: image.capture.date_time_original.clone(),
            },
            output: Output {
                sha256: core_common::hash::hex(&output_sha),
                format: format.extension().to_string(),
                width: image.width,
                height: image.height,
                pdq: pdq.to_hex(),
                pdq_quality: Some(pdq.quality),
                iscc: iscc.as_ref().map(|c| c.composite.clone()),
                iscc_content: iscc.as_ref().map(|c| c.content.clone()),
                file_name: title,
                original_name: Path::new(&photo.path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_string(),
                name_fix: planned.fix.as_ref().map(|f| NameFixRecord {
                    from: f.from.clone(),
                    to: f.to.clone(),
                    reason: f.reason.clone(),
                }),
                locations: vec![planned
                    .final_path
                    .parent()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_default()],
            },
            manifest: base64::engine::general_purpose::STANDARD.encode(&manifest),
            rights: Rights {
                scope_id: scope.short(),
                scope_version: enclosure.map(|e| e.scope_version).unwrap_or(0),
                enclosure_hashes,
                ref_version: session.reference.version,
                text_file_hashes: text_hashes,
            },
            // 第3章 7.2：共同の権利者のハンドルネームと個人のルートの指紋、共同の権利の書面のハッシュ（段1設計 決め23）
            co_rights: co_rights.clone(),
            grantor: session.inserts.grantor.as_ref().map(|p| p.handle.clone()),
            signer: SignerRecord {
                cert_serial: identity.signing_serial.clone(),
                // 第3章 7.2 の「個人のルートの指紋」（公開鍵の SHA-256。core-identity の段1設計 決め23）
                root_sha256: crate::root_fingerprint_hex(&identity.root_cert)
                    .map_err(|e| fail(Stage::Record, e))?,
            },
            tsa: TsaRecord {
                state: if pending {
                    TsaState::Pending
                } else {
                    TsaState::Attached
                },
                responses: ts_responses
                    .iter()
                    .map(|r| TsResponseRecord {
                        tsa_id: r.tsa_id.clone(),
                        gen_time: rfc3339(r.info.gen_time),
                        response_b64: base64::engine::general_purpose::STANDARD
                            .encode(&r.response_der),
                        root_sha256: Some(r.root_sha256.clone()),
                    })
                    .collect(),
            },
            app: AppInfo {
                app_version: env.app_version.clone(),
                c2pa_version: C2PA_VERSION.to_string(),
                watermark_variant: format!("{:?}", env.watermark.model_info().variant),
                watermark_model_version: env.watermark.model_info().model_version.clone(),
                color_engine: env.color_engine_name.clone(),
                pdq_threshold: env.pdq_threshold,
            },
            created_at: created_at.clone(),
            duplicate_of: item.duplicate_of.map(|d| d.display()),
            ingredients: match insp.existing {
                ExistingSignature::None => Vec::new(),
                e => vec![IngredientRecord {
                    title: original_path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("")
                        .to_string(),
                    relationship: "parentOf".into(),
                    classification: format!("{e:?}"),
                    signer_root_sha256: insp.signer.as_ref().and_then(|s| s.root_sha256.clone()),
                    signer_handle: insp.signer.as_ref().map(|s| s.handle.clone()),
                }],
            },
            shoot: session.inserts.shoot.clone(),
            batch_id: env.batch_id.to_string(),
        };
        let works = Works::new(
            env.chain.clone(),
            env.work_index.clone(),
            env.paths.data_dir(),
        );
        if let Err(e) = works.append_work(&data, year_of(&created_at)) {
            let _ = std::fs::remove_file(&planned.temp_path);
            let _ = queue.remove_temp(&planned.temp_path);
            return Err(fail(Stage::Record, e));
        }

        // 段13：読み戻しの検証。
        if let Err(e) =
            Inspector::verify_readback(&planned.temp_path, &data, env.watermark.as_ref())
        {
            let _ = std::fs::remove_file(&planned.temp_path);
            let _ = queue.remove_temp(&planned.temp_path);
            return Err(fail(Stage::Readback, e));
        }

        // 段14：名前の確定。
        Self::finalize(&planned.temp_path, &planned.final_path, queue)
            .map_err(|e| fail(Stage::Finalize, e))?;
        // 段15（撮影の記録への書き込み）は呼ぶ側（app-client）が `Exporting::mark_exported` で行う（段1設計 20。本関数は撮影を読むだけ）。
        Ok(Exported {
            data,
            notes: notes_of(&strip_report, color_note.as_ref()),
        })
    }

    /// 承認書の要旨と共同の権利の書面（第2章 5.1・5.4。段1設計 決め23、段2設計 項2・B2）。承認書が写真の撮影日・作業の
    /// 撮影の名前に合わない、取り消された、見つからなければ SIG-008（撮影日が無い写真は書き出しの日で見る）。共同の権利の
    /// 書面は、相手の告知コードが作業の共同の権利者と同じで、取り消されておらず、両者の署名がそろった物（無ければ無し）。
    pub(crate) fn rights_documents(
        identity: &IdentityStore,
        session: &Session,
        capture: &core_image::exif::CaptureFields,
    ) -> Result<RightsDocs, Event> {
        use core_identity::grants::{GrantKind, Grants};
        let grants = Grants::new(identity);
        let sha = |b: &[u8]| core_common::hash::hex(&core_common::hash::sha256(b));
        // 個人のルートの指紋（core-identity の `active_for` と同じ：公開鍵の SHA-256。core-identity の段1設計 決め23）
        let root_fp = |b64: &str| {
            base64::engine::general_purpose::STANDARD
                .decode(b64)
                .ok()
                .and_then(|d| crate::root_fingerprint_hex(&d).ok())
        };
        let mut grant_doc = None;
        let grant = match session.grant {
            None => None,
            Some(g) => {
                let id = g.to_string();
                let doc = grants.by_id(&id).ok_or_else(|| sig(8))?;
                let bytes = grants.bytes_of(&id).ok_or_else(|| sig(8))?;
                let issuer = root_fp(&doc.issuer.root_cert).ok_or_else(|| sig(8))?;
                let day = capture
                    .date_time_original
                    .as_deref()
                    .and_then(exif_day)
                    .unwrap_or_else(|| now().date());
                let shoot = session.inserts.shoot.clone().unwrap_or_default();
                if !grants
                    .active_for(&issuer, &shoot, day)
                    .iter()
                    .any(|d| d.id == id)
                {
                    return Err(sig(8));
                }
                let summary = GrantSummary {
                    handle: doc.issuer.handle.clone(),
                    notice_code: doc.issuer.notice_code.clone(),
                    scope: doc.scope.clone(),
                    term: doc.term.clone(),
                    sha256: sha(&bytes),
                };
                grant_doc = Some((format!("{id}.json"), bytes));
                Some(summary)
            }
        };
        let co = session.coholder.as_ref().and_then(|p| {
            grants
                .list()
                .into_iter()
                .filter(|d| {
                    d.kind == GrantKind::CoRights
                        && d.signatures.len() >= 2
                        && !grants.is_revoked(&d.id)
                })
                .find_map(|d| {
                    let partner = [Some(&d.issuer), d.co_party.as_ref()]
                        .into_iter()
                        .flatten()
                        .find(|x| x.notice_code == p.notice_code)?
                        .clone();
                    Some(CoRights {
                        handle: partner.handle.clone(),
                        root_sha256: root_fp(&partner.root_cert)?,
                        document_sha256: sha(&grants.bytes_of(&d.id)?),
                    })
                })
        });
        Ok(RightsDocs {
            grant,
            grant_doc,
            co_rights: co,
        })
    }

    /// 段14：名前の確定（第3章 8.1、11。段1設計 決め37）。断られたら一時のファイルと待ち行列の行を消してから断る
    /// （消せなくても断りの理由は元のまま）。
    pub(crate) fn finalize(
        temp: &Path,
        final_path: &Path,
        queue: &ExportQueue,
    ) -> Result<(), Event> {
        if let Err(e) = core_store::atomic::rename_final(temp, final_path) {
            let _ = std::fs::remove_file(temp);
            let _ = queue.remove_temp(temp);
            return Err(e);
        }
        queue.remove_temp(temp)
    }

    /// 段7：出力の ISCC。部品の誤りでは写真を止めず「なし」で続ける（台帳 IMG-002。異常検出の記録は core-hash の
    /// 決め15。段1設計 決め32）。
    pub(crate) fn output_iscc(
        pixels: &core_common::qr::Pixels8,
        bytes: &[u8],
    ) -> Option<core_hash::iscc::IsccCode> {
        match core_hash::iscc::Iscc::compute(pixels, bytes) {
            Ok(c) => Some(c),
            Err(e) => {
                tracing::warn!(error_number = %e.number_text(), "iscc: none");
                None
            }
        }
    }

    /// B-168：異常終了の後、待ち行列に載る一時の名前だけを消す（第3章 9）。
    pub fn cleanup_after_crash(queue: &ExportQueue) -> Vec<PathBuf> {
        let mut removed = Vec::new();
        for t in queue.temps() {
            if t.exists() && std::fs::remove_file(&t).is_ok() {
                removed.push(t.clone());
            }
            let _ = queue.remove_temp(&t);
        }
        removed
    }

    /// 受け渡し用の出力先の型（第4章 14.1 の受け渡し用）。
    pub fn is_delivery(p: &PresetId) -> bool {
        p.is_delivery()
    }
}

fn write_sync(path: &Path, bytes: &[u8]) -> Result<(), Event> {
    use std::io::Write;
    let mut f = std::fs::File::create(path).map_err(|_| sto(6))?;
    f.write_all(bytes).map_err(|_| sto(6))?;
    f.sync_all().map_err(|_| sto(6))
}

/// `c2pa.thumbnail.claim` 用の縮小の JPEG（長辺512）。
fn thumbnail_jpeg(image: &Image) -> Option<Vec<u8>> {
    let size = Size::fit_long(image.width, image.height, 512);
    let small = Lanczos3.resize(image, size).to_8bit();
    let mut s = EncodeSettings::for_social();
    s.jpeg_quality = 85;
    core_image::encode::Encoder::encode(&small, Format::Jpeg, &s, None).ok()
}
