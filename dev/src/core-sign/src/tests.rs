// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 手順9：テストのコード。RFC 3161 は freetsa.org の実際の応答（tests/fixtures）を試験ベクトルにする。

use std::path::{Path, PathBuf};

use core_common::error::Category;
use der::{Decode, Encode};

use crate::ers::{root_from_reduced, Ers, EvidenceRecord, HashTree};
use crate::rfc3161::{Rfc3161, TimeStampReq};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(fixtures().join(name)).unwrap()
}

fn freetsa_roots() -> Vec<String> {
    vec![String::from_utf8(fixture("freetsa-cacert.pem")).unwrap()]
}

fn fixture_nonce() -> [u8; 8] {
    let req = TimeStampReq::from_der(&fixture("query.tsq")).unwrap();
    let n = req.nonce.unwrap();
    let b = n.as_bytes();
    let b = if b.len() > 8 { &b[b.len() - 8..] } else { b };
    let mut out = [0u8; 8];
    out[8 - b.len()..].copy_from_slice(b);
    out
}

/// マニフェストの操作を全部集める。c2pa 0.92 は始まりの操作（created の側）と足した操作（gathered の側）を
/// 別の actions のアサーションに置く。名の元は第3章 3.1 の `c2pa.actions.v2`（段1設計 決め64 の PS8）。
fn actions_assertions(m: &c2pa::Manifest) -> Vec<c2pa::assertions::Actions> {
    m.assertions()
        .iter()
        .filter(|a| a.label().starts_with("c2pa.actions"))
        .map(|a| {
            assert_eq!(a.label(), "c2pa.actions.v2", "{}", a.label_with_instance());
            a.to_assertion().unwrap()
        })
        .collect()
}

fn all_actions(m: &c2pa::Manifest) -> Vec<c2pa::assertions::Action> {
    actions_assertions(m)
        .into_iter()
        .flat_map(|a| a.actions)
        .collect()
}

/// 作った側のマニフェストの検証の番号のうち、操作の記録の物（`assertion.action.`。c2pa-rs 0.92.8 ではどれも失敗の番号）。
/// 成功・情報・失敗の3つの並びを見る（段1設計 決め66）。
fn action_codes_in(results: &c2pa::validation_results::ValidationResults) -> Vec<String> {
    let Some(active) = results.active_manifest() else {
        return Vec::new();
    };
    active
        .success()
        .iter()
        .chain(active.informational())
        .chain(active.failure())
        .map(|s| s.code().to_string())
        .filter(|c| c.starts_with("assertion.action."))
        .collect()
}

fn action_codes(reader: &c2pa::Reader) -> Vec<String> {
    reader
        .validation_results()
        .map(action_codes_in)
        .unwrap_or_default()
}

#[test]
fn rfc3161_request_matches_openssl_form() {
    let der = Rfc3161::request(b"abc", &[1, 2, 3, 4, 5, 6, 7, 8]).unwrap();
    let req = TimeStampReq::from_der(&der).unwrap();
    assert_eq!(req.version, 1);
    assert!(req.cert_req);
    assert_eq!(req.message_imprint.hashed_message.as_bytes().len(), 32);
    assert!(req.nonce.is_some());
    // openssl ts -query の形も読める。
    let theirs = TimeStampReq::from_der(&fixture("query.tsq")).unwrap();
    assert!(theirs.cert_req);
    assert_eq!(
        theirs.message_imprint.hash_algorithm.oid,
        crate::rfc3161::OID_SHA256
    );
}

#[test]
fn rfc3161_verifies_freetsa_response() {
    let message = fixture("message.txt");
    let resp = fixture("response.tsr");
    let info = Rfc3161::verify(&resp, &message, Some(&fixture_nonce()), &freetsa_roots()).unwrap();
    assert_eq!(info.gen_time.year(), 2026);
    assert_eq!(info.policy, "1.2.3.4.1");
    assert!(!info.tsa_cert.is_empty());
    assert!(info.tsa_cert_not_after > info.gen_time);
    assert!(Rfc3161::gen_time_of(&resp).is_some());
    let token = Rfc3161::token_of(&resp).unwrap();
    assert_eq!(token, info.token_der);
}

#[test]
fn rfc3161_rejects_wrong_message_nonce_and_root() {
    let message = fixture("message.txt");
    let resp = fixture("response.tsr");
    let e = Rfc3161::verify(&resp, b"other", Some(&fixture_nonce()), &freetsa_roots())
        .err()
        .unwrap();
    assert_eq!((e.category, e.number), (Category::TSA, 2));
    let e = Rfc3161::verify(&resp, &message, Some(&[9u8; 8]), &freetsa_roots())
        .err()
        .unwrap();
    assert_eq!((e.category, e.number), (Category::TSA, 2));
    // 別のルート（TSA の証明書そのものはルートでない）。
    let not_root = vec![String::from_utf8(fixture("freetsa-tsa.crt")).unwrap()];
    let e = Rfc3161::verify(&resp, &message, Some(&fixture_nonce()), &not_root)
        .err()
        .unwrap();
    assert_eq!((e.category, e.number), (Category::TSA, 2));
    // 署名を1バイト壊す。
    let mut broken = resp.clone();
    let n = broken.len();
    broken[n - 10] ^= 0xff;
    assert!(Rfc3161::verify(&broken, &message, None, &freetsa_roots()).is_err());
}

#[test]
fn ers_hash_tree_and_record_roundtrip() {
    let leaves: Vec<Vec<u8>> = (0..5u8).map(|i| vec![i; 32]).collect();
    let tree = HashTree::build(&leaves);
    let root = tree.root();
    for (i, leaf) in leaves.iter().enumerate() {
        let reduced = tree.reduced_for(i);
        assert_eq!(root_from_reduced(leaf, &reduced).unwrap(), root, "leaf {i}");
        assert!(root_from_reduced(&[7u8; 32], &reduced).is_none());
    }
    // 葉が1つ：部分木は空で、根は葉そのもの。組があれば値が1つでもハッシュする（RFC 4998 4.1・4.3。段1設計 決め61 の ER8）
    let single = HashTree::build(&leaves[..1]);
    assert!(single.reduced_for(0).is_empty());
    assert_eq!(root_from_reduced(&leaves[0], &[]).unwrap(), leaves[0]);
    let one: crate::ers::PartialHashtree =
        vec![der::asn1::OctetString::new(leaves[0].clone()).unwrap()];
    assert_eq!(
        root_from_reduced(&leaves[0], &[one]).unwrap(),
        <sha2::Sha256 as sha2::Digest>::digest(&leaves[0]).to_vec()
    );
    {
        let token = Rfc3161::token_of(&fixture("response.tsr")).unwrap();
        let ats = Ers::archive_timestamp(&leaves[..1], 0, &token).unwrap();
        assert!(ats.reduced_hashtree.is_none());
    }
    // 記録の DER の往復（時刻証明は freetsa の token を借りる）。
    let token = Rfc3161::token_of(&fixture("response.tsr")).unwrap();
    let ats = Ers::archive_timestamp(&leaves, 2, &token).unwrap();
    let renew = Ers::renewal(&ats, &token).unwrap();
    let record = Ers::record(vec![vec![ats.clone(), renew]]);
    let der = record.to_der().unwrap();
    let back = EvidenceRecord::from_der(&der).unwrap();
    assert_eq!(back, record);
    assert_eq!(back.archive_time_stamp_sequence[0].len(), 2);
    assert_eq!(
        back.archive_time_stamp_sequence[0][0]
            .reduced_hashtree
            .as_ref()
            .unwrap()
            .len(),
        3
    );
    // 根が時刻証明の対象でないので連なりの確かめは TSA-003。
    let e = Ers::verify_chain(
        &back.archive_time_stamp_sequence[0],
        &leaves[2],
        &freetsa_roots(),
    )
    .err()
    .unwrap();
    assert_eq!((e.category, e.number), (Category::TSA, 3));
}

// ---------------------------------------------------------------------------
// 試験の足場：鍵保管は記憶、TSA は手元の偽の事業者（rcgen の P-256。EKU timeStamping）。

use std::sync::Arc;

use core_common::algo::WhatwgNormalizer;
use core_common::clock::Clock;
use core_common::ids::WorkId;
use core_common::text::Lang;
use core_common::url::{HostPattern, PathKind, PathPattern, PlatformId, PlatformRule};
use core_identity::identity::IdentityStore;
use core_identity::keystore::Keystore;
use core_identity::validator::{IdentityInput as Input, Role, Validator};
use core_image::encode::{EncodeSettings, Encoder};
use core_image::{Format, Image};
use core_net::http::Http;
use core_store::chain::{Chain, ClockSource};
use core_store::paths::Paths;
use core_store::schema::Schema;
use core_store::work_index::WorkIndex;

use crate::exporter::{ExportEnv, Exporter};
use crate::inspector::{ExistingSignature, Inspector};
use crate::manifest::{cawg_metadata, ActionSpec, ManifestBuilder, ManifestInput};
use crate::model::*;
use crate::naming::{shoot_ascii, unique_folder, NameSanitizer, Naming, OsNameSanitizer};
use crate::queue::ExportQueue;
use crate::signer::{NrsdSigner, TsHook};
use crate::timestamps::{PendingTarget, Timestamps, TsaCredential};
use crate::works::{IssueKind, Query, WorkSummaryFold, Works};

fn tempdir() -> PathBuf {
    core_common::testing::tempdir("sign")
}

fn assets() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets")
}

fn paths_in(root: &Path) -> Paths {
    let p = Paths::new(&root.join("data"), &root.join("cache"), &root.join("logs"));
    p.ensure_layout().unwrap();
    p
}

fn rules() -> Vec<PlatformRule> {
    vec![PlatformRule {
        id: PlatformId("x".into()),
        hosts: vec![HostPattern("x.com".into()), HostPattern("*.x.com".into())],
        paths: vec![PathPattern {
            kind: PathKind::Profile,
            glob: "/*".into(),
        }],
    }]
}

/// 写真（左が暗く右が明るい。ノイズを少し）。
fn photo_image(w: u32, h: u32) -> Image {
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            let base = if x < w / 2 { 40 } else { 220 };
            let n = ((x * 7 + y * 13) % 17) as u8;
            rgb.extend_from_slice(&[base + n, base.saturating_sub(n), base]);
        }
    }
    Image::new_rgb8(w, h, rgb)
}

fn write_jpeg(dir: &Path, name: &str, w: u32, h: u32) -> PathBuf {
    let bytes = Encoder::encode(
        &photo_image(w, h),
        Format::Jpeg,
        &EncodeSettings::for_social(),
        None,
    )
    .unwrap();
    let p = dir.join(name);
    std::fs::write(&p, bytes).unwrap();
    p
}

struct Ident {
    store: Arc<IdentityStore>,
    keystore: Arc<Keystore>,
    paths: Paths,
}

fn identity_in(root: &Path, handle: &str, role: Role) -> Ident {
    let paths = paths_in(root);
    let keystore = Arc::new(Keystore::memory());
    let store = IdentityStore::open(
        paths.clone(),
        keystore.clone(),
        Arc::new(Schema::new()),
        ClockSource::Own(Clock::open_for_test(&paths.state_dir())),
    )
    .unwrap();
    let n = Validator::validate_input(
        &Input {
            handle: handle.into(),
            role: Some(role),
            accounts: vec!["https://x.com/aya".into()],
        },
        &WhatwgNormalizer,
        &rules(),
    )
    .unwrap();
    store.create(&n).unwrap();
    Ident {
        store: Arc::new(store),
        keystore,
        paths,
    }
}

fn signer_for<'a>(id: &Ident, role: Option<&str>, ts: Option<TsHook<'a>>) -> NrsdSigner<'a> {
    let cur = id.store.current().unwrap();
    let certs = vec![cur.signing_cert.clone(), cur.root_cert.clone()];
    id.keystore
        .with_signing_key(|k| NrsdSigner::new(k, certs.clone(), role, ts))
        .unwrap()
}

fn nrsd_rights(id: WorkId) -> NrsdRights {
    NrsdRights {
        work_id: id.display(),
        iscc: Some("ISCC:TEST".into()),
        original_sha256: "0".repeat(64),
        original_px: (640, 480),
        scope_id: "P1".into(),
        scope_version: 1,
        enclosure_sha256: None,
        co_rights_holder: None,
        co_rights_document_sha256: None,
        grantor: None,
        grant: None,
        ref_version: 1,
        text_file_hashes: vec![],
        shoot: Some("秋の撮影".into()),
        watermark: true,
    }
}

fn manifest_input<'a>(
    original: &'a Path,
    id: WorkId,
    actions: Vec<ActionSpec>,
) -> ManifestInput<'a> {
    ManifestInput {
        format: Format::Jpeg,
        title: "aki-001-X.jpg".into(),
        app_version: "0.1.0".into(),
        original_path: original,
        original_format: Format::Jpeg,
        actions,
        soft_binding_value: core_mark::watermark::SoftBindingValue::from_work_id(id).bits,
        rights: nrsd_rights(id),
        cawg_metadata: cawg_metadata(
            &["あや".into()],
            "© 2026 あや",
            &[("en".into(), "Viewing only (P1)".into())],
            "https://c2pa4cosplayer.nrsd.jp/en/rights/",
            "あや（https://x.com/aya）",
        ),
        ai_allowed: false,
        date_time_original: None,
        thumbnail_jpeg: Vec::new(),
        redactions: Vec::new(),
        grant_doc: None,
        tsa_roots_pem: Vec::new(),
    }
}

// 偽の TSA は crate::testing（test-support）。
use crate::testing::*;

// ---- c2pa の署名と読み

#[test]
fn sign_and_read_manifest_roundtrip() {
    let root = tempdir();
    let id = identity_in(&root, "あや", Role::Cosplayer);
    let photo = write_jpeg(&root, "orig.jpg", 640, 480);
    let wid = WorkId::from_bits(0x1604F408204C92C5);
    let mut input = manifest_input(
        &photo,
        wid,
        vec![
            ActionSpec::Resized,
            ActionSpec::VisibleSignature,
            ActionSpec::Watermarked,
            ActionSpec::EditedMetadata,
            ActionSpec::Orientation,
            ActionSpec::AdjustedColor,
            ActionSpec::Transcoded,
        ],
    );
    // 決め23：承認書を素材として添える（関係 inputTo、本文は data）
    let grant_json = br#"{"schema":"nrsd.grant/1","id":"g1"}"#.to_vec();
    input.grant_doc = Some(("g1.json".into(), grant_json.clone()));
    let mut b = ManifestBuilder::build(&input).unwrap();
    let signer = signer_for(&id, Some("jp.nrsd.subject"), None);
    let source = std::fs::read(&photo).unwrap();
    let (out, manifest) =
        ManifestBuilder::sign_with_timestamp(&mut b, &signer, Format::Jpeg, &source).unwrap();
    assert!(!manifest.is_empty() && out.len() > source.len());
    let out_path = root.join("signed.jpg");
    std::fs::write(&out_path, &out).unwrap();
    let reader = c2pa::Reader::from_context(crate::manifest::context().unwrap())
        .with_file(&out_path)
        .unwrap();
    // 第13章 H-42：個人のルートを x5chain に入れた2段でも、c2pa-rs は Valid と示す（Trusted でも Invalid でもない。段1設計
    // 決め67）
    assert_eq!(
        reader.validation_state(),
        c2pa::ValidationState::Valid,
        "{:?}",
        reader.validation_status()
    );
    // 第3章 3.4：書き出しの操作の7種（と c2pa-rs が足す c2pa.opened）に、採用した c2pa-rs の検証が操作の記録の番号を
    // 出さない（段1設計 決め66）
    assert!(
        action_codes(&reader).is_empty(),
        "{:?}",
        action_codes(&reader)
    );
    let m = reader.active_manifest().unwrap();
    let g = m
        .ingredients()
        .iter()
        .find(|i| i.title() == Some("g1.json"))
        .expect("承認書の素材");
    assert_eq!(g.relationship(), &c2pa::Relationship::InputTo);
    let r = g.data_ref().expect("本文");
    let mut got = std::io::Cursor::new(Vec::new());
    reader.resource_to_stream(&r.identifier, &mut got).unwrap();
    assert_eq!(got.into_inner(), grant_json);
    let labels: Vec<String> = m
        .assertions()
        .iter()
        .map(|a| a.label().to_string())
        .collect();
    for want in [
        "c2pa.actions.v2",
        "c2pa.soft-binding",
        "cawg.metadata",
        "cawg.training-mining",
        "jp.nrsd.rights",
        "cawg.identity",
    ] {
        assert!(
            labels.iter().any(|l| l.starts_with(want)),
            "{want} in {labels:?}"
        );
    }
    let rights: NrsdRights = m.find_assertion("jp.nrsd.rights").unwrap();
    assert_eq!(rights.work_id, wid.display());
    let assertions = actions_assertions(m);
    let names: Vec<&str> = assertions
        .iter()
        .flat_map(|a| a.actions.iter().map(|x| x.action()))
        .collect();
    assert!(names.contains(&"c2pa.opened"), "{names:?}");
    assert!(
        names.contains(&"c2pa.watermarked.bound") && names.contains(&"c2pa.resized.proportional"),
        "{names:?}"
    );
    // 第3章 3.4「全体」：操作の記録の allActionsIncluded は真（分かれた操作の記録の全部）
    for a in &assertions {
        assert_eq!(a.all_actions_included, Some(true));
    }
    // 原本（parentOf）と承認書（inputTo）
    assert_eq!(m.ingredients().len(), 2);
    assert_eq!(m.title(), Some("aki-001-X.jpg"));
    // 署名者：期待される告知コードが自分の告知コード。
    let cur = id.store.current().unwrap();
    let insp = Inspector::inspect(&out_path, Some(&id.store), None, &[], Some("あや")).unwrap();
    // 決め52：素材の関係は決まった名（c2pa の Debug の字でない。画面は文言の鍵に引く）
    let rels: Vec<&str> = insp
        .ingredients
        .iter()
        .map(|g| g.relationship.as_str())
        .collect();
    assert!(
        rels.contains(&"parent_of") && rels.contains(&"input_to"),
        "{rels:?}"
    );
    assert_eq!(
        insp.existing,
        ExistingSignature::OwnRoot,
        "{:?} {:?}",
        insp.state,
        insp.validation_codes
    );
    assert_eq!(
        insp.expected_notice_code.map(|c| c.display()),
        Some(cur.notice_code.display())
    );
    let s = insp.signer.unwrap();
    assert_eq!(s.handle, "あや");
    assert!(
        s.accounts.iter().any(|a| a.contains("x.com")),
        "{:?}",
        s.accounts
    );
    assert_eq!(s.cert_chain_der.len(), 2);
    assert!(!insp.similar_handle);
    assert!(
        insp.validation_codes
            .iter()
            .any(|(c, _, _)| c == "signingCredential.untrusted"),
        "{:?}",
        insp.validation_codes
    );
    // 決め33：番号ごとの言葉の鍵（第3章 10.2）
    assert_eq!(
        insp.status_words
            .get("signingCredential.untrusted")
            .map(String::as_str),
        Some("core.sign.status.signingCredential.untrusted")
    );
    assert!(insp.has_identity_assertion);
}

/// `action_codes_in` の言明が働き、操作の記録の失敗は書き出しの物に入らない：作り方の種類の無い `c2pa.created`（c2pa-rs
/// 0.92.8 の claim_verify.rs の規則 2.b.v）を足すと、署名の後の検証（設定の `verify_after_sign`）が
/// `InvalidManifest` で断り、その報告に `assertion.action.malformed` が出る。本アプリの署名も断る（SIG-007。段1設計 決め66）。
#[test]
fn action_codes_catch_a_malformed_action() {
    let root = tempdir();
    let id = identity_in(&root, "あや", Role::Cosplayer);
    let photo = write_jpeg(&root, "orig.jpg", 640, 480);
    let input = manifest_input(
        &photo,
        WorkId::from_bits(0x0123456789ABCDE),
        vec![ActionSpec::Resized],
    );
    let signer = signer_for(&id, Some("jp.nrsd.subject"), None);
    let source = std::fs::read(&photo).unwrap();
    let malformed = || {
        let mut b = ManifestBuilder::build(&input).unwrap();
        b.add_action(serde_json::json!({"action": "c2pa.created"}))
            .unwrap();
        b
    };
    let mut src = std::io::Cursor::new(source.clone());
    let mut dest = std::io::Cursor::new(Vec::new());
    match malformed().sign(&signer, "image/jpeg", &mut src, &mut dest) {
        Err(c2pa::Error::InvalidManifest(r)) => {
            let codes = action_codes_in(&r);
            assert!(
                codes.iter().any(|c| c == "assertion.action.malformed"),
                "{codes:?}"
            );
        }
        other => panic!("署名の後の検証が断る: {:?}", other.map(|m| m.len())),
    }
    assert!(
        ManifestBuilder::sign_with_timestamp(&mut malformed(), &signer, Format::Jpeg, &source)
            .is_err()
    );
}

/// 第3章 3.8「素材のマニフェストの墨消し」・第13章 5.1 の行（入れ子の奥の墨消し。(38) の続き）：素材が持ち込むマニフェストの
/// 全部（素材の今のマニフェストと、それが素材として参照する前のマニフェスト）のメタデータを墨消しし、出力は検証に通る。
/// `c2pa.redacted` の `parameters.redacted` は1つの URI（C2PA 2.4 の 18.15.4.7、c2pa-rs の `ActionParameters::redacted`）。
#[test]
fn redaction_reaches_nested_ingredient_manifests() {
    let root = tempdir();
    let me = identity_in(&root.join("me"), "あや", Role::Cosplayer);
    let cam = identity_in(&root.join("cam"), "カメラ", Role::Photographer);
    let lr = identity_in(&root.join("lr"), "現像", Role::Photographer);
    let photo = write_jpeg(&root, "orig.jpg", 320, 240);
    // カメラ役・現像役：前の画像を素材にして、位置や通し番号を c2pa.metadata に持つ署名を作る
    let signed = |src: &Path, by: &Ident, meta: serde_json::Value, name: &str| -> PathBuf {
        let mut b = c2pa::Builder::from_context(crate::manifest::context().unwrap());
        b.set_intent(c2pa::BuilderIntent::Edit);
        b.set_format("image/jpeg");
        let mut f = std::fs::File::open(src).unwrap();
        b.add_ingredient_from_stream(
            r#"{"relationship":"parentOf","title":"in.jpg"}"#,
            "image/jpeg",
            &mut f,
        )
        .unwrap();
        b.add_assertion("c2pa.metadata", &meta).unwrap();
        let s = signer_for(by, None, None);
        let data = std::fs::read(src).unwrap();
        let mut dest = std::io::Cursor::new(Vec::new());
        b.sign(&s, "image/jpeg", &mut std::io::Cursor::new(data), &mut dest)
            .unwrap();
        let out = root.join(name);
        std::fs::write(&out, dest.into_inner()).unwrap();
        out
    };
    let ctx = serde_json::json!({"exif": "http://ns.adobe.com/exif/1.0/"});
    let camera = signed(
        &photo,
        &cam,
        serde_json::json!({"@context": ctx, "exif:GPSLatitude": "35,40.0N", "exif:BodySerialNumber": "123"}),
        "camera.jpg",
    );
    let developed = signed(
        &camera,
        &lr,
        serde_json::json!({"@context": ctx, "exif:LensSerialNumber": "456"}),
        "developed.jpg",
    );
    // 現像役とカメラ役の2つのマニフェストの c2pa.metadata を挙げる
    let uris = ManifestBuilder::redaction_uris(&developed);
    assert_eq!(uris.len(), 2, "{uris:?}");
    let mut input = manifest_input(
        &developed,
        WorkId::from_bits(7),
        vec![ActionSpec::Resized, ActionSpec::Redacted(uris.clone())],
    );
    input.redactions = uris.clone();
    let mut b = ManifestBuilder::build(&input).unwrap();
    let signer = signer_for(&me, Some("jp.nrsd.subject"), None);
    let source = std::fs::read(&developed).unwrap();
    let (out, _) =
        ManifestBuilder::sign_with_timestamp(&mut b, &signer, Format::Jpeg, &source).unwrap();
    let out_path = root.join("out.jpg");
    std::fs::write(&out_path, &out).unwrap();
    let reader = c2pa::Reader::from_context(crate::manifest::context().unwrap())
        .with_file(&out_path)
        .unwrap();
    assert_ne!(
        reader.validation_state(),
        c2pa::ValidationState::Invalid,
        "{:?}",
        reader.validation_status()
    );
    // 墨消しの操作にも、採用した c2pa-rs の検証が操作の記録の番号を出さない（段1設計 決め66）
    assert!(
        action_codes(&reader).is_empty(),
        "{:?}",
        action_codes(&reader)
    );
    // 素材の側のマニフェストには c2pa.metadata が残らない
    let active = reader.active_label().unwrap().to_string();
    for (label, m) in reader.manifests() {
        if *label != active {
            assert!(
                !m.assertions()
                    .iter()
                    .any(|a| a.label().starts_with("c2pa.metadata")),
                "{label}"
            );
        }
    }
    // 墨消しの操作は URI ごとに1つで、`redacted` は1つの URI
    let actions = all_actions(reader.active_manifest().unwrap());
    let mut redacted: Vec<String> = actions
        .iter()
        .filter(|a| a.action() == "c2pa.redacted")
        .map(|a| {
            a.parameters()
                .and_then(|p| p.redacted.clone())
                .unwrap_or_default()
        })
        .collect();
    redacted.sort();
    let mut want = uris.clone();
    want.sort();
    assert_eq!(redacted, want);
}

/// 第3章 3.8 の見本の形（Nikon Z 9・Truepic の公開の見本と、Lightroom の素材のサムネイル）で、墨消しの対象が決めの
/// とおりに挙がり、本アプリの出力の確かめが崩れない（段1設計 決め62）。
#[test]
fn redaction_targets_follow_samples() {
    use serde_json::json;
    let root = tempdir();
    let me = identity_in(&root.join("me"), "あや", Role::Cosplayer);
    let cam = identity_in(&root.join("cam"), "カメラ", Role::Photographer);
    let lr = identity_in(&root.join("lr"), "現像", Role::Photographer);
    let photo = write_jpeg(&root, "orig.jpg", 320, 240);
    let thumb = std::fs::read(write_jpeg(&root, "thumb.jpg", 64, 48)).unwrap();
    let sign = |src: &Path, by: &Ident, name: &str, fill: &dyn Fn(&mut c2pa::Builder)| {
        let mut b = c2pa::Builder::from_context(crate::manifest::context().unwrap());
        b.set_intent(c2pa::BuilderIntent::Edit);
        b.set_format("image/jpeg");
        fill(&mut b);
        let s = signer_for(by, None, None);
        let data = std::fs::read(src).unwrap();
        let mut dest = std::io::Cursor::new(Vec::new());
        b.sign(&s, "image/jpeg", &mut std::io::Cursor::new(data), &mut dest)
            .unwrap();
        let out = root.join(name);
        std::fs::write(&out, dest.into_inner()).unwrap();
        out
    };
    let parent = |b: &mut c2pa::Builder, src: &Path, with_thumb: bool| {
        let json = if with_thumb {
            b.add_resource("ingredient-thumb.jpg", std::io::Cursor::new(thumb.clone()))
                .unwrap();
            r#"{"relationship":"parentOf","title":"in.jpg","thumbnail":{"format":"image/jpeg","identifier":"ingredient-thumb.jpg"}}"#
        } else {
            r#"{"relationship":"parentOf","title":"in.jpg"}"#
        };
        let mut f = std::fs::File::open(src).unwrap();
        b.add_ingredient_from_stream(json, "image/jpeg", &mut f)
            .unwrap();
    };
    // カメラ役：Nikon（位置と通し番号、作者の名）と Truepic（機種は2つ目の stds.exif、独自の感知の値）の形
    let camera = sign(&photo, &cam, "camera.jpg", &|b| {
        parent(b, &photo, false);
        b.add_assertion(
            "stds.exif",
            &json!({"exif:GPSLatitude": "40,44.1861N", "exifEX:BodySerialNumber": "0030079"}),
        )
        .unwrap();
        b.add_assertion(
            "stds.exif",
            &json!({"EXIF:Make": "Google", "EXIF:Model": "Pixel 5"}),
        )
        .unwrap();
        b.add_assertion(
            "stds.schema-org.CreativeWork",
            &json!({"@context": "http://schema.org/", "@type": "CreativeWork", "author": [{"@type": "Person", "name": "Taro"}]}),
        )
        .unwrap();
        b.add_assertion(
            "com.example.location",
            &json!({"fix": {"latitude": 35.6, "longitude": 139.7}}),
        )
        .unwrap();
        b.add_assertion(
            "com.example.odometry",
            &json!({"attitude": [{"azimuth": 0.1}], "pressure": [{"value": 995.3}], "lens": "Back"}),
        )
        .unwrap();
        b.add_assertion("com.example.ai", &json!({"model": "gen-1"}))
            .unwrap();
        b.set_thumbnail("image/jpeg", &mut std::io::Cursor::new(thumb.clone()))
            .unwrap();
    });
    // 現像役：Lightroom の形（素材のサムネイルと claim のサムネイル）
    let developed = sign(&camera, &lr, "developed.jpg", &|b| {
        parent(b, &camera, true);
        b.set_thumbnail("image/jpeg", &mut std::io::Cursor::new(thumb.clone()))
            .unwrap();
    });
    let uris = ManifestBuilder::redaction_uris(&developed);
    let reader = c2pa::Reader::from_context(crate::manifest::context().unwrap())
        .with_file(&developed)
        .unwrap();
    let dev_label = reader.active_label().unwrap().to_string();
    let cam_label = reader
        .manifests()
        .keys()
        .find(|l| **l != dev_label)
        .unwrap()
        .clone();
    let picked = |label: &str| -> Vec<String> {
        let prefix = format!("self#jumbf=/c2pa/{label}/c2pa.assertions/");
        let mut v: Vec<String> = uris
            .iter()
            .filter_map(|u| u.strip_prefix(&prefix).map(str::to_string))
            .collect();
        v.sort();
        v
    };
    let cam_picked = picked(&cam_label);
    // 2.x の claim のサムネイルの名には拡張子が付かない（1.x の公開の見本は `c2pa.thumbnail.claim.jpeg`）
    assert_eq!(
        cam_picked,
        [
            "c2pa.thumbnail.claim",
            "com.example.location",
            "stds.exif",
            "stds.exif__1",
            "stds.schema-org.CreativeWork"
        ],
        "{uris:?}"
    );
    let dev_picked = picked(&dev_label);
    assert!(
        dev_picked.contains(&"c2pa.thumbnail.claim".to_string())
            && dev_picked
                .iter()
                .any(|l| l.starts_with("c2pa.thumbnail.ingredient"))
            && dev_picked.iter().all(|l| l.starts_with("c2pa.thumbnail.")),
        "{uris:?}"
    );
    assert_eq!(uris.len(), cam_picked.len() + dev_picked.len(), "{uris:?}");
    // 本アプリの出力：確かめが崩れず、素材の側に墨消しした物とサムネイルが残らず、感知の値と AI の型の名は残る
    let mut input = manifest_input(
        &developed,
        WorkId::from_bits(8),
        vec![ActionSpec::Resized, ActionSpec::Redacted(uris.clone())],
    );
    input.redactions = uris.clone();
    let mut b = ManifestBuilder::build(&input).unwrap();
    let signer = signer_for(&me, Some("jp.nrsd.subject"), None);
    let source = std::fs::read(&developed).unwrap();
    let (out, _) =
        ManifestBuilder::sign_with_timestamp(&mut b, &signer, Format::Jpeg, &source).unwrap();
    let out_path = root.join("out.jpg");
    std::fs::write(&out_path, &out).unwrap();
    let reader = c2pa::Reader::from_context(crate::manifest::context().unwrap())
        .with_file(&out_path)
        .unwrap();
    assert_ne!(
        reader.validation_state(),
        c2pa::ValidationState::Invalid,
        "{:?}",
        reader.validation_status()
    );
    let active = reader.active_label().unwrap().to_string();
    for (label, m) in reader.manifests() {
        if *label == active {
            continue;
        }
        let have: Vec<String> = m
            .assertions()
            .iter()
            .map(|a| a.label_with_instance())
            .collect();
        for gone in [
            "stds.exif",
            "stds.exif__1",
            "stds.schema-org.CreativeWork",
            "com.example.location",
        ] {
            assert!(!have.iter().any(|h| h == gone), "{label}: {have:?}");
        }
        assert!(m.thumbnail_ref().is_none(), "{label}");
        assert!(
            m.ingredients().iter().all(|i| i.thumbnail_ref().is_none()),
            "{label}"
        );
        if *label == cam_label {
            for kept in ["com.example.odometry", "com.example.ai"] {
                assert!(have.iter().any(|h| h == kept), "{label}: {have:?}");
            }
        }
    }
}

/// 置いた自分の出力（試験の設計書 01 の DT-1-8。段1設計 決め68）：前の版が書いた SNS 用と受け渡し用の4形式を、身元なしで
/// 確かめると改ざんの番号が無く、身元の記録を持つ他人の署名（③④の④）として読め、軽い結び付けの値が在る。マニフェストの
/// 組み方や c2pa-rs の版を変えても、前に書いた出力が読める事を見る（`tests/own-outputs`。app-client の example own_outputs）。
#[test]
fn stored_own_outputs_still_verify() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/own-outputs");
    let mut seen = Vec::new();
    for e in std::fs::read_dir(&dir).unwrap() {
        let p = e.unwrap().path();
        let Some(ext) = p.extension().and_then(|x| x.to_str()).map(str::to_string) else {
            continue;
        };
        if !["jpg", "png", "tif", "webp"].contains(&ext.as_str()) {
            continue;
        }
        let i = Inspector::inspect(&p, None, None, &[], None).unwrap();
        assert_eq!(
            i.existing,
            ExistingSignature::Stranger,
            "{}: {:?}",
            p.display(),
            i.validation_codes
        );
        assert!(i.has_identity_assertion, "{}", p.display());
        assert!(i.soft_binding_value.is_some(), "{}", p.display());
        assert!(i.signer.is_some(), "{}", p.display());
        seen.push(ext);
    }
    // 版ごとに足していく（試験の設計書 04 の D-11）ので数でなく、4形式が揃う事を見る
    for ext in ["jpg", "png", "tif", "webp"] {
        assert!(seen.iter().any(|s| s == ext), "{ext}: {seen:?}");
    }
}

/// 第3章 3.8 の公開の見本（c2pa-org の public-testfiles の `legacy/1.4/image/jpeg`。CC-BY-SA-4.0 なので Git に入れない）：
/// 置き場を `NRSD_C2PA_SAMPLES` で渡し、`--ignored` で流す。Nikon Z 9 と Truepic Lens の見本の墨消しの対象を挙げる。
#[test]
#[ignore]
fn redaction_on_public_samples() {
    let dir = PathBuf::from(
        std::env::var("NRSD_C2PA_SAMPLES").expect("NRSD_C2PA_SAMPLES に見本の置き場"),
    );
    let labels = |name: &str| -> Vec<String> {
        let mut v: Vec<String> = ManifestBuilder::redaction_uris(&dir.join(name))
            .iter()
            .filter_map(|u| u.split("/c2pa.assertions/").nth(1).map(str::to_string))
            .collect();
        v.sort();
        println!("{name}: {v:?}");
        v
    };
    let nikon = labels("nikon-20221019-building.jpeg");
    for l in [
        "stds.exif",
        "stds.schema-org.CreativeWork",
        "c2pa.thumbnail.claim.jpeg",
    ] {
        assert!(nikon.iter().any(|x| x == l), "{l}");
    }
    let truepic = labels("truepic-20230212-camera.jpg");
    for l in [
        "stds.exif",
        "stds.exif__1",
        "stds.exif__2",
        "c2pa.thumbnail.claim.jpeg",
    ] {
        assert!(truepic.iter().any(|x| x == l), "{l}");
    }
    assert!(!truepic.iter().any(|x| x.contains("odometry")));
}

/// 第3章 3.8 の墨消しの対象の選び（純な関数。段1設計 決め62）。
#[test]
fn redaction_rules_follow_3_8() {
    use crate::manifest::{identifying_keys, redact_by};
    use serde_json::json;
    // 名で選ぶ：メタデータ・作品の記述・CAWG のメタデータ・サムネイルは消す
    for l in [
        "c2pa.metadata",
        "stds.exif",
        "stds.iptc.photo-metadata",
        "stds.schema-org.CreativeWork",
        "cawg.metadata",
        "c2pa.thumbnail.claim.jpeg",
        "c2pa.thumbnail.ingredient.jpeg",
    ] {
        assert!(redact_by(l, None), "{l}");
    }
    // 中身を見ずに残す：位置の鍵があっても
    let gps = json!({"exif:GPSLatitude": "35,40.0N"});
    for l in [
        "c2pa.actions.v2",
        "c2pa.hash.data",
        "c2pa.ingredient.v3",
        "c2pa.soft-binding",
        "cawg.identity",
        "c2pa.training-mining",
        "cawg.training-mining",
        "jp.nrsd.rights",
    ] {
        assert!(!redact_by(l, Some(&gps)), "{l}");
    }
    // 中身で選ぶ（独自のアサーション）：位置・機器・人の名
    for v in [
        json!({"fix": {"latitude": 35.6, "longitude": 139.7}}),
        json!({"EXIF:Make": "Google"}),
        json!({"tiff:Model": "NIKON Z 9"}),
        json!({"exifEX:BodySerialNumber": "0030079"}),
        json!({"Iptc4xmpExt:LocationCreated": [{"Iptc4xmpExt:City": "Tokyo"}]}),
        json!({"photoshop:State": "Tokyo"}),
        json!({"Iptc4xmpCore:Location": "Shibuya"}),
        json!([{"gpsInfo": {"x": 1}}]),
        json!({"author": [{"@type": "Person", "name": "Taro"}]}),
        json!({"dc:creator": ["Taro"]}),
    ] {
        assert!(identifying_keys(&v), "{v}");
        assert!(redact_by("com.example.vendor", Some(&v)), "{v}");
    }
    // 位置・機種・通し番号・人の名の無い真正性の材料、AI の型の名（小文字の model）、前置きの無い一般の語は残す
    for v in [
        json!({"attitude": [{"azimuth": 0.1}], "pressure": [{"value": 995.3}], "lens": "Back"}),
        json!({"model": "gen-1", "make": "x"}),
        json!({"state": "ready", "country": "n/a", "Location": "slot-1"}),
    ] {
        assert!(!identifying_keys(&v), "{v}");
        assert!(!redact_by("com.example.vendor", Some(&v)), "{v}");
    }
    // 中身の読めない物（2進）は名で決まらなければ残す
    assert!(!redact_by("com.example.binary", None));
}

#[test]
fn inspector_classifies_existing_signatures() {
    let root = tempdir();
    let a = identity_in(&root.join("a"), "あや", Role::Cosplayer);
    let b = identity_in(&root.join("b"), "別の人", Role::Photographer);
    let photo = write_jpeg(&root, "orig.jpg", 320, 240);
    // 無し。
    let i = Inspector::inspect(&photo, Some(&a.store), None, &[], None).unwrap();
    assert_eq!(i.existing, ExistingSignature::None);
    // ②身元の記録なし（役割なし、jp.nrsd.rights なし）。
    let mut plain = c2pa::Builder::from_context(crate::manifest::context().unwrap());
    plain.set_intent(c2pa::BuilderIntent::Edit);
    plain.set_format("image/jpeg");
    let mut f = std::fs::File::open(&photo).unwrap();
    plain
        .add_ingredient_from_stream(
            r#"{"relationship":"parentOf","title":"orig.jpg"}"#,
            "image/jpeg",
            &mut f,
        )
        .unwrap();
    let tool_signer = signer_for(&b, None, None);
    let src = std::fs::read(&photo).unwrap();
    let mut dest = std::io::Cursor::new(Vec::new());
    plain
        .sign(
            &tool_signer,
            "image/jpeg",
            &mut std::io::Cursor::new(src.clone()),
            &mut dest,
        )
        .unwrap();
    let tool = root.join("tool.jpg");
    std::fs::write(&tool, dest.into_inner()).unwrap();
    assert_eq!(
        Inspector::inspect(&tool, Some(&a.store), None, &[], None)
            .unwrap()
            .existing,
        ExistingSignature::ToolOnly
    );
    // ④他人の身元 → ③承認書の相手。
    let wid = WorkId::from_bits(9);
    let mut mb = ManifestBuilder::build(&manifest_input(&photo, wid, vec![])).unwrap();
    let signer_b = signer_for(&b, Some("cawg.creator"), None);
    let (out, _) =
        ManifestBuilder::sign_with_timestamp(&mut mb, &signer_b, Format::Jpeg, &src).unwrap();
    let other = root.join("other.jpg");
    std::fs::write(&other, &out).unwrap();
    let i = Inspector::inspect(&other, Some(&a.store), None, &[], None).unwrap();
    assert_eq!(i.existing, ExistingSignature::Stranger);
    // 署名者のルートは指紋（段1設計 決め42）。承認書の発行者の照らし（`known_roots`）も指紋
    let root_b = crate::root_fingerprint_hex(&b.store.current().unwrap().root_cert).unwrap();
    assert_eq!(
        i.signer.as_ref().unwrap().root_sha256.as_deref(),
        Some(root_b.as_str())
    );
    let i = Inspector::inspect(&other, Some(&a.store), None, &[root_b], None).unwrap();
    assert_eq!(i.existing, ExistingSignature::KnownParty);
    // 似た名前（UTS #39）。
    let i = Inspector::inspect(&other, Some(&a.store), None, &[], Some("別の人")).unwrap();
    assert!(i.similar_handle);
    // ⑤改ざん：画像のバイトを変える。
    let mut broken = out.clone();
    let n = broken.len();
    broken[n - 200] ^= 0x55;
    let bad = root.join("bad.jpg");
    std::fs::write(&bad, &broken).unwrap();
    let i = Inspector::inspect(&bad, Some(&a.store), None, &[], None).unwrap();
    assert_eq!(
        i.existing,
        ExistingSignature::Tampered,
        "{:?}",
        i.validation_codes
    );
    assert_eq!(
        Inspector::status_word_key("claimSignature.validated"),
        "core.sign.status.claimSignature.validated"
    );
    assert_eq!(
        Inspector::status_word_key("something.else"),
        "core.sign.status.other"
    );
}

/// 決め65（第3章 10.2 の［要実測］）：表の10行の番号は採用する c2pa-rs の番号と同じ字で、重さ（成功・情報・失敗）も
/// c2pa-rs の `log_kind` と同じ。表の行は「その他」の鍵にならない。
#[test]
fn status_table_matches_c2pa_rs_codes_and_kinds() {
    use c2pa::status_tracker::LogKind::{Failure, Informational, Success};
    use c2pa::validation_status as vs;
    // 第3章 10.2 の表の字と重さ
    let table = [
        ("claimSignature.validated", Success),
        ("assertion.dataHash.match", Success),
        ("assertion.dataHash.mismatch", Failure),
        ("claimSignature.mismatch", Failure),
        ("signingCredential.trusted", Success),
        ("signingCredential.untrusted", Failure),
        ("claimSignature.outsideValidity", Failure),
        ("claimSignature.insideValidity", Success),
        ("timeStamp.validated", Success),
        ("timeStamp.untrusted", Informational),
    ];
    // c2pa-rs の定め（同じ並び）
    let codes = [
        vs::CLAIM_SIGNATURE_VALIDATED,
        vs::ASSERTION_DATAHASH_MATCH,
        vs::ASSERTION_DATAHASH_MISMATCH,
        vs::CLAIM_SIGNATURE_MISMATCH,
        vs::SIGNING_CREDENTIAL_TRUSTED,
        vs::SIGNING_CREDENTIAL_UNTRUSTED,
        vs::CLAIM_SIGNATURE_OUTSIDE_VALIDITY,
        vs::CLAIM_SIGNATURE_INSIDE_VALIDITY,
        vs::TIMESTAMP_VALIDATED,
        vs::TIMESTAMP_UNTRUSTED,
    ];
    for ((name, kind), code) in table.into_iter().zip(codes) {
        assert_eq!(code, name);
        assert_eq!(vs::log_kind(code), kind, "{name} の重さ");
        assert_ne!(
            Inspector::status_word_key(code),
            "core.sign.status.other",
            "{name}"
        );
    }
}

/// 決め63・69：表にない検証の状態の番号は英語の説明を状態ごとに答えに入れ、表にある番号は入れない（第3章 10.2）。
/// 同じ番号が記録ごとに出る（`assertion.hashedURI.match` は記録の URL を説明に持つ）ので、番号でまとめない。
#[test]
fn inspection_keeps_explanations_of_other_codes() {
    use c2pa::validation_status::ValidationStatus;
    let root = tempdir();
    let photo = write_jpeg(&root, "plain.jpg", 32, 24);
    let mut i = Inspector::inspect(&photo, None, None, &[], None).unwrap();
    let st = |code: &str, why: &str| -> ValidationStatus {
        serde_json::from_value(serde_json::json!({ "code": code, "explanation": why })).unwrap()
    };
    Inspector::note_status(&mut i, &st("something.else", "first"), false);
    Inspector::note_status(&mut i, &st("something.else", "second"), false);
    Inspector::note_status(&mut i, &st("claimSignature.validated", "ok"), true);
    let e = |c: &str, ok: bool, why: Option<&str>| (c.to_string(), ok, why.map(str::to_string));
    assert_eq!(
        i.validation_codes,
        vec![
            e("something.else", false, Some("first")),
            e("something.else", false, Some("second")),
            e("claimSignature.validated", true, None),
        ]
    );
}

/// 決め43・core-identity の決め23：延ばす前に署名した画像を、延ばした後も自分の今のルートと判り、署名用の証明書は
/// 以前の物として期間が付く。
#[test]
fn inspection_recognises_own_root_after_extension() {
    let root = tempdir();
    let a = identity_in(&root.join("a"), "あや", Role::Cosplayer);
    let photo = write_jpeg(&root, "orig.jpg", 320, 240);
    let src = std::fs::read(&photo).unwrap();
    let mut mb =
        ManifestBuilder::build(&manifest_input(&photo, WorkId::from_bits(5), vec![])).unwrap();
    let signer = signer_for(&a, Some("cawg.creator"), None);
    let (out, _) =
        ManifestBuilder::sign_with_timestamp(&mut mb, &signer, Format::Jpeg, &src).unwrap();
    let signed = root.join("mine.jpg");
    std::fs::write(&signed, &out).unwrap();
    a.store
        .set_epoch(time::macros::date!(2026 - 12 - 01))
        .unwrap();
    let i = Inspector::inspect(&signed, Some(&a.store), None, &[], None).unwrap();
    assert_eq!(i.existing, ExistingSignature::OwnRoot);
    assert_eq!(i.own_root, Some((String::new(), String::new())));
    let p = i.own_cert.expect("以前の署名用の証明書の期間");
    assert!(!p.current && p.to.is_some());
}

/// 決め43：ハンドルネームを直した後、直す前の証明書で署名した画像は「以前の署名用の証明書」と期間。今の物は今。
#[test]
fn inspection_reports_former_signing_cert_period() {
    let root = tempdir();
    let a = identity_in(&root.join("a"), "あや", Role::Cosplayer);
    let photo = write_jpeg(&root, "orig.jpg", 320, 240);
    let src = std::fs::read(&photo).unwrap();
    let sign = |name: &str| {
        let mut mb =
            ManifestBuilder::build(&manifest_input(&photo, WorkId::from_bits(6), vec![])).unwrap();
        let signer = signer_for(&a, Some("cawg.creator"), None);
        let (out, _) =
            ManifestBuilder::sign_with_timestamp(&mut mb, &signer, Format::Jpeg, &src).unwrap();
        let p = root.join(name);
        std::fs::write(&p, &out).unwrap();
        p
    };
    let old = sign("old.jpg");
    let n = Validator::validate_input(
        &Input {
            handle: "あや2".into(),
            role: Some(Role::Cosplayer),
            accounts: vec!["https://x.com/aya".into()],
        },
        &WhatwgNormalizer,
        &rules(),
    )
    .unwrap();
    a.store.update_profile(&n).unwrap();
    let new = sign("new.jpg");
    let pi = Inspector::inspect(&old, Some(&a.store), None, &[], None)
        .unwrap()
        .own_cert
        .unwrap();
    assert!(!pi.current && pi.to.is_some());
    let pn = Inspector::inspect(&new, Some(&a.store), None, &[], None)
        .unwrap()
        .own_cert
        .unwrap();
    assert!(pn.current && pn.to.is_none());
    assert_eq!(pi.to, Some(pn.from));
}

// ---- 時刻証明

/// 決め41：確かめに通った応答の最も早い genTime の UTC の日を、渡した口に1度渡す。
#[test]
fn timestamp_passes_the_earliest_gen_time_date_to_the_epoch_hook() {
    let (t1, t2) = (fake_tsa(), fake_tsa());
    let http = Http::new("0.1.0-test").unwrap();
    let set = vec![t1.credential(1), t2.credential(2)];
    let got: Arc<std::sync::Mutex<Vec<time::Date>>> = Arc::default();
    let sink = got.clone();
    let ts = Timestamps::new(
        paths_in(&tempdir()),
        Arc::new(Clock::open_for_test(&tempdir())),
        Arc::new(Schema::new()),
    )
    .with_epoch_hook(Arc::new(move |d| sink.lock().unwrap().push(d)));
    let resps = ts.timestamp(&http, b"hello", &set).unwrap();
    assert_eq!(resps.len(), 2);
    let earliest = resps.iter().map(|r| r.info.gen_time).min().unwrap();
    assert_eq!(
        *got.lock().unwrap(),
        vec![earliest.to_offset(time::UtcOffset::UTC).date()]
    );
}

#[test]
fn fake_tsa_timestamp_and_sigtst2() {
    let tsa = fake_tsa();
    let http = Http::new("0.1.0-test").unwrap();
    let set = vec![tsa.credential(1)];
    let state = tempdir();
    let clock = Arc::new(Clock::open_for_test(&state));
    let ts = Timestamps::new(paths_in(&tempdir()), clock.clone(), Arc::new(Schema::new()));
    let resps = ts.timestamp(&http, b"hello", &set).unwrap();
    assert_eq!(resps.len(), 1);
    // 決め25：1回の時刻証明の応答の全部を時計に渡す（第1章 10.7）
    let file: serde_json::Value =
        serde_json::from_slice(&std::fs::read(state.join("clock.json")).unwrap()).unwrap();
    assert_eq!(
        file["rounds"].as_array().map(|a| a.len()),
        Some(1),
        "{file}"
    );
    assert_eq!(resps[0].tsa_id, "test1");
    assert_eq!(resps[0].info.policy, "1.2.3.4.1");
    // 段1設計 19：照合に使った根の DER の SHA-256。
    let root_der = crate::inspector::pem_chain_to_der(&tsa.root_pem).remove(0);
    assert_eq!(resps[0].root_sha256, crate::sha256_hex(&root_der));
    assert_eq!(resps[0].info.root_sha256, resps[0].root_sha256);
    assert!((resps[0].info.gen_time - crate::now()).abs() < time::Duration::minutes(5));
    // 応答の確かめ（B-162 から外した `verify_tsr` の代わりに中身の `Rfc3161::verify`。段1設計 決め39）
    Rfc3161::verify(
        &resps[0].response_der,
        b"hello",
        None,
        std::slice::from_ref(&tsa.root_pem),
    )
    .unwrap();
    assert!(Rfc3161::verify(
        &resps[0].response_der,
        b"other",
        None,
        std::slice::from_ref(&tsa.root_pem)
    )
    .is_err());
    // 応じない TSA だけなら TSA-001。
    let dead = TsaCredential {
        id: "dead".into(),
        url: "http://127.0.0.1:9/tsr".into(),
        roots: vec![],
        order: 1,
        auth: None,
        retired: false,
    };
    let e = ts
        .timestamp(&http, b"hello", std::slice::from_ref(&dead))
        .err()
        .unwrap();
    assert_eq!((e.category, e.number), (Category::TSA, 1));
    // 段1設計 18：退役した行は選ばれない（生きた TSA が退役だけなら TSA-001）。
    let mut retired = tsa.credential(1);
    retired.retired = true;
    let e = ts
        .timestamp(&http, b"hello", std::slice::from_ref(&retired))
        .err()
        .unwrap();
    assert_eq!((e.category, e.number), (Category::TSA, 1));
    // 退役した行の根でも検証は通る（根は全部で照合する）。
    Rfc3161::verify(
        &resps[0].response_der,
        b"hello",
        None,
        std::slice::from_ref(&retired.roots[0]),
    )
    .unwrap();
    // 署名の sigTst2 に入る。
    let root = tempdir();
    let id = identity_in(&root, "あや", Role::Photographer);
    let photo = write_jpeg(&root, "orig.jpg", 320, 240);
    let mut mi = manifest_input(&photo, WorkId::from_bits(3), vec![]);
    mi.tsa_roots_pem = vec![tsa.root_pem.clone()];
    let mut b = ManifestBuilder::build(&mi).unwrap();
    let hook = TsHook {
        http: &http,
        tsa_set: vec![tsa.credential(1), dead],
        timestamps: &ts,
    };
    let signer = signer_for(&id, Some("cawg.creator"), Some(hook));
    let src = std::fs::read(&photo).unwrap();
    let (out, _) =
        ManifestBuilder::sign_with_timestamp(&mut b, &signer, Format::Jpeg, &src).unwrap();
    assert!(!signer.was_pending());
    assert_eq!(signer.take_responses().len(), 1);
    let p = root.join("ts.jpg");
    std::fs::write(&p, &out).unwrap();
    let reader = c2pa::Reader::from_context(crate::manifest::context().unwrap())
        .with_file(&p)
        .unwrap();
    let si = reader.active_manifest().unwrap().signature_info().unwrap();
    assert!(si.time.is_some(), "sigTst2 の時刻が読める");
    // 保留の後付け。
    let targets = vec![PendingTarget {
        kind: "work".into(),
        id: "W1".into(),
        message: b"abc".to_vec(),
    }];
    let mut got = 0;
    let report = ts.attach_pending_timestamps(&http, &targets, &set, |_, r| {
        got = r.len();
        Ok(())
    });
    assert_eq!(report.attached, vec!["W1"]);
    assert_eq!(got, 1);
}

#[test]
fn chain_head_ers_update_and_extract() {
    let tsa = fake_tsa();
    let http = Http::new("0.1.0-test").unwrap();
    let set = vec![tsa.credential(1)];
    let root = tempdir();
    let id = identity_in(&root, "あや", Role::Cosplayer);
    // 連鎖の行を1つ作る（作品データ）。
    let schema = Arc::new(Schema::new());
    let chain = Arc::new(Chain::with_clock(
        id.paths.clone(),
        id.store.signer(),
        schema.clone(),
        ClockSource::Own(Clock::open_for_test(&id.paths.state_dir())),
    ));
    let works = Works::new(
        chain.clone(),
        Arc::new(WorkIndex::open_with(chain, Arc::new(WorkSummaryFold))),
        id.paths.data_dir(),
    );
    let photo = write_jpeg(&root, "orig.jpg", 64, 48);
    works
        .append_work(
            &sample_work(
                WorkId::from_bits(1),
                &photo,
                &uuid::Uuid::now_v7().to_string(),
            ),
            2026,
        )
        .unwrap();
    let ts = Timestamps::new(
        id.paths.clone(),
        Arc::new(Clock::open_for_test(&id.paths.data_dir().join("state"))),
        Arc::new(Schema::new()),
    );
    let heads = ts.timestamp_chain_head(&http, &set).unwrap();
    assert!(
        heads
            .heads
            .iter()
            .any(|h| h.stream.starts_with("works/2026/")),
        "作品の連鎖の先端がある: {:?}",
        heads.heads
    );
    assert!(ts.heads_path().is_file() && ts.ers_path().is_file());
    let f = ts.load_ers().unwrap();
    assert_eq!(f.chains.len(), 1);
    assert_eq!(f.chains[0].ats.len(), 1);
    assert!(f.next_renewal.is_some());
    let leaf = heads.leaves()[0].clone();
    let record = ts.ers_for(&leaf).unwrap().unwrap();
    // 段1設計 決め61（RFC 4998 4.2 の5・4.3 の4）：最初の時刻証明の刻印（TSTInfo の hashedMessage）は、葉と
    // reducedHashtree から求めた根の値そのもの（根の SHA-256 ではない）
    {
        let er = EvidenceRecord::from_der(&record).unwrap();
        let ats = &er.archive_time_stamp_sequence[0][0];
        // 葉が1つなら reducedHashtree は無く、根は葉そのもの（RFC 4998 4.1。決め61 の ER8）
        let tree_root =
            root_from_reduced(&leaf, ats.reduced_hashtree.as_deref().unwrap_or(&[])).unwrap();
        let sd = crate::rfc3161::SignedData::from_der(&ats.time_stamp.content.to_der().unwrap())
            .unwrap();
        let tst = crate::rfc3161::TstInfo::from_der(
            sd.encap_content_info.e_content.as_ref().unwrap().as_bytes(),
        )
        .unwrap();
        assert_eq!(
            tst.message_imprint.hashed_message.as_bytes(),
            tree_root.as_slice()
        );
    }
    let infos =
        Timestamps::verify_record(&record, &leaf, std::slice::from_ref(&tsa.root_pem)).unwrap();
    assert_eq!(infos.len(), 1);
    assert!(
        Timestamps::verify_record(&record, &[9u8; 32], std::slice::from_ref(&tsa.root_pem))
            .is_err()
    );
    // 更新：期限の1年前を過ぎた日付で呼ぶ → 連なりに2つ目。
    let far = time::OffsetDateTime::now_utc().date() + time::Duration::days(365 * 30);
    assert_eq!(ts.ers_update(&http, &set, far).unwrap(), 1);
    assert_eq!(ts.load_ers().unwrap().chains[0].ats.len(), 2);
    let record = ts.ers_for(&leaf).unwrap().unwrap();
    let infos =
        Timestamps::verify_record(&record, &leaf, std::slice::from_ref(&tsa.root_pem)).unwrap();
    assert_eq!(infos.len(), 2);
    // 今日なら更新しない。
    assert_eq!(
        ts.ers_update(&http, &set, time::OffsetDateTime::now_utc().date())
            .unwrap(),
        0
    );
}

// ---- 名前、容量、待ち行列、作品データ

#[test]
fn naming_follows_chapter3_10_1() {
    // `00_INDEX.txt` の見出しは文言ファイルから（決め28）
    init_messages();
    assert_eq!(shoot_ascii("秋の撮影 2026-A"), "2026-A");
    assert_eq!(
        Naming::delivery_folder("20261003", Some("秋の撮影")),
        "20261003_delivery"
    );
    assert_eq!(
        Naming::delivery_folder("20261003", Some("aki_2026")),
        "20261003_aki_2026_delivery"
    );
    assert_eq!(
        Naming::sns_folder("20261003", Some("秋の撮影")),
        "20261003_秋の撮影_sns"
    );
    let root = tempdir();
    std::fs::create_dir_all(root.join("20261003_delivery")).unwrap();
    assert_eq!(
        unique_folder(&root, "20261003_delivery")
            .file_name()
            .unwrap(),
        "20261003_delivery_2"
    );
    let s = OsNameSanitizer;
    assert_eq!(s.fix("CON.jpg").0, "CON_.jpg");
    assert_eq!(s.fix("a<b>.jpg").0, "a_b_.jpg");
    assert_eq!(s.fix("name. ").0, "name");
    let long = format!("{}.jpg", "あ".repeat(120));
    let (fixed, fix) = s.fix(&long);
    assert!(fixed.len() <= 255 && fixed.ends_with(".jpg"));
    assert_eq!(fix.unwrap().reason, "too-long");
    assert!(s.fix("ok.jpg").1.is_none());
    assert_eq!(
        Naming::temp_of(Path::new("/x/y/a.jpg")),
        PathBuf::from("/x/y/~$a.jpg.tmp")
    );
    let p = Naming::write_index(
        &root.join("idx"),
        &[(
            1,
            "P0KT0-G82CJ-B2M".into(),
            "IMG_0001.jpg".into(),
            Some("秋".into()),
        )],
    )
    .unwrap();
    let text = std::fs::read_to_string(p).unwrap();
    assert!(text.starts_with("連番\t識別番号\t元のファイル名\t撮影名\r\n序号\t"));
    assert!(text.ends_with("001\tP0KT0-G82CJ-B2M\tIMG_0001.jpg\t秋\r\n"));
}

#[test]
fn fitter_steps_quality_down_to_floor() {
    use crate::fitter::{SizeFitter, StepDown};
    let img = photo_image(1200, 900);
    let s = EncodeSettings::for_social();
    let big = StepDown
        .fit(&img, Format::Jpeg, &s, Some(100 << 20), 80, None)
        .unwrap();
    assert_eq!(big.quality, 92);
    assert!(!big.over_limit);
    let small = StepDown
        .fit(&img, Format::Jpeg, &s, Some(1000), 80, None)
        .unwrap();
    assert_eq!(small.quality, 80);
    assert!(small.over_limit, "下限でも超えれば知らせる");
    let png = StepDown
        .fit(&img, Format::Png, &s, Some(10), 80, None)
        .unwrap();
    assert!(png.over_limit);
}

#[test]
fn queue_and_cleanup_after_crash() {
    let root = tempdir();
    let paths = paths_in(&root);
    let q = ExportQueue::new(&paths, Arc::new(Schema::new()));
    let sid = uuid::Uuid::now_v7();
    let batch = uuid::Uuid::now_v7();
    q.push(sid, core_work::PresetId::X, batch).unwrap();
    q.push(sid, core_work::PresetId::X, batch).unwrap();
    assert_eq!(q.items().len(), 1);
    let temp = root.join("~$a.jpg.tmp");
    std::fs::write(&temp, b"half").unwrap();
    let other = root.join("other.tmp");
    std::fs::write(&other, b"not ours").unwrap();
    q.add_temp(&temp).unwrap();
    let removed = Exporter::cleanup_after_crash(&q);
    assert_eq!(removed, vec![temp.clone()]);
    assert!(
        !temp.exists() && other.exists(),
        "待ち行列に無い一時のファイルは触らない"
    );
    assert!(q.temps().is_empty());
    assert_eq!(
        q.pop_next().unwrap().unwrap().preset,
        core_work::PresetId::X
    );
    assert!(q.pop_next().unwrap().is_none());
}

fn sample_work(id: WorkId, original: &Path, batch: &str) -> WorkData {
    crate::testing::sample_work(id, original, batch)
}

#[test]
fn index_keeps_real_work_rows_after_flush_and_reopen() {
    // 本物の作品の行（`id` は表示と16進の組）でも、`flush` と開き直しの畳み込みの後に索引から引ける（core-store の
    // 段1設計 決め59 の監査で見つけた）
    let root = tempdir();
    let id = identity_in(&root, "あや", Role::Cosplayer);
    let schema = Arc::new(Schema::new());
    let chain = Arc::new(Chain::with_clock(
        id.paths.clone(),
        id.store.signer(),
        schema.clone(),
        ClockSource::Own(Clock::open_for_test(&id.paths.state_dir())),
    ));
    let index = Arc::new(WorkIndex::open_with(
        chain.clone(),
        Arc::new(WorkSummaryFold),
    ));
    let works = Works::new(chain.clone(), index.clone(), id.paths.data_dir());
    let photo = write_jpeg(&root, "orig.jpg", 64, 48);
    let wid = WorkId::from_bits(78);
    let batch = uuid::Uuid::now_v7().to_string();
    works
        .append_work(&sample_work(wid, &photo, &batch), 2026)
        .unwrap();
    index.flush().unwrap();
    assert!(index.lookup(wid).unwrap().is_some(), "flush の後");
    let reopened = WorkIndex::open_with(chain, Arc::new(WorkSummaryFold));
    assert!(reopened.lookup(wid).unwrap().is_some(), "開き直した後");
}

/// 段1設計 決め56（台帳 INP-013「作品データの rights の読み取りでは行を壊れたものとして示す」）：読めない許可範囲の印。
#[test]
fn unreadable_scope_is_marked() {
    let root = tempdir();
    let (works, _index, _chain, photo) = works_with_fold(&root);
    let batch = uuid::Uuid::now_v7().to_string();
    let a = WorkId::from_bits(91);
    let b = WorkId::from_bits(92);
    let mut wa = sample_work(a, &photo, &batch);
    wa.rights.scope_id = "P1+A9".into();
    works.append_work(&wa, 2026).unwrap();
    let mut wb = sample_work(b, &photo, &batch);
    wb.rights.scope_id = "P2+A1".into();
    works.append_work(&wb, 2026).unwrap();
    assert!(works.work(&a.display()).unwrap().scope_unreadable);
    assert!(!works.work(&b.display()).unwrap().scope_unreadable);
}

/// 作品の流れの組（作品データの索引を core-sign の畳み方で開く）。
fn works_with_fold(root: &Path) -> (Works, Arc<WorkIndex>, Arc<Chain>, PathBuf) {
    let id = identity_in(root, "あや", Role::Cosplayer);
    let schema = Arc::new(Schema::new());
    let chain = Arc::new(Chain::with_clock(
        id.paths.clone(),
        id.store.signer(),
        schema,
        ClockSource::Own(Clock::open_for_test(&id.paths.state_dir())),
    ));
    let index = Arc::new(WorkIndex::open_with(
        chain.clone(),
        Arc::new(WorkSummaryFold),
    ));
    let works = Works::new(chain.clone(), index.clone(), id.paths.data_dir());
    let photo = write_jpeg(root, "orig.jpg", 64, 48);
    (works, index, chain, photo)
}

fn shoot_change(before: &str, after: &str) -> Vec<Changed> {
    vec![Changed {
        field: "shoot".into(),
        before: serde_json::json!(before),
        after: serde_json::json!(after),
    }]
}

/// 一覧の要約は作品の畳んだ姿と同じ当て方（時刻証明は同じ識別番号の全部、訂正は最初の1つ。撮影の名前は訂正の後。
/// 段1設計 決め46、段2設計 項6 (a)）。
#[test]
fn summaries_follow_views() {
    let root = tempdir();
    let (works, _index, _chain, photo) = works_with_fold(&root);
    let a = WorkId::from_bits(81);
    let b = WorkId::from_bits(82);
    let batch = uuid::Uuid::now_v7().to_string();
    let mut wa = sample_work(a, &photo, &batch);
    wa.shoot = Some("S1".into());
    works.append_work(&wa, 2026).unwrap();
    works
        .append_work(&sample_work(b, &photo, &batch), 2026)
        .unwrap();
    works.record_timestamps(&a.display(), &[]).unwrap();
    works
        .correct(&a.display(), shoot_change("S1", "S2"), "0.1.0")
        .unwrap();
    works
        .correct(&a.display(), shoot_change("S2", "S3"), "0.1.0")
        .unwrap();
    // 重複の行（同じ識別番号。第3章 9）を時刻証明の後に足す：時刻証明は同じ識別番号の全部に当たるので付いた状態
    // （作品の行を先に全部当てる。段1設計 決め49。前は流れの順に依り保留のままだった）
    let mut dup = wa.clone();
    dup.duplicate_of = Some(a.display());
    works.append_work(&dup, 2026).unwrap();
    let sums = works.summaries(&Query::default());
    let got: Vec<(String, Option<String>, TsaState)> = sums
        .iter()
        .map(|s| (s.id.clone(), s.shoot.clone(), s.tsa_state))
        .collect();
    assert_eq!(
        got,
        vec![
            (a.display(), Some("S3".into()), TsaState::Attached),
            (b.display(), Some("秋".into()), TsaState::Pending),
            (a.display(), Some("S1".into()), TsaState::Attached),
        ]
    );
    let views: Vec<(String, Option<String>, TsaState)> = works
        .works(&Query::default())
        .iter()
        .map(|v| {
            (
                v.data.id.display.clone(),
                v.shoot_now.clone(),
                v.data.tsa.state,
            )
        })
        .collect();
    assert_eq!(views, got, "作品の畳んだ姿と同じ");
}

/// 撮影の名前の絞りは訂正の後の値（段2設計 項6 (b)。今の `works()` は元の値で絞る）。
#[test]
fn queries_use_the_corrected_shoot() {
    let root = tempdir();
    let (works, _index, _chain, photo) = works_with_fold(&root);
    let a = WorkId::from_bits(83);
    let batch = uuid::Uuid::now_v7().to_string();
    let mut wa = sample_work(a, &photo, &batch);
    wa.shoot = Some("S1".into());
    works.append_work(&wa, 2026).unwrap();
    works
        .correct(&a.display(), shoot_change("S1", "S3"), "0.1.0")
        .unwrap();
    let q = |s: &str| Query {
        shoot: Some(s.into()),
        ..Default::default()
    };
    assert_eq!(works.works(&q("S3")).len(), 1);
    assert_eq!(works.summaries(&q("S3")).len(), 1);
    assert!(works.works(&q("S1")).is_empty());
    assert!(works.summaries(&q("S1")).is_empty());
}

/// `flush` の後に索引を開き直しても同じ要約（段2設計 項6 (c)）。
#[test]
fn summaries_after_reopen() {
    let root = tempdir();
    let (works, index, chain, photo) = works_with_fold(&root);
    let a = WorkId::from_bits(84);
    let batch = uuid::Uuid::now_v7().to_string();
    works
        .append_work(&sample_work(a, &photo, &batch), 2026)
        .unwrap();
    works.record_timestamps(&a.display(), &[]).unwrap();
    index.flush().unwrap();
    let before = works.summaries(&Query::default());
    let again = Works::new(
        chain.clone(),
        Arc::new(WorkIndex::open_with(
            chain.clone(),
            Arc::new(WorkSummaryFold),
        )),
        chain.paths().data_dir(),
    );
    assert_eq!(again.summaries(&Query::default()), before);
}

/// 段1設計 決め48：要約の照合の値・訂正版の判定の値・出力の場所は、作品の見え方から作った値と同じ（出力の場所と記録した
/// 訂正版の版は訂正の行を当てた後）。写しを書いて開き直した後も同じ。
#[test]
fn summary_keys_follow_rows() {
    use crate::works::{ERRATA_FIELD, LOCATIONS_FIELD};
    let root = tempdir();
    let (works, index, chain, photo) = works_with_fold(&root);
    let a = WorkId::from_bits(91);
    let b = WorkId::from_bits(92);
    let mut wa = sample_work(a, &photo, &uuid::Uuid::now_v7().to_string());
    wa.rights.enclosure_hashes = Some(vec![("00_RIGHTS.txt".into(), "0".repeat(64))]);
    wa.rights.text_file_hashes = vec![("texts/common/ja/a.md".into(), "1".repeat(64))];
    works.append_work(&wa, 2026).unwrap();
    works
        .append_work(
            &sample_work(b, &photo, &uuid::Uuid::now_v7().to_string()),
            2026,
        )
        .unwrap();
    let elsewhere = root.join("elsewhere");
    works
        .correct(
            &a.display(),
            vec![
                Changed {
                    field: LOCATIONS_FIELD.into(),
                    before: serde_json::json!(null),
                    after: serde_json::json!([elsewhere.to_string_lossy()]),
                },
                Changed {
                    field: ERRATA_FIELD.into(),
                    before: serde_json::json!(0),
                    after: serde_json::json!(3),
                },
            ],
            "0.1.0",
        )
        .unwrap();
    let check = |w: &Works| {
        let views = w.works(&Query::default());
        let mut keys = w.match_keys();
        keys.sort_by(|x, y| x.id.cmp(&y.id));
        let mut want: Vec<MatchKey> = views.iter().map(MatchKey::of).collect();
        want.sort_by(|x, y| x.id.cmp(&y.id));
        assert_eq!(keys, want);
        let mut ek = w.errata_keys();
        ek.sort_by(|x, y| x.id.cmp(&y.id));
        let mut ew: Vec<ErrataKey> = views.iter().map(ErrataKey::of).collect();
        ew.sort_by(|x, y| x.id.cmp(&y.id));
        assert_eq!(ek, ew);
        let ka = ek.iter().find(|k| k.id == a.display()).unwrap();
        assert_eq!(
            (ka.enclosure, ka.errata_done, ka.text_files.len()),
            (true, 3, 1)
        );
        assert!(w.is_output_location(&elsewhere));
        assert!(!w.is_output_location(&root.join("never")));
    };
    check(&works);
    index.flush().unwrap();
    let again = Works::new(
        chain.clone(),
        Arc::new(WorkIndex::open_with(
            chain.clone(),
            Arc::new(WorkSummaryFold),
        )),
        chain.paths().data_dir(),
    );
    check(&again);
}

/// 段1設計 決め48 (d)：照合の値と訂正版の判定の値は作品ごとに1つ（重複の行は同じ識別番号。第3章 9。最初の行）。
/// 作品の並びから作る時も同じ。
#[test]
fn keys_are_one_per_work() {
    let root = tempdir();
    let (works, _index, _chain, photo) = works_with_fold(&root);
    let a = WorkId::from_bits(93);
    let batch = uuid::Uuid::now_v7().to_string();
    let first = sample_work(a, &photo, &batch);
    let mut dup = first.clone();
    dup.duplicate_of = Some(a.display());
    works.append_work(&first, 2026).unwrap();
    works.append_work(&dup, 2026).unwrap();
    assert_eq!(works.summaries(&Query::default()).len(), 2, "一覧は行ごと");
    assert_eq!(works.match_keys().len(), 1);
    assert_eq!(works.errata_keys().len(), 1);
    let views = works.works(&Query::default());
    assert_eq!(views.len(), 2);
    assert_eq!(
        crate::works::WorkSource::match_keys(views.as_slice()).len(),
        1
    );
}

/// 段1設計 決め49：作品の追記の行（ここでは表示の訂正）は書く端末の追記の流れ `<一括>/<端末>` に入り、一括の流れの
/// ファイルは作品の行だけのまま。作品の見え方と要約は追記の流れの行を当て、写しを書いて開き直しても同じ。
#[test]
fn follow_ups_go_to_own_follow_up_stream() {
    let root = tempdir();
    let (works, index, chain, photo) = works_with_fold(&root);
    let a = WorkId::from_bits(95);
    let (stream, _) = works
        .append_work(
            &sample_work(a, &photo, &uuid::Uuid::now_v7().to_string()),
            2026,
        )
        .unwrap();
    let data = chain.paths().data_dir();
    let batch_file = data.join(format!("{stream}.jsonl"));
    let len = std::fs::metadata(&batch_file).unwrap().len();
    works
        .correct(&a.display(), shoot_change("秋", "冬"), "0.1.0")
        .unwrap();
    assert_eq!(
        std::fs::metadata(&batch_file).unwrap().len(),
        len,
        "一括の流れは作品の行だけ"
    );
    let device = chain.signer().device_id().display();
    assert!(data.join(format!("{stream}/{device}.jsonl")).is_file());
    assert_eq!(
        works.work(&a.display()).unwrap().shoot_now.as_deref(),
        Some("冬")
    );
    let shoot = |w: &Works| w.summaries(&Query::default())[0].shoot.clone();
    assert_eq!(shoot(&works).as_deref(), Some("冬"));
    index.flush().unwrap();
    let again = Works::new(
        chain.clone(),
        Arc::new(WorkIndex::open_with(
            chain.clone(),
            Arc::new(WorkSummaryFold),
        )),
        chain.paths().data_dir(),
    );
    assert_eq!(shoot(&again).as_deref(), Some("冬"));
}

/// 連鎖の署名者の端末の番号（原本の確かめの「自分」。段1設計 決め50 (b)）。
fn own_device(chain: &Chain) -> String {
    chain.signer().device_id().display()
}

/// 更新の日時を1時間前にする（確かめの racy の幅の外。段1設計 決め50 (c)）。置いた時刻を返す。
fn set_old_mtime(p: &Path) -> std::time::SystemTime {
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    set_mtime(p, old);
    old
}

fn set_mtime(p: &Path, t: std::time::SystemTime) {
    std::fs::File::options()
        .write(true)
        .open(p)
        .unwrap()
        .set_modified(t)
        .unwrap();
}

/// 原本の確かめの見本（段1設計 決め50）：RAW の版を持つ作品。戻りは作品の識別番号、本体のファイル、RAW のファイル。
fn work_with_raw(works: &Works, root: &Path, n: u64) -> (String, PathBuf, PathBuf) {
    let dir = root.join(format!("shoot{n}"));
    std::fs::create_dir_all(&dir).unwrap();
    let main = write_jpeg(&dir, "p.jpg", 64, 48);
    let raw = dir.join("p.cr3");
    std::fs::write(&raw, format!("raw-{n}")).unwrap();
    let raw_sha = core_common::hash::hex(&core_common::hash::sha256_file(&raw).unwrap());
    let mut w = sample_work(
        WorkId::from_bits(100 + n),
        &main,
        &uuid::Uuid::now_v7().to_string(),
    );
    w.original.versions.push(OriginalVersion {
        sha256: raw_sha,
        path: raw.to_string_lossy().to_string(),
        kind: "raw".into(),
        at: "2026-10-03T00:00:00Z".into(),
    });
    works.append_work(&w, 2026).unwrap();
    (w.id.display, main, raw)
}

/// 段1設計 決め50 (a)：RAW を別の場所へ写して結び付け直しても、確かめは本体の原本を「変わった」と言わない（前は
/// どの SHA-256 の結び付け直しでも最後の場所を本体の場所として比べた）。
#[test]
fn relinked_raw_is_not_changed() {
    let root = tempdir();
    let (works, _index, chain, _photo) = works_with_fold(&root);
    let (id, _main, raw) = work_with_raw(&works, &root, 1);
    let moved = root.join("moved.cr3");
    std::fs::rename(&raw, &moved).unwrap();
    works.link_original(&id, &moved).unwrap();
    let issues = works.verify_originals(&own_device(&chain), crate::now());
    assert!(issues.is_empty(), "{issues:?}");
}

/// 段1設計 決め50 (a)：RAW の版も原本として確かめる（無ければ「無い」）。
#[test]
fn raw_versions_are_checked() {
    let root = tempdir();
    let (works, _index, chain, _photo) = works_with_fold(&root);
    let (id, _main, raw) = work_with_raw(&works, &root, 2);
    std::fs::remove_file(&raw).unwrap();
    let issues = works.verify_originals(&own_device(&chain), crate::now());
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert_eq!(
        (
            issues[0].work_id.as_str(),
            issues[0].kind,
            issues[0].file_kind.as_str()
        ),
        (id.as_str(), IssueKind::Missing, "raw")
    );
    // G-12 の印は端末の記録から（ファイルを読まない）
    assert_eq!(works.original_issues(&own_device(&chain)), issues);
}

/// 段1設計 決め50 (c)：大きさと更新の日時が前の確かめと同じ原本は読まない（読めなくしても次の確かめは問題なし）。
#[cfg(unix)]
#[test]
fn unchanged_files_are_not_read() {
    use std::os::unix::fs::PermissionsExt as _;
    let root = tempdir();
    let (works, _index, chain, _photo) = works_with_fold(&root);
    let (_id, main, _raw) = work_with_raw(&works, &root, 3);
    // 更新の日時を確かめの時刻より十分前にする（racy の幅の外）
    set_old_mtime(&main);
    let me = own_device(&chain);
    assert!(works.verify_originals(&me, crate::now()).is_empty());
    std::fs::set_permissions(&main, std::fs::Permissions::from_mode(0o000)).unwrap();
    let issues = works.verify_originals(&me, crate::now());
    std::fs::set_permissions(&main, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(issues.is_empty(), "読まずに前の確かめを使う {issues:?}");
}

/// 段1設計 決め51：探す口は大きさが同じファイルだけを読む。大きさの違う読めないファイルで落ちず、大きさが同じで中身の
/// 違うファイルは合わず、動かした本物だけが見つかる。
#[cfg(unix)]
#[test]
fn find_originals_by_size() {
    use std::os::unix::fs::PermissionsExt as _;
    let root = tempdir();
    let dir = root.join("search/sub");
    std::fs::create_dir_all(&dir).unwrap();
    let real = dir.join("real.jpg");
    std::fs::write(&real, b"0123456789").unwrap();
    let sha = core_common::hash::hex(&core_common::hash::sha256(b"0123456789"));
    let same_size = root.join("search/same.jpg");
    std::fs::write(&same_size, b"abcdefghij").unwrap();
    let locked = root.join("search/locked.jpg");
    std::fs::write(&locked, b"different size").unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    let found = Works::find_originals(
        &root.join("search"),
        &[(sha.clone(), Some(10))],
        &core_common::progress::Cancel::new(),
        &|_| {},
    );
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(found, vec![(sha, real)]);
}

/// 段1設計 決め51：探す口はファイルごとに取り消しを見る。取り消した後は、本物があっても探さない。
#[test]
fn find_originals_stops_when_cancelled() {
    let root = tempdir();
    let dir = root.join("search");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("real.jpg"), b"0123456789").unwrap();
    let sha = core_common::hash::hex(&core_common::hash::sha256(b"0123456789"));
    let cancel = core_common::progress::Cancel::new();
    cancel.request();
    let found = Works::find_originals(&dir, &[(sha.clone(), Some(10))], &cancel, &|_| {});
    assert!(found.is_empty(), "{found:?}");
    let found = Works::find_originals(
        &dir,
        &[(sha.clone(), Some(10))],
        &core_common::progress::Cancel::new(),
        &|_| {},
    );
    assert_eq!(found.len(), 1, "取り消していなければ見つかる");
}

/// 段1設計 決め51：確かめの記録は「無い」になっても前に確かめた時の大きさを残す（探す時に大きさで候補を絞る）。
#[test]
fn missing_keeps_last_size() {
    let root = tempdir();
    let (works, _index, chain, _photo) = works_with_fold(&root);
    let (_id, main, _raw) = work_with_raw(&works, &root, 5);
    let size = std::fs::metadata(&main).unwrap().len();
    let me = own_device(&chain);
    assert!(works.verify_originals(&me, crate::now()).is_empty());
    std::fs::remove_file(&main).unwrap();
    assert_eq!(works.verify_originals(&me, crate::now()).len(), 1);
    let rec = crate::originals::Checks::new(chain.clone()).read();
    let e = rec
        .values()
        .find(|e| e.path == main.to_string_lossy())
        .unwrap();
    assert_eq!(
        (e.state, e.size),
        (crate::originals::CheckState::Missing, size)
    );
}

/// 段1設計 決め50 (c)：大きさと更新の日時を保って中身を替えても、全部を読んでから30日未満は読まず、30日を過ぎると読み
/// 直して「変わった」と言う（決まった間隔の確かめ）。
#[test]
fn files_are_reread_after_thirty_days() {
    let root = tempdir();
    let (works, _index, chain, _photo) = works_with_fold(&root);
    let (_id, main, _raw) = work_with_raw(&works, &root, 4);
    let old = set_old_mtime(&main);
    let me = own_device(&chain);
    let t0 = crate::now();
    assert!(works.verify_originals(&me, t0).is_empty());
    let len = std::fs::metadata(&main).unwrap().len() as usize;
    std::fs::write(&main, vec![0u8; len]).unwrap();
    set_mtime(&main, old);
    assert!(
        works
            .verify_originals(&me, t0 + time::Duration::days(1))
            .is_empty(),
        "30日未満は読まない"
    );
    let issues = works.verify_originals(&me, t0 + time::Duration::days(31));
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert_eq!(issues[0].kind, IssueKind::Changed);
}

/// 共同の権利者の名の表示の訂正（段1設計 決め47）：見せる名は訂正の後、作品データの `co_rights` は元のまま。
/// 共同の権利者の無い作品は無し。
#[test]
fn coholder_display_correction() {
    let root = tempdir();
    let (works, _index, _chain, photo) = works_with_fold(&root);
    let a = WorkId::from_bits(87);
    let b = WorkId::from_bits(88);
    let batch = uuid::Uuid::now_v7().to_string();
    let mut wa = sample_work(a, &photo, &batch);
    wa.co_rights = Some(CoRights {
        handle: "B".into(),
        root_sha256: "0".repeat(64),
        document_sha256: "1".repeat(64),
    });
    works.append_work(&wa, 2026).unwrap();
    works
        .append_work(&sample_work(b, &photo, &batch), 2026)
        .unwrap();
    works
        .correct(
            &a.display(),
            vec![Changed {
                field: "coholder".into(),
                before: serde_json::json!("B"),
                after: serde_json::json!("C"),
            }],
            "0.1.0",
        )
        .unwrap();
    let va = works.work(&a.display()).unwrap();
    assert_eq!(va.coholder_now.as_deref(), Some("C"));
    assert_eq!(
        va.data.co_rights.unwrap().handle,
        "B",
        "作品データは元のまま"
    );
    assert_eq!(works.work(&b.display()).unwrap().coholder_now, None);
}

/// 保留の時刻証明の数えと保留の作品は要約から（段1設計 決め46 (f)、段2設計 項6 (d)）。
#[test]
fn pending_counts_from_summaries() {
    let root = tempdir();
    let (works, _index, _chain, photo) = works_with_fold(&root);
    let a = WorkId::from_bits(85);
    let b = WorkId::from_bits(86);
    let batch = uuid::Uuid::now_v7().to_string();
    works
        .append_work(&sample_work(a, &photo, &batch), 2026)
        .unwrap();
    let wb = sample_work(b, &photo, &batch);
    works.append_work(&wb, 2026).unwrap();
    works.record_timestamps(&a.display(), &[]).unwrap();
    assert_eq!(works.pending_timestamps_count(), 1);
    assert_eq!(
        works.pending(),
        vec![(b.display(), wb.output.sha256.clone())]
    );
}

#[test]
fn works_rows_fold_and_originals() {
    let root = tempdir();
    let id = identity_in(&root, "あや", Role::Cosplayer);
    let schema = Arc::new(Schema::new());
    let chain = Arc::new(Chain::with_clock(
        id.paths.clone(),
        id.store.signer(),
        schema.clone(),
        ClockSource::Own(Clock::open_for_test(&id.paths.state_dir())),
    ));
    let index = Arc::new(WorkIndex::open_with(
        chain.clone(),
        Arc::new(WorkSummaryFold),
    ));
    let me = own_device(&chain);
    let works = Works::new(chain.clone(), index.clone(), id.paths.data_dir());
    let photo = write_jpeg(&root, "orig.jpg", 64, 48);
    let wid = WorkId::from_bits(77);
    let batch = uuid::Uuid::now_v7().to_string();
    let (stream, seq) = works
        .append_work(&sample_work(wid, &photo, &batch), 2026)
        .unwrap();
    assert_eq!(stream, format!("works/2026/{batch}"));
    assert_eq!(seq, 1);
    assert!(index.lookup(wid).unwrap().is_some());
    works
        .correct(
            &wid.display(),
            vec![Changed {
                field: "shoot".into(),
                before: serde_json::json!("秋"),
                after: serde_json::json!("秋の撮影"),
            }],
            "0.1.0",
        )
        .unwrap();
    works
        .record_published(
            &wid.display(),
            Published {
                url: "https://x.com/aya/status/1".into(),
                platform: Some("x".into()),
                posted_on: None,
            },
        )
        .unwrap();
    assert_eq!(works.pending_timestamps_count(), 1);
    let v = works.work(&wid.display()).unwrap();
    assert_eq!(v.corrections.len(), 1);
    assert_eq!(v.published[0].url, "https://x.com/aya/status/1");
    // 作った日時の推定と時計の印は作品の行の時刻から（訂正・公開の行でない。段1設計 決め58。第1章 10.7）
    let row_clock = chain
        .read_group(&v.stream)
        .unwrap()
        .rows
        .into_iter()
        .find(|(s, r)| s == &v.stream && r.seq == v.seq)
        .unwrap()
        .1
        .clock;
    assert_eq!(
        v.created_estimated,
        row_clock.estimated_at().map(crate::rfc3339)
    );
    assert_eq!(v.clock_jumped, row_clock.jumped);
    // 撮影の名前の絞りは表示の訂正の後の値（段1設計 決め46 (c)。第3章 7.2）
    assert_eq!(
        works
            .works(&Query {
                shoot: Some("秋の撮影".into()),
                ..Default::default()
            })
            .len(),
        1
    );
    assert!(works
        .works(&Query {
            shoot: Some("秋".into()),
            ..Default::default()
        })
        .is_empty());
    assert!(works
        .works(&Query {
            original_sha256: Some("f".repeat(64)),
            ..Default::default()
        })
        .is_empty());
    // 原本：結び付け、確かめ、探す、RAW の対。
    let other = write_jpeg(&root, "other.jpg", 32, 24);
    let e = works.link_original(&wid.display(), &other).err().unwrap();
    assert_eq!((e.category, e.number), (Category::STO, 15));
    works.link_original(&wid.display(), &photo).unwrap();
    assert_eq!(
        works
            .work(&wid.display())
            .unwrap()
            .data
            .original
            .versions
            .len(),
        1
    );
    assert!(works.verify_originals(&me, crate::now()).is_empty());
    let moved = root.join("moved.jpg");
    std::fs::rename(&photo, &moved).unwrap();
    let issues = works.verify_originals(&me, crate::now());
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].kind, IssueKind::Missing);
    let sha = core_common::hash::hex(&core_common::hash::sha256_file(&moved).unwrap());
    let wanted: Vec<(String, Option<u64>)> = works
        .missing_originals(&me)
        .into_iter()
        .map(|(f, _, size)| (f.sha256, size))
        .collect();
    assert_eq!(
        Works::find_originals(
            &root,
            &wanted,
            &core_common::progress::Cancel::new(),
            &|_| {}
        ),
        vec![(sha, moved.clone())]
    );
    std::fs::write(root.join("moved.CR2"), b"raw").unwrap();
    assert_eq!(
        Works::paired_raw(&moved).unwrap().file_name().unwrap(),
        "moved.CR2"
    );
    // 保留の後付け。
    assert_eq!(works.pending(), vec![(wid.display(), "1".repeat(64))]);
}

// ---- 書き出しの流れ（端から端）

/// 書き出しの環境（接続なし・時刻証明は保留）。戻りは（環境、連鎖、索引、形）。
fn export_env(id: &Ident) -> (ExportEnv, Arc<Chain>, Arc<WorkIndex>, Arc<Schema>) {
    let paths = id.paths.clone();
    let schema = Arc::new(Schema::new());
    let chain = Arc::new(Chain::with_clock(
        paths.clone(),
        id.store.signer(),
        schema.clone(),
        ClockSource::Own(Clock::open_for_test(&paths.state_dir())),
    ));
    let index = Arc::new(WorkIndex::open_with(
        chain.clone(),
        Arc::new(WorkSummaryFold),
    ));
    let onnx = core_mark::Onnx::new(&assets());
    let watermark: Arc<dyn core_mark::Watermark> = onnx.watermark().unwrap();
    let mut fonts = core_render::Fonts::new();
    fonts.load_bundled(&assets()).unwrap();
    let env = ExportEnv {
        paths: paths.clone(),
        chain: chain.clone(),
        work_index: index.clone(),
        identity: id.store.clone(),
        keystore: id.keystore.clone(),
        watermark,
        color: core_image::color::default_engine(),
        color_engine_name: "moxcms".into(),
        fonts: Arc::new(fonts),
        keep: Default::default(),
        app_version: "0.1.0".into(),
        pdq_threshold: 31,
        http: None,
        tsa_set: vec![],
        timestamps: Arc::new(Timestamps::new(
            paths.clone(),
            Arc::new(Clock::open_for_test(&paths.state_dir().join("ts-clock"))),
            schema.clone(),
        )),
        batch_id: uuid::Uuid::now_v7(),
        lang: Lang::Ja,
        rights_fields: None,
        known_roots: vec![],
        assets_dir: paths.data_dir().join("assets"),
    };
    (env, chain, index, schema)
}

/// 作業の差し込みの値（あや、撮影の名前 aki）。
fn insert_ctx() -> core_work::InsertContext {
    core_work::InsertContext {
        handle: "あや".into(),
        role: core_work::Role::Cosplayer,
        accounts: vec!["https://x.com/aya".into()],
        grantor: None,
        grant_id: None,
        coholder: None,
        coholder_role: None,
        shoot: Some("aki".into()),
        export_date: "2026-10-03".into(),
        license_short: None,
        work_id: core_work::SAMPLE_WORK_ID.into(),
    }
}

/// 受け渡し用の同封（説明のファイル1つ）。
fn test_enclosure() -> core_rights::Enclosure {
    core_rights::Enclosure {
        files: vec![core_rights::EnclosureFile {
            name: "00_RIGHTS_README.txt".into(),
            bytes: b"readme".to_vec(),
        }],
        hashes: vec![(
            "00_RIGHTS_README.txt".into(),
            core_common::hash::sha256(b"readme"),
        )],
        text_file_hashes: vec![],
        ref_version: 1,
        scope_version: 3,
    }
}

#[test]
fn export_one_end_to_end_sns_and_delivery() {
    let root = tempdir();
    let id = identity_in(&root, "あや", Role::Cosplayer);
    let paths = id.paths.clone();
    let (env, chain, index, schema) = export_env(&id);
    // 作業（core-work）。同じ写真の写しを1枚足して duplicate_of を見る。
    let photos_dir = root.join("photos");
    std::fs::create_dir_all(&photos_dir).unwrap();
    let p1 = write_jpeg(&photos_dir, "IMG_0001.jpg", 800, 600);
    // Z2：撮影日時と機種を持つ原本
    let with_exif = core_image::metadata::Metadata::write_rights_metadata(
        &std::fs::read(&p1).unwrap(),
        &Default::default(),
        &core_image::exif::CaptureFields {
            date_time_original: Some("2026:09:20 10:00:00".into()),
            make: Some("Canon".into()),
            model: Some("EOS R5".into()),
        },
    )
    .unwrap();
    std::fs::write(&p1, with_exif).unwrap();
    let p2 = photos_dir.join("IMG_0002.jpg");
    std::fs::copy(&p1, &p2).unwrap();
    let templates = core_work::Templates::new(paths.data_dir(), schema.clone());
    let sessions = core_work::Sessions::new(paths.data_dir(), schema.clone());
    let t = templates.create(Lang::Ja).unwrap();
    let presets = vec![
        core_work::ExportPreset::builtin()[0].clone(),
        core_work::ExportPreset::builtin()[6].clone(),
    ];
    let mut session = sessions
        .create(
            "作業",
            &[p1.clone(), p2.clone()],
            &t,
            presets,
            true,
            insert_ctx(),
        )
        .unwrap();
    // 決め53：作業の役割（撮影者）は署名の情報の役割（コスプレイヤー）と違ってよい（第2章 2.3）
    session.inserts.role = core_work::Role::Photographer;
    let items = core_work::Exporting::export_plan(&session, &|_| false, &mut WorkId::random);
    assert_eq!(items.len(), 4);
    let out_root = root.join("out");
    let planned =
        Naming::plan_names(&out_root, &session, &items, "20261003", &OsNameSanitizer).unwrap();
    let queue = ExportQueue::new(&paths, schema.clone());
    let scope = core_rights::PermittedScope::parse("P2+A1").unwrap();
    let enclosure = test_enclosure();
    let mut results = Vec::new();
    for (i, item) in items.iter().enumerate() {
        let enc = if item.preset.is_delivery() {
            Some(&enclosure)
        } else {
            None
        };
        let exported = Exporter::export_one(&env, &queue, &session, item, &planned[i], &scope, enc)
            .unwrap_or_else(|e| panic!("{:?} {:?}", e.stage, e.event));
        // B1：原本は機種などを持つが位置は持たない（試験の原本）。読めない ICC も無い
        assert!(!exported
            .notes
            .iter()
            .any(|n| n.key == "core.sign.note.icc_unusable"));
        let data = exported.data;
        // 段1設計 20：`export_one` は撮影を読むだけ。済みの記録は呼ぶ側が書く（app-client と同じ並び）。
        let photo = session
            .photos
            .iter()
            .find(|p| p.index == item.photo)
            .unwrap();
        assert!(!photo.exported(&item.preset));
        core_work::Exporting::mark_exported(
            &mut session,
            item.photo,
            &item.preset,
            item.work_id,
            &data.output.sha256,
        );
        results.push(data);
    }
    // 出力の名前と中身。
    let x_item = items
        .iter()
        .position(|i| i.preset == core_work::PresetId::X)
        .unwrap();
    let x_path = &planned[x_item].final_path;
    assert!(x_path.is_file(), "{x_path:?}");
    assert!(x_path
        .to_string_lossy()
        .contains("20261003_aki_sns/X/IMG_0001_"));
    assert!(!planned[x_item].temp_path.exists());
    assert!(queue.temps().is_empty());
    let d_item = items.iter().position(|i| i.preset.is_delivery()).unwrap();
    assert!(planned[d_item]
        .final_path
        .to_string_lossy()
        .contains("20261003_aki_delivery/aki-001-"));
    assert!(planned[d_item].final_path.is_file());
    let d = &results[d_item];
    assert_eq!(d.stream, Stream::Delivery);
    assert_eq!(d.rights.enclosure_hashes.as_ref().unwrap().len(), 1);
    assert_eq!(d.rights.scope_id, "P2+A1");
    assert_eq!(d.tsa.state, TsaState::Pending, "接続が無ければ保留");
    assert_eq!(d.output.format, "jpg");
    // 2枚目（同じ SHA-256）は duplicate_of。
    let dup = results.iter().find(|r| r.duplicate_of.is_some()).unwrap();
    assert_eq!(dup.original.sha256, results[x_item].original.sha256);
    // 作品データが連鎖と索引にあり、確かめで自分の署名・透かしが読める。
    let works = Works::new(chain.clone(), index.clone(), paths.data_dir());
    let v = works.work(&results[x_item].id.display).unwrap();
    assert_eq!(v.data.output.sha256, results[x_item].output.sha256);
    // work_record_signer_root_is_the_fingerprint（段1設計 決め42）：署名者のルートは指紋（証明書の SHA-256 でない）
    let my_root = id.store.current().unwrap().root_cert;
    assert_eq!(
        v.data.signer.root_sha256,
        crate::root_fingerprint_hex(&my_root).unwrap()
    );
    assert_ne!(v.data.signer.root_sha256, crate::sha256_hex(&my_root));
    assert_eq!(works.pending_timestamps_count(), 4);
    let insp = Inspector::inspect(
        x_path,
        Some(&id.store),
        Some(env.watermark.as_ref()),
        &[],
        None,
    )
    .unwrap();
    assert_eq!(insp.existing, ExistingSignature::OwnRoot);
    assert_eq!(
        insp.watermark_id.map(|w| w.display()),
        Some(results[x_item].id.display.clone())
    );
    assert_eq!(
        insp.pdq.as_deref(),
        Some(results[x_item].output.pdq.as_str())
    );
    // 決め30：作品の連鎖の名前は書き出しの1回ごとの ID（作業の番号でない。第1章 8.3）
    assert_eq!(results[x_item].batch_id, env.batch_id.to_string());
    assert_ne!(results[x_item].batch_id, session.id.to_string());
    // 決め31：PDQ の画質の点も記録する（第3章 6 の「画質の点が50未満…は照合に使わず」のため）
    assert!(results[x_item].output.pdq_quality.is_some());
    assert!(results[x_item].original.pdq_quality.is_some());
    let rights: NrsdRights = serde_json::from_value(serde_json::json!({}))
        .unwrap_or_else(|_| nrsd_rights(WorkId::from_bits(0)));
    let _ = rights;
    let reader = c2pa::Reader::from_context(crate::manifest::context().unwrap())
        .with_file(x_path)
        .unwrap();
    let m = reader.active_manifest().unwrap();
    // 決め53：マニフェストの CAWG の役割は作業の役割（撮影者 → cawg.creator）。署名の情報の役割（jp.nrsd.subject）でない
    let json = reader.json();
    assert!(
        json.contains("cawg.creator") && !json.contains("jp.nrsd.subject"),
        "CAWG の役割"
    );
    let r: NrsdRights = m.find_assertion("jp.nrsd.rights").unwrap();
    assert_eq!(r.scope_id, "P2+A1");
    assert!(r.watermark);
    let actions = all_actions(m);
    let names: Vec<&str> = actions.iter().map(|a| a.action()).collect();
    assert!(
        names.contains(&"c2pa.edited")
            && names.contains(&"c2pa.watermarked.bound")
            && names.contains(&"c2pa.transcoded")
            && names.contains(&"c2pa.edited.metadata"),
        "{names:?}"
    );
    assert!(m.thumbnail().is_some());
    // 権利の記載（XMP・EXIF）が出力にある。
    let bytes = std::fs::read(x_path).unwrap();
    let (fields, capture) = core_image::metadata::Metadata::read_rights_metadata(&bytes).unwrap();
    assert_eq!(fields.dc_creator, vec!["あや"]);
    assert_eq!(fields.exif_artist, "あや");
    // Z2：第3章 8.4 の「残す（利用者が切れる）：撮影日時、カメラ・レンズの機種名」は原本から出力へ残る（既定は残す）
    // XMP（`xmp:CreateDate` は ISO 8601）と EXIF（`YYYY:MM:DD HH:MM:SS`）の両方に残る
    assert_eq!(
        capture.date_time_original.as_deref(),
        Some("2026-09-20T10:00:00")
    );
    let found = core_image::metadata::find(&bytes).unwrap();
    let ex = found
        .exif
        .as_deref()
        .and_then(core_image::exif::parse)
        .expect("EXIF");
    assert_eq!(
        ex.capture.date_time_original.as_deref(),
        Some("2026:09:20 10:00:00")
    );
    assert_eq!(ex.capture.model.as_deref(), Some("EOS R5"));
    // 作業に書き出しの済みが残る。
    assert!(session.photos[0].exported(&core_work::PresetId::X));
    assert!(session.photos[0].exported(&core_work::PresetId::Delivery));
    // 読み戻しの検証：違う作品を期待すれば SIG-006。
    let mut wrong = results[x_item].clone();
    wrong.id = WorkIdRecord::of(WorkId::from_bits(1));
    let e = Inspector::verify_readback(x_path, &wrong, env.watermark.as_ref())
        .err()
        .unwrap();
    assert_eq!((e.category, e.number), (Category::SIG, 6));
    // 決め57：通らなかった確かめの名を引数に（透かしの番号の違い → watermark、PDQ の違い → pdq）。決め71：透かしは
    // 別の番号（other:<読めた番号>）・見つからない（none）・復号器の誤り（decode:<種類>）に分ける
    let why = |e: &core_common::error::Event| match e.args.first() {
        Some(core_common::error::Arg::Text(t)) => t.clone(),
        _ => String::new(),
    };
    assert_eq!(
        why(&e),
        format!("watermark:other:{}", results[x_item].id.display)
    );
    struct Reads(fn() -> Result<Option<WorkId>, core_common::error::Event>);
    impl core_mark::Watermark for Reads {
        fn embed(
            &self,
            _: &core_common::qr::Pixels8,
            _: WorkId,
        ) -> Result<
            (core_common::qr::Pixels8, core_mark::SoftBindingValue),
            core_common::error::Event,
        > {
            unreachable!("読み戻しは埋め込まない")
        }
        fn extract(
            &self,
            _: &core_common::qr::Pixels8,
            _: bool,
        ) -> Result<Option<WorkId>, core_common::error::Event> {
            (self.0)()
        }
        fn model_info(&self) -> core_mark::ModelInfo {
            core_mark::ModelInfo {
                variant: core_mark::Variant::Q,
                model_version: String::new(),
                encoder_sha256: String::new(),
                decoder_sha256: String::new(),
            }
        }
    }
    let e = Inspector::verify_readback(x_path, &results[x_item], &Reads(|| Ok(None)))
        .err()
        .unwrap();
    assert_eq!(why(&e), "watermark:none");
    let ort = || {
        let mut ev = core_common::error::Event::new(Category::SIG, 1);
        ev.args.push(core_common::error::Arg::Text("ort".into()));
        Err(ev)
    };
    let e = Inspector::verify_readback(x_path, &results[x_item], &Reads(ort))
        .err()
        .unwrap();
    assert_eq!(why(&e), "watermark:decode:ort");
    let mut wrong_pdq = results[x_item].clone();
    wrong_pdq.output.pdq = "00".repeat(32);
    let e = Inspector::verify_readback(x_path, &wrong_pdq, env.watermark.as_ref())
        .err()
        .unwrap();
    assert_eq!(why(&e), "pdq");
    // 他人の身元の記録を持つ画像は書き出さない（SIG-004）。
    let b = identity_in(&root.join("b"), "別の人", Role::Photographer);
    let mut mb =
        ManifestBuilder::build(&manifest_input(&p1, WorkId::from_bits(5), vec![])).unwrap();
    let sb = signer_for(&b, Some("cawg.creator"), None);
    let (out, _) = ManifestBuilder::sign_with_timestamp(
        &mut mb,
        &sb,
        Format::Jpeg,
        &std::fs::read(&p1).unwrap(),
    )
    .unwrap();
    let foreign = photos_dir.join("foreign.jpg");
    std::fs::write(&foreign, out).unwrap();
    let s2 = sessions
        .create(
            "作業2",
            &[foreign],
            &t,
            vec![core_work::ExportPreset::builtin()[0].clone()],
            true,
            session.inserts.clone(),
        )
        .unwrap();
    let items2 = core_work::Exporting::export_plan(&s2, &|_| false, &mut WorkId::random);
    let planned2 =
        Naming::plan_names(&out_root, &s2, &items2, "20261003", &OsNameSanitizer).unwrap();
    let e = Exporter::export_one(&env, &queue, &s2, &items2[0], &planned2[0], &scope, None)
        .err()
        .unwrap();
    assert_eq!((e.event.category, e.event.number), (Category::SIG, 4));
}

/// 段1設計 20：`ExportEnv`・`ExportQueue`・`Session` が写真ごとの並列（`std::thread::scope`）で共有できる（`Sync`）。
#[test]
fn export_env_is_sync_for_parallel_export() {
    fn assert_sync<T: Sync>() {}
    assert_sync::<crate::exporter::ExportEnv>();
    assert_sync::<crate::ExportQueue>();
    assert_sync::<core_work::Session>();
}

/// 段1設計 21・計画 4.2：境界に出る型が specta で TypeScript に写り、64ビットの欄は `number`、`Value` は `unknown`、識別番号は `string`。
#[cfg(feature = "specta")]
#[test]
fn boundary_types_export_to_typescript() {
    let mut types = specta::Types::default();
    let _ = <crate::model::WorkView as specta::Type>::definition(&mut types);
    let _ = <crate::model::Changed as specta::Type>::definition(&mut types);
    let _ = <crate::model::Published as specta::Type>::definition(&mut types);
    let _ = <crate::works::Query as specta::Type>::definition(&mut types);
    let _ = <crate::inspector::Inspection as specta::Type>::definition(&mut types);
    let ts = specta_typescript::Typescript::default()
        .export(&types, specta_serde::PhasesFormat)
        .unwrap();
    assert!(ts.contains("export type WorkView"), "{ts}");
    assert!(ts.contains("seq: number"), "{ts}");
    // `skip_serializing_if` の欄を持つ記録の型は PhasesFormat で相ごとに割れる（統一の Format は拒む。2026-10-11 に確かめた）。
    assert!(
        ts.contains("export type Published = Published_Serialize | Published_Deserialize"),
        "{ts}"
    );
    assert!(ts.contains("before: unknown"), "{ts}");
    assert!(ts.contains("watermark_id: string | null"), "{ts}");
    assert!(ts.contains("expected_notice_code: string | null"), "{ts}");
    assert!(!ts.contains("cert_chain_der"), "{ts}");
    assert!(ts.contains("existing: ExistingSignature"), "{ts}");
    assert!(ts.contains("\"OwnRoot\""), "{ts}");
    assert!(ts.contains("root_sha256: string | null"), "{ts}");
}

// ---- 2026-12-10 の通し（段1設計 決め22〜40、段2設計 項1〜14・B1〜B4）

fn init_messages() {
    core_common::text::init(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../i18n"));
}

/// 決め27：名前の文字の段は B-011（第1章 8.6）。DEL と C1 の制御の文字も `_`。
#[test]
fn names_replace_characters_like_b011() {
    let raw = "a\u{7f}b\u{85}c.jpg";
    let (fixed, _) = OsNameSanitizer.fix(raw);
    assert_eq!(fixed, core_common::ids::misc::sanitize_filename(raw));
    assert_eq!(fixed, "a_b_c.jpg");
}

/// 決め28：`00_INDEX.txt` の3言語の見出しは文言ファイルの鍵から（第11章 DD-11-8）。
#[test]
fn index_header_comes_from_messages() {
    init_messages();
    let dir = tempdir();
    let p =
        Naming::write_index(&dir, &[(1, "ABCDE-FGHJK-MNP".into(), "a.jpg".into(), None)]).unwrap();
    let text = std::fs::read_to_string(p).unwrap();
    let lines: Vec<&str> = text.split("\r\n").collect();
    let header =
        |lang| core_common::text::text("core.sign.index.header", &Default::default(), lang);
    assert_eq!(lines[0], header(Lang::Ja));
    assert_eq!(lines[1], header(Lang::ZhHans));
    assert_eq!(lines[2], header(Lang::En));
    assert_ne!(lines[0], "core.sign.index.header", "鍵が文言ファイルにある");
}

/// 決め37：段14 で正式の名前が既にあって断られたら、一時のファイルと待ち行列の行を残さない（第3章 11）。
#[test]
fn finalize_refusal_removes_the_temp_file() {
    let root = tempdir();
    let paths = paths_in(&root);
    let q = ExportQueue::new(&paths, Arc::new(Schema::new()));
    let temp = root.join("~$a.jpg.tmp");
    let fin = root.join("a.jpg");
    std::fs::write(&temp, b"new").unwrap();
    std::fs::write(&fin, b"someone else").unwrap();
    q.add_temp(&temp).unwrap();
    let e = Exporter::finalize(&temp, &fin, &q).expect_err("既にある");
    assert_eq!((e.category, e.number), (Category::STO, 11));
    assert!(!temp.exists());
    assert!(q.temps().is_empty());
    assert_eq!(std::fs::read(&fin).unwrap(), b"someone else");
}

/// 実装の途中で見つけた物：先頭が 0x00 で次が 0x80 未満の nonce も、DER の INTEGER を冗長にしない（X.690 8.3.2。
/// 乱数の nonce の約 1/512 の要求で `fake_tsa_timestamp_and_sigtst2` が時々落ちていた）。
#[test]
fn nonce_with_leading_zero_is_canonical_der() {
    for nonce in [
        [0u8, 1, 2, 3, 4, 5, 6, 7],
        [0, 0, 0, 0, 0, 0, 0, 0],
        [0x80, 0, 0, 0, 0, 0, 0, 1],
    ] {
        let der = Rfc3161::request(b"message", &nonce).unwrap();
        assert!(TimeStampReq::from_der(&der).is_ok(), "{nonce:?}");
    }
}

/// 決め29・30：待ち行列は B-024 の書き口（読めない記録は退ける）で、項目に一括処理の ID を持つ（再開は同じ ID）。
#[test]
fn queue_uses_record_gateway_and_keeps_batch_id() {
    let root = tempdir();
    let paths = paths_in(&root);
    let file = paths.state_dir().join("export-queue.json");
    std::fs::create_dir_all(paths.state_dir()).unwrap();
    std::fs::write(&file, b"{not json").unwrap();
    let q = ExportQueue::new(&paths, Arc::new(Schema::new()));
    assert!(q.items().is_empty());
    assert!(!file.exists(), "読めない記録は退ける（STO-002）");
    let batch = uuid::Uuid::now_v7();
    q.push(uuid::Uuid::now_v7(), core_work::PresetId::X, batch)
        .unwrap();
    assert_eq!(q.items()[0].batch_id, Some(batch));
}

/// 決め23・B2：作業の承認書が無い（見つからない）と SIG-008。共同の権利者は書面が無ければ記名しない（第2章 5.1・5.4）。
#[test]
fn rights_documents_refuse_missing_grant_and_skip_coholder_without_document() {
    let root = tempdir();
    let id = identity_in(&root, "あや", Role::Cosplayer);
    let schema = Arc::new(Schema::new());
    let photos = root.join("photos");
    std::fs::create_dir_all(&photos).unwrap();
    let p = write_jpeg(&photos, "IMG_0001.jpg", 320, 240);
    let templates = core_work::Templates::new(id.paths.data_dir(), schema.clone());
    let sessions = core_work::Sessions::new(id.paths.data_dir(), schema.clone());
    let t = templates.create(Lang::Ja).unwrap();
    let ctx = core_work::InsertContext {
        handle: "あや".into(),
        role: core_work::Role::Cosplayer,
        accounts: vec!["https://x.com/aya".into()],
        grantor: None,
        grant_id: None,
        coholder: None,
        coholder_role: None,
        shoot: Some("aki".into()),
        export_date: "2026-10-03".into(),
        license_short: None,
        work_id: core_work::SAMPLE_WORK_ID.into(),
    };
    let mut s = sessions
        .create("作業", &[p], &t, vec![], true, ctx)
        .unwrap();
    let cap = core_image::exif::CaptureFields::default();
    s.coholder = Some(core_work::WorkParty {
        handle: "けい".into(),
        notice_code: "NRSD-00000-00000-00000-00000".into(),
    });
    let docs = Exporter::rights_documents(&id.store, &s, &cap).unwrap();
    assert!(
        docs.co_rights.is_none(),
        "書面の無い共同の権利者は記名しない"
    );
    assert!(docs.grant.is_none());
    s.grant = Some(uuid::Uuid::now_v7());
    let e = Exporter::rights_documents(&id.store, &s, &cap)
        .err()
        .expect("無い承認書");
    assert_eq!((e.category, e.number), (Category::SIG, 8));
}

/// 主たる権利者 A が承認を受けた者 B へ作った承認書を B が取り込み、B の作業の承認書にする（決め44 の試験の組み立て）。
fn grantee_with_grant(term: Option<core_identity::grants::Term>) -> GrantFixture {
    use core_identity::grants::{Counterparty, Grants, Scope};
    let (ra, rb) = (tempdir(), tempdir());
    let a = identity_in(&ra, "あや", Role::Cosplayer);
    let b = identity_in(&rb, "けい", Role::Authorized);
    let to = Counterparty {
        handle: "けい".into(),
        notice_code: b.store.current().unwrap().notice_code.display(),
    };
    let all = Scope {
        all: true,
        ..Default::default()
    };
    let doc = Grants::new(&a.store)
        .create_grant(&to, all, term, "全作品", None)
        .unwrap();
    Grants::new(&b.store)
        .import(&serde_json::to_vec(&doc).unwrap())
        .unwrap();
    let schema = Arc::new(Schema::new());
    let photos = rb.join("photos");
    std::fs::create_dir_all(&photos).unwrap();
    let p = write_jpeg(&photos, "IMG_0001.jpg", 320, 240);
    let templates = core_work::Templates::new(b.paths.data_dir(), schema.clone());
    let t = templates.create(Lang::Ja).unwrap();
    let ctx = core_work::InsertContext {
        handle: "けい".into(),
        role: core_work::Role::Authorized,
        accounts: vec!["https://x.com/aya".into()],
        grantor: None,
        grant_id: Some(uuid::Uuid::parse_str(&doc.id).unwrap()),
        coholder: None,
        coholder_role: None,
        shoot: Some("aki".into()),
        export_date: "2026-10-03".into(),
        license_short: None,
        work_id: core_work::SAMPLE_WORK_ID.into(),
    };
    let s = core_work::Sessions::new(b.paths.data_dir(), schema)
        .create("作業", &[p], &t, vec![], true, ctx)
        .unwrap();
    GrantFixture {
        a,
        b,
        doc,
        session: s,
    }
}

struct GrantFixture {
    a: Ident,
    b: Ident,
    doc: core_identity::grants::Document,
    session: core_work::Session,
}

/// 決め44・段2設計 SC1：一括の開始の後に取り込んだ取り消し書では残りの写真を止めない（第2章 5.4「途中で届いた取り消しは
/// 次の書き出しから効く」）。取り消しの確かめは開始の前（app-client の `precheck`）。
#[test]
fn rights_documents_ignore_revocation_after_start() {
    use core_identity::grants::Grants;
    let f = grantee_with_grant(None);
    let cap = core_image::exif::CaptureFields::default();
    Exporter::rights_documents(&f.b.store, &f.session, &cap).expect("開始の時に合う");
    let rev = Grants::new(&f.a.store)
        .create_revoke(&f.doc.id, "終わり")
        .unwrap();
    let gb = Grants::new(&f.b.store);
    gb.import(&serde_json::to_vec(&rev).unwrap()).unwrap();
    assert!(gb.is_revoked(&f.doc.id));
    let docs = Exporter::rights_documents(&f.b.store, &f.session, &cap)
        .expect("一括の途中で届いた取り消しは次の書き出しから効く");
    assert!(docs.grant.is_some());
}

/// 決め45：出力の承認書の要旨の SHA-256 から、この端末の承認書の番号と取り消し済みかを引く（第13章 H-23。
/// 取り消し書を取り込む前は偽、後は真。無い承認書は番号も無い）。調べ（`inspect`）はこの関数を呼ぶ。
#[test]
fn own_grant_lookup_marks_revoked_grants() {
    use core_identity::grants::Grants;
    let f = grantee_with_grant(None);
    let gb = Grants::new(&f.b.store);
    let sha = core_common::hash::hex(&core_common::hash::sha256(&gb.bytes_of(&f.doc.id).unwrap()));
    assert_eq!(
        crate::inspector::own_grant_of(&f.b.store, &sha),
        (Some(f.doc.id.clone()), false)
    );
    let rev = Grants::new(&f.a.store)
        .create_revoke(&f.doc.id, "終わり")
        .unwrap();
    gb.import(&serde_json::to_vec(&rev).unwrap()).unwrap();
    assert_eq!(
        crate::inspector::own_grant_of(&f.b.store, &sha),
        (Some(f.doc.id.clone()), true)
    );
    assert_eq!(
        crate::inspector::own_grant_of(&f.b.store, &"00".repeat(32)),
        (None, false)
    );
}

/// 決め44・段2設計 SC3：撮影日の無い写真は書き出しの日（端末の地方時の暦の日）で承認書の期限と比べる（第2章 5.3）。
#[test]
fn rights_documents_undated_photo_uses_local_today() {
    use core_identity::grants::Term;
    let today = core_common::clock::local_today();
    let cap = core_image::exif::CaptureFields::default();
    let ok = grantee_with_grant(Some(Term {
        start: (today - time::Duration::days(10)).to_string(),
        end: today.to_string(),
    }));
    Exporter::rights_documents(&ok.b.store, &ok.session, &cap).expect("今日まで");
    let ended = grantee_with_grant(Some(Term {
        start: (today - time::Duration::days(10)).to_string(),
        end: (today - time::Duration::days(1)).to_string(),
    }));
    let e = Exporter::rights_documents(&ended.b.store, &ended.session, &cap)
        .err()
        .expect("昨日まで");
    assert_eq!((e.category, e.number), (Category::SIG, 8));
}

/// 決め33：第3章 10.2 の表の10個の番号の言葉が文言ファイル（3言語）にある。
#[test]
fn status_words_are_in_messages() {
    init_messages();
    for code in [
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
    ] {
        let key = Inspector::status_word_key(code);
        for lang in [Lang::Ja, Lang::ZhHans, Lang::En] {
            let w = core_common::text::text(&key, &Default::default(), lang);
            assert_ne!(w, key, "{code} {lang:?}");
        }
    }
}

/// 決め24・B1：除去の結果と読めない ICC は処理の一覧の知らせ（誤りの `Event` でない）。鍵は文言ファイル（3言語）にある。
#[test]
fn export_notes_from_strip_report_and_color() {
    use core_image::metadata::{Removed, StripReport};
    init_messages();
    let report = StripReport {
        removed: vec![Removed::Gps, Removed::Serials],
    };
    let color = core_common::error::Event::new(Category::IMG, 9);
    // 決め55：下限の品質でも容量の上限を超えた写真（台帳 INP-018「知らせて出す」）
    let notes = crate::exporter::notes_of(&report, Some(&color), true);
    let keys: Vec<&str> = notes.iter().map(|n| n.key.as_str()).collect();
    assert_eq!(
        keys,
        vec![
            "core.sign.note.location_removed",
            "core.sign.note.device_removed",
            "core.sign.note.icc_unusable",
            "core.sign.note.over_size_limit"
        ]
    );
    for k in keys {
        assert_ne!(core_common::text::text(k, &Default::default(), Lang::Ja), k);
    }
    assert!(crate::exporter::notes_of(&StripReport::default(), None, false).is_empty());
}

/// 決め32：ISCC の誤りでは写真を止めず「なし」で続ける（台帳 IMG-002）。
#[test]
fn iscc_failure_is_none_not_a_stop() {
    let bad = core_common::qr::Pixels8 {
        width: 0,
        height: 0,
        rgb: vec![],
    };
    assert!(Exporter::output_iscc(&bad, b"bytes").is_none());
}

/// 段1設計 決め34（CS13）：c2pa の部品が失敗する道は SIG-007（台帳の条件「マニフェストの作成・署名・埋め込みに失敗した
/// （設定・素材・形式）」。扱いは「その写真を止め、理由を一覧に出す」）。素材（原本が読めない）、形式（JPEG と言って PNG の
/// バイトを渡す）、署名の鍵（鍵のバイトが壊れている）。設定は c2pa 0.91.1 が `trust.anchors` の起点を確かめずに足すので
/// 外から失敗させられない（settings/mod.rs の `merge_legacy_trust_anchors` が確かめるのは古い形の欄だけ）。
#[test]
fn c2pa_failures_are_sig007() {
    let root = tempdir();
    let id = identity_in(&root, "あや", Role::Cosplayer);
    let p = write_jpeg(&root, "orig.jpg", 64, 48);
    let sig7 = |e: core_common::error::Event| (e.category, e.number) == (Category::SIG, 7);
    // 素材：原本が無い
    let missing = root.join("missing.jpg");
    let e = ManifestBuilder::build(&manifest_input(&missing, WorkId::from_bits(1), vec![]))
        .err()
        .unwrap();
    assert!(sig7(e));
    // 形式：JPEG と言って PNG のバイトを渡す
    let png = Encoder::encode(
        &photo_image(64, 48),
        Format::Png,
        &EncodeSettings::for_delivery(Format::Png),
        None,
    )
    .unwrap();
    let mut b = ManifestBuilder::build(&manifest_input(&p, WorkId::from_bits(1), vec![])).unwrap();
    let s = signer_for(&id, Some("cawg.creator"), None);
    let e = ManifestBuilder::sign_with_timestamp(&mut b, &s, Format::Jpeg, &png)
        .err()
        .unwrap();
    assert!(sig7(e));
    // 署名の鍵：鍵のバイトが壊れている
    let e = NrsdSigner::new(b"not a key", vec![], Some("cawg.creator"), None)
        .err()
        .unwrap();
    assert!(sig7(e));
}

/// 段1設計 決め35（CS14）：4つの形式（第3章 3.6.1・3.7）の原本と、16ビットの PNG・TIFF の原本を、SNS 用（JPEG）と
/// 受け渡し用（原本と同じ形式。8.5）で書き出す。書き出しの中の読み戻しの検証（段13：C2PA署名・透かし・XMP の権利・PDQ）が
/// 通り、出力に XMP と EXIF（TIFF はタグ 700・315）の権利が残り、受け渡し用は原本のビット数のまま。
#[test]
fn export_four_formats_and_sixteen_bit() {
    let root = tempdir();
    let id = identity_in(&root, "あや", Role::Cosplayer);
    let paths = id.paths.clone();
    let (env, _chain, _index, schema) = export_env(&id);
    let rgb16 = |w: u32, h: u32| -> Image {
        let mut img = photo_image(w, h);
        let core_image::Pixels::Rgb8(v) = &img.pixels else {
            unreachable!()
        };
        img.pixels = core_image::Pixels::Rgb16(v.iter().map(|&x| x as u16 * 257).collect());
        img
    };
    let originals: Vec<(&str, Format, Image)> = vec![
        ("a.jpg", Format::Jpeg, photo_image(800, 600)),
        ("b.png", Format::Png, photo_image(800, 600)),
        ("c.webp", Format::WebP, photo_image(800, 600)),
        ("d.tif", Format::Tiff, photo_image(800, 600)),
        ("e16.png", Format::Png, rgb16(800, 600)),
        ("f16.tif", Format::Tiff, rgb16(800, 600)),
    ];
    let photos_dir = root.join("photos");
    std::fs::create_dir_all(&photos_dir).unwrap();
    let mut files = Vec::new();
    for (name, format, img) in &originals {
        let bytes =
            Encoder::encode(img, *format, &EncodeSettings::for_delivery(*format), None).unwrap();
        let p = photos_dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        files.push(p);
    }
    let templates = core_work::Templates::new(paths.data_dir(), schema.clone());
    let sessions = core_work::Sessions::new(paths.data_dir(), schema.clone());
    let t = templates.create(Lang::Ja).unwrap();
    let presets = vec![
        core_work::ExportPreset::builtin()[0].clone(),
        core_work::ExportPreset::builtin()[6].clone(),
    ];
    let session = sessions
        .create("形式", &files, &t, presets, true, insert_ctx())
        .unwrap();
    let items = core_work::Exporting::export_plan(&session, &|_| false, &mut WorkId::random);
    assert_eq!(items.len(), 12);
    let planned = Naming::plan_names(
        &root.join("out"),
        &session,
        &items,
        "20261003",
        &OsNameSanitizer,
    )
    .unwrap();
    let queue = ExportQueue::new(&paths, schema.clone());
    let scope = core_rights::PermittedScope::parse("P2+A1").unwrap();
    let enclosure = test_enclosure();
    for (i, item) in items.iter().enumerate() {
        let photo = session
            .photos
            .iter()
            .find(|p| p.index == item.photo)
            .unwrap();
        let name = Path::new(&photo.path)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .to_string();
        let (_, format, img) = originals.iter().find(|(n, _, _)| *n == name).unwrap();
        let what = format!("{name} {:?}", item.preset);
        let enc = item.preset.is_delivery().then_some(&enclosure);
        let exported = Exporter::export_one(&env, &queue, &session, item, &planned[i], &scope, enc)
            .unwrap_or_else(|e| panic!("{what}: {:?} {:?}", e.stage, e.event));
        let out = &planned[i].final_path;
        let bytes = std::fs::read(out).unwrap();
        let (fields, _) = core_image::metadata::Metadata::read_rights_metadata(&bytes)
            .unwrap_or_else(|e| panic!("{what}: {e:?}"));
        assert_eq!(fields.dc_creator, vec!["あや"], "{what}");
        assert_eq!(fields.exif_artist, "あや", "{what}");
        let decoded = core_image::Decoder::decode(out).unwrap();
        if item.preset.is_delivery() {
            assert_eq!(exported.data.output.format, format.extension(), "{what}");
            assert_eq!(decoded.bit_depth(), img.bit_depth(), "{what}");
        } else {
            assert_eq!(exported.data.output.format, "jpg", "{what}");
            assert_eq!(decoded.bit_depth(), 8, "{what}");
        }
    }
}
