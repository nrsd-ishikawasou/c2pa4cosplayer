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
    let single = HashTree::build(&leaves[..1]);
    assert_eq!(
        root_from_reduced(&leaves[0], &single.reduced_for(0)).unwrap(),
        leaves[0]
    );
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

use std::io::{Read as _, Write as _};
use std::net::TcpListener;
use std::sync::Arc;

use core_common::algo::WhatwgNormalizer;
use core_common::clock::Clock;
use core_common::ids::WorkId;
use core_common::text::Lang;
use core_common::url::{HostPattern, PathKind, PathPattern, PlatformId, PlatformRule};
use core_identity::identity::IdentityStore;
use core_identity::keystore::Keystore;
use core_identity::validator::{Input, Role, Validator};
use core_image::encode::{EncodeSettings, Encoder};
use core_image::{Format, Image};
use core_net::http::Http;
use core_store::chain::{Chain, ClockSource};
use core_store::paths::Paths;
use core_store::schema::Schema;
use core_store::work_index::WorkIndex;
use der::asn1::{Any, GeneralizedTime, Int, OctetString, SetOfVec};
use p256::ecdsa::signature::Signer as _;
use spki::AlgorithmIdentifierOwned;

use crate::exporter::{ExportEnv, Exporter};
use crate::inspector::{ExistingSignature, Inspector};
use crate::manifest::{cawg_metadata, ActionSpec, ManifestBuilder, ManifestInput};
use crate::model::*;
use crate::naming::{shoot_ascii, unique_folder, NameSanitizer, Naming, OsNameSanitizer};
use crate::queue::ExportQueue;
use crate::rfc3161::*;
use crate::signer::{NrsdSigner, TsHook};
use crate::timestamps::{PendingTarget, Timestamps, TsaCredential};
use crate::works::{IssueKind, Query, Works};

fn tempdir() -> PathBuf {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let d = std::env::temp_dir().join(format!("c2pa4cosplayer-sign-{}-{t}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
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
        ClockSource::Own(Clock::open(&paths.state_dir())),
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
        iscc: "ISCC:TEST".into(),
        original_sha256: "0".repeat(64),
        original_px: (640, 480),
        scope_id: "P1".into(),
        scope_version: 1,
        enclosure_sha256: None,
        co_rights_holder: None,
        grantor: None,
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
        soft_binding_value: id.to_bits().to_be_bytes().to_vec(),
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
        tsa_roots_pem: Vec::new(),
    }
}

// ---- 偽の TSA

struct FakeTsa {
    root_pem: String,
    tsa_cert_der: Vec<u8>,
    root_cert_der: Vec<u8>,
    key: p256::ecdsa::SigningKey,
    url: String,
}

fn fake_tsa() -> FakeTsa {
    use rcgen::{
        BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer,
        KeyPair, KeyUsagePurpose, PKCS_ECDSA_P256_SHA256,
    };
    let root_key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap();
    let mut rp = CertificateParams::new(Vec::<String>::new()).unwrap();
    rp.distinguished_name
        .push(DnType::CommonName, "Test TSA Root");
    rp.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    rp.key_usages = vec![KeyUsagePurpose::KeyCertSign];
    let root_cert = rp.self_signed(&root_key).unwrap();
    let root_pem = root_cert.pem();
    let root_cert_der = root_cert.der().to_vec();
    let issuer = Issuer::new(rp, root_key);
    let tsa_key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap();
    let mut tp = CertificateParams::new(Vec::<String>::new()).unwrap();
    tp.distinguished_name.push(DnType::CommonName, "Test TSA");
    tp.is_ca = IsCa::ExplicitNoCa;
    tp.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    tp.extended_key_usages = vec![ExtendedKeyUsagePurpose::TimeStamping];
    tp.not_after = time::OffsetDateTime::now_utc() + time::Duration::days(365 * 2);
    tp.use_authority_key_identifier_extension = true;
    let tsa_cert = tp.signed_by(&tsa_key, &issuer).unwrap();
    let key = p256::ecdsa::SigningKey::from_slice(&tsa_key.serialize_der()[36..68]).unwrap_or_else(
        |_| {
            use p256::pkcs8::DecodePrivateKey;
            p256::ecdsa::SigningKey::from_pkcs8_der(&tsa_key.serialize_der()).unwrap()
        },
    );
    let tsa = FakeTsa {
        root_pem,
        tsa_cert_der: tsa_cert.der().to_vec(),
        root_cert_der,
        key,
        url: String::new(),
    };
    serve(tsa)
}

fn alg_oid(oid: der::asn1::ObjectIdentifier, null: bool) -> AlgorithmIdentifierOwned {
    AlgorithmIdentifierOwned {
        oid,
        parameters: if null { Some(Any::null()) } else { None },
    }
}

impl FakeTsa {
    fn respond(&self, req_der: &[u8]) -> Vec<u8> {
        use der::Encode;
        let req = TimeStampReq::from_der(req_der).unwrap();
        let tst = TstInfo {
            version: 1,
            policy: der::asn1::ObjectIdentifier::new_unwrap("1.2.3.4.1"),
            message_imprint: req.message_imprint.clone(),
            serial_number: Int::new(&[0x42]).unwrap(),
            gen_time: GeneralizedTime::from_unix_duration(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap(),
            )
            .unwrap(),
            accuracy: None,
            ordering: false,
            nonce: req.nonce.clone(),
            tsa: None,
            extensions: None,
        };
        let tst_der = tst.to_der().unwrap();
        let digest = sha2::Sha256::digest(&tst_der).to_vec();
        let attrs = SetOfVec::try_from(vec![
            Attribute {
                attr_type: der::asn1::ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.3"),
                attr_values: SetOfVec::try_from(vec![Any::encode_from(&OID_TST_INFO).unwrap()])
                    .unwrap(),
            },
            Attribute {
                attr_type: OID_MESSAGE_DIGEST,
                attr_values: SetOfVec::try_from(vec![Any::encode_from(
                    &OctetString::new(digest).unwrap(),
                )
                .unwrap()])
                .unwrap(),
            },
        ])
        .unwrap();
        let signed = attrs.to_der().unwrap();
        let sig: p256::ecdsa::Signature = self.key.sign(&signed);
        let tsa_cert = x509_cert::Certificate::from_der(&self.tsa_cert_der).unwrap();
        let sid = IssuerAndSerialNumber {
            issuer: tsa_cert.tbs_certificate().issuer().clone(),
            serial_number: tsa_cert.tbs_certificate().serial_number().clone(),
        };
        let si = SignerInfo {
            version: 1,
            sid: Any::encode_from(&sid).unwrap(),
            digest_algorithm: alg_oid(OID_SHA256, false),
            signed_attrs: Some(attrs),
            signature_algorithm: alg_oid(OID_ECDSA_SHA256, false),
            signature: OctetString::new(sig.to_der().as_bytes().to_vec()).unwrap(),
            unsigned_attrs: None,
        };
        let sd = SignedData {
            version: 3,
            digest_algorithms: SetOfVec::try_from(vec![alg_oid(OID_SHA256, false)]).unwrap(),
            encap_content_info: EncapsulatedContentInfo {
                e_content_type: OID_TST_INFO,
                e_content: Some(OctetString::new(tst_der).unwrap()),
            },
            certificates: Some(
                SetOfVec::try_from(vec![
                    Any::from_der(&self.tsa_cert_der).unwrap(),
                    Any::from_der(&self.root_cert_der).unwrap(),
                ])
                .unwrap(),
            ),
            crls: None,
            signer_infos: SetOfVec::try_from(vec![si]).unwrap(),
        };
        let resp = TimeStampResp {
            status: PkiStatusInfo {
                status: 0,
                status_string: None,
                fail_info: None,
            },
            time_stamp_token: Some(ContentInfo {
                content_type: OID_SIGNED_DATA,
                content: Any::encode_from(&sd).unwrap(),
            }),
        };
        resp.to_der().unwrap()
    }

    fn credential(&self, order: u32) -> TsaCredential {
        TsaCredential {
            id: format!("test{order}"),
            url: self.url.clone(),
            roots: vec![self.root_pem.clone()],
            order,
            auth: None,
        }
    }
}

use sha2::Digest as _;

/// 手元の HTTP（POST の本文を読んで応答を返す）。
fn serve(tsa: FakeTsa) -> FakeTsa {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let shared = Arc::new(FakeTsa {
        url: format!("http://{addr}/tsr"),
        ..tsa
    });
    let s2 = shared.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut st) = stream else { break };
            let s2 = s2.clone();
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                loop {
                    let n = st.read(&mut tmp).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buf[..i]).to_string();
                        let len: usize = head
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|v| v.trim().parse().unwrap_or(0))
                            })
                            .unwrap_or(0);
                        if buf.len() >= i + 4 + len {
                            let body = s2.respond(&buf[i + 4..i + 4 + len]);
                            let _ = st.write_all(
                                format!("HTTP/1.1 200 OK\r\nContent-Type: application/timestamp-reply\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes(),
                            );
                            let _ = st.write_all(&body);
                            break;
                        }
                    }
                }
            });
        }
    });
    FakeTsa {
        root_pem: shared.root_pem.clone(),
        tsa_cert_der: shared.tsa_cert_der.clone(),
        root_cert_der: shared.root_cert_der.clone(),
        key: shared.key.clone(),
        url: shared.url.clone(),
    }
}

// ---- c2pa の署名と読み

#[test]
fn sign_and_read_manifest_roundtrip() {
    let root = tempdir();
    let id = identity_in(&root, "あや", Role::Cosplayer);
    let photo = write_jpeg(&root, "orig.jpg", 640, 480);
    let wid = WorkId::from_bits(0x1604F408204C92C5);
    let input = manifest_input(
        &photo,
        wid,
        vec![
            ActionSpec::Resized,
            ActionSpec::VisibleSignature,
            ActionSpec::Watermarked,
            ActionSpec::EditedMetadata,
            ActionSpec::Transcoded,
        ],
    );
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
    assert_ne!(reader.validation_state(), c2pa::ValidationState::Invalid);
    let m = reader.active_manifest().unwrap();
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
    let actions: c2pa::assertions::Actions = m.find_assertion("c2pa.actions.v2").unwrap();
    let names: Vec<&str> = actions.actions.iter().map(|a| a.action()).collect();
    assert!(names.contains(&"c2pa.opened"), "{names:?}");
    assert!(
        names.contains(&"c2pa.watermarked.bound") && names.contains(&"c2pa.resized.proportional"),
        "{names:?}"
    );
    assert_eq!(actions.all_actions_included, Some(true));
    assert_eq!(m.ingredients().len(), 1);
    assert_eq!(m.title(), Some("aki-001-X.jpg"));
    // 署名者：期待される告知コードが自分の告知コード。
    let cur = id.store.current().unwrap();
    let insp = Inspector::inspect(&out_path, Some(&id.store), None, &[], Some("あや")).unwrap();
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
            .any(|(c, _)| c == "signingCredential.untrusted"),
        "{:?}",
        insp.validation_codes
    );
    assert!(insp.has_identity_assertion);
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
    let root_b = crate::sha256_hex(&b.store.current().unwrap().root_cert);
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

// ---- 時刻証明

#[test]
fn fake_tsa_timestamp_and_sigtst2() {
    let tsa = fake_tsa();
    let http = Http::new("0.1.0-test").unwrap();
    let set = vec![tsa.credential(1)];
    let resps = Timestamps::timestamp(&http, b"hello", &set).unwrap();
    assert_eq!(resps.len(), 1);
    assert_eq!(resps[0].tsa_id, "test1");
    assert_eq!(resps[0].info.policy, "1.2.3.4.1");
    assert!((resps[0].info.gen_time - crate::now()).abs() < time::Duration::minutes(5));
    Timestamps::verify_tsr(
        &resps[0].response_der,
        b"hello",
        std::slice::from_ref(&tsa.root_pem),
    )
    .unwrap();
    assert!(Timestamps::verify_tsr(
        &resps[0].response_der,
        b"other",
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
    };
    let e = Timestamps::timestamp(&http, b"hello", std::slice::from_ref(&dead))
        .err()
        .unwrap();
    assert_eq!((e.category, e.number), (Category::TSA, 1));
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
    let report = Timestamps::attach_pending_timestamps(&http, &targets, &set, |_, r| {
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
        schema,
        ClockSource::Own(Clock::open(&id.paths.state_dir())),
    ));
    let works = Works::new(
        chain,
        Arc::new(WorkIndex::open(id.paths.clone())),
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
    let ts = Timestamps::new(id.paths.clone());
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
    let q = ExportQueue::new(&paths);
    let sid = uuid::Uuid::now_v7();
    q.push(sid, core_work::PresetId::X).unwrap();
    q.push(sid, core_work::PresetId::X).unwrap();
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
    let h = core_hash::sha256::sha256_file(original)
        .map(|h| core_hash::sha256::hex(&h))
        .unwrap_or_else(|_| "0".repeat(64));
    WorkData {
        schema: SCHEMA_WORK.into(),
        id: WorkIdRecord::of(id),
        stream: Stream::Sns,
        original: Original {
            sha256: h,
            format: "jpg".into(),
            width: 640,
            height: 480,
            pdq: None,
            path: original.to_string_lossy().to_string(),
            versions: vec![],
            date_time_original: None,
        },
        output: Output {
            sha256: "1".repeat(64),
            format: "jpg".into(),
            width: 640,
            height: 480,
            pdq: "0".repeat(64),
            iscc: "ISCC:X".into(),
            file_name: "a.jpg".into(),
            original_name: "orig.jpg".into(),
            name_fix: None,
            locations: vec![],
        },
        manifest: String::new(),
        rights: Rights {
            scope_id: "P1".into(),
            scope_version: 1,
            enclosure_hashes: None,
            ref_version: 1,
            text_file_hashes: vec![],
        },
        co_rights: None,
        grantor: None,
        signer: SignerRecord {
            cert_serial: "01".into(),
            root_sha256: "2".repeat(64),
        },
        tsa: TsaRecord {
            state: TsaState::Pending,
            responses: vec![],
        },
        app: AppInfo {
            app_version: "0.1.0".into(),
            c2pa_version: crate::C2PA_VERSION.into(),
            watermark_variant: "Q".into(),
            watermark_model_version: "x".into(),
            color_engine: "moxcms".into(),
            pdq_threshold: 31,
        },
        created_at: "2026-10-03T00:00:00Z".into(),
        duplicate_of: None,
        ingredients: vec![],
        shoot: Some("秋".into()),
        batch_id: batch.into(),
    }
}

#[test]
fn works_rows_fold_and_originals() {
    let root = tempdir();
    let id = identity_in(&root, "あや", Role::Cosplayer);
    let schema = Arc::new(Schema::new());
    let chain = Arc::new(Chain::with_clock(
        id.paths.clone(),
        id.store.signer(),
        schema,
        ClockSource::Own(Clock::open(&id.paths.state_dir())),
    ));
    let index = Arc::new(WorkIndex::open(id.paths.clone()));
    let works = Works::new(chain, index.clone(), id.paths.data_dir());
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
    assert_eq!(
        works
            .works(&Query {
                shoot: Some("秋".into()),
                ..Default::default()
            })
            .len(),
        1
    );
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
    assert!(works.verify_originals().is_empty());
    let moved = root.join("moved.jpg");
    std::fs::rename(&photo, &moved).unwrap();
    let issues = works.verify_originals();
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].kind, IssueKind::Missing);
    let sha = core_hash::sha256::hex(&core_hash::sha256::sha256_file(&moved).unwrap());
    assert_eq!(
        Works::find_original(&sha, std::slice::from_ref(&root)),
        Some(moved.clone())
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

#[test]
fn export_one_end_to_end_sns_and_delivery() {
    let root = tempdir();
    let id = identity_in(&root, "あや", Role::Cosplayer);
    let paths = id.paths.clone();
    let schema = Arc::new(Schema::new());
    let chain = Arc::new(Chain::with_clock(
        paths.clone(),
        id.store.signer(),
        schema.clone(),
        ClockSource::Own(Clock::open(&paths.state_dir())),
    ));
    let index = Arc::new(WorkIndex::open(paths.clone()));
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
        lang: Lang::Ja,
        rights_fields: None,
        known_roots: vec![],
        assets_dir: paths.data_dir().join("assets"),
    };
    // 作業（core-work）。同じ写真の写しを1枚足して duplicate_of を見る。
    let photos_dir = root.join("photos");
    std::fs::create_dir_all(&photos_dir).unwrap();
    let p1 = write_jpeg(&photos_dir, "IMG_0001.jpg", 800, 600);
    let p2 = photos_dir.join("IMG_0002.jpg");
    std::fs::copy(&p1, &p2).unwrap();
    let templates = core_work::Templates::new(paths.data_dir(), schema.clone());
    let sessions = core_work::Sessions::new(paths.data_dir(), schema.clone());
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
    let presets = vec![
        core_work::ExportPreset::builtin()[0].clone(),
        core_work::ExportPreset::builtin()[6].clone(),
    ];
    let mut session = sessions
        .create("作業", &[p1.clone(), p2.clone()], &t, presets, true, ctx)
        .unwrap();
    let items = core_work::Exporting::export_plan(&session, &|_| false);
    assert_eq!(items.len(), 4);
    let out_root = root.join("out");
    let planned =
        Naming::plan_names(&out_root, &session, &items, "20261003", &OsNameSanitizer).unwrap();
    let queue = ExportQueue::new(&paths);
    let scope = core_rights::PermittedScope::parse("P2+A1").unwrap();
    let enclosure = core_rights::Enclosure {
        files: vec![core_rights::EnclosureFile {
            name: "00_RIGHTS_README.txt".into(),
            bytes: b"readme".to_vec(),
        }],
        hashes: vec![(
            "00_RIGHTS_README.txt".into(),
            core_hash::sha256::sha256_bytes(b"readme"),
        )],
        text_file_hashes: vec![],
        ref_version: 1,
        scope_version: 3,
    };
    let mut results = Vec::new();
    for (i, item) in items.iter().enumerate() {
        let enc = if item.preset.is_delivery() {
            Some(&enclosure)
        } else {
            None
        };
        let data = Exporter::export_one(&env, &queue, &mut session, item, &planned[i], &scope, enc)
            .unwrap_or_else(|e| panic!("{:?} {:?}", e.stage, e.event));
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
    let rights: NrsdRights = serde_json::from_value(serde_json::json!({}))
        .unwrap_or_else(|_| nrsd_rights(WorkId::from_bits(0)));
    let _ = rights;
    let reader = c2pa::Reader::from_context(crate::manifest::context().unwrap())
        .with_file(x_path)
        .unwrap();
    let m = reader.active_manifest().unwrap();
    let r: NrsdRights = m.find_assertion("jp.nrsd.rights").unwrap();
    assert_eq!(r.scope_id, "P2+A1");
    assert!(r.watermark);
    let actions: c2pa::assertions::Actions = m.find_assertion("c2pa.actions.v2").unwrap();
    let names: Vec<&str> = actions.actions.iter().map(|a| a.action()).collect();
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
    let (fields, _) = core_image::metadata::Metadata::read_rights_metadata(&bytes).unwrap();
    assert_eq!(fields.dc_creator, vec!["あや"]);
    assert_eq!(fields.exif_artist, "あや");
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
    let mut s2 = sessions
        .create(
            "作業2",
            &[foreign],
            &t,
            vec![core_work::ExportPreset::builtin()[0].clone()],
            true,
            session.inserts.clone(),
        )
        .unwrap();
    let items2 = core_work::Exporting::export_plan(&s2, &|_| false);
    let planned2 =
        Naming::plan_names(&out_root, &s2, &items2, "20261003", &OsNameSanitizer).unwrap();
    let e = Exporter::export_one(
        &env,
        &queue,
        &mut s2,
        &items2[0],
        &planned2[0],
        &scope,
        None,
    )
    .err()
    .unwrap();
    assert_eq!((e.event.category, e.event.number), (Category::SIG, 4));
}
