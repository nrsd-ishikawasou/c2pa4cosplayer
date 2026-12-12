// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 試験の足場（偽の TSA）。core-sign の試験と、上のブロックの試験（feature `test-support`）が使う。

use std::io::{Read as _, Write as _};
use std::net::TcpListener;
use std::sync::Arc;

use der::asn1::{Any, GeneralizedTime, Int, OctetString, SetOfVec};
use der::Decode as _;
use p256::ecdsa::signature::Signer as _;
use sha2::Digest as _;
use spki::AlgorithmIdentifierOwned;

use crate::rfc3161::*;
use crate::timestamps::TsaCredential;

// ---- 偽の TSA

pub struct FakeTsa {
    pub root_pem: String,
    pub tsa_cert_der: Vec<u8>,
    pub root_cert_der: Vec<u8>,
    pub key: p256::ecdsa::SigningKey,
    pub url: String,
}

pub fn fake_tsa() -> FakeTsa {
    use rcgen::{
        BasicConstraints, CertificateParams, CustomExtension, DnType, IsCa, Issuer, KeyPair,
        KeyUsagePurpose, PKCS_ECDSA_P256_SHA256,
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
    // 拡張の鍵の使い方は timeStamping だけで critical（RFC 3161 2.3。本番の TSA と同じ形。OpenSSL の `ts -verify` はこれを
    // 求める）。rcgen の `extended_key_usages` は常に non-critical で書くので、独自の拡張で書く（core-case の決め51）。
    let mut eku = CustomExtension::from_oid_content(
        &[2, 5, 29, 37],
        vec![
            0x30, 0x0a, 0x06, 0x08, 0x2b, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x08,
        ],
    );
    eku.set_criticality(true);
    tp.custom_extensions = vec![eku];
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
    pub fn respond(&self, req_der: &[u8]) -> Vec<u8> {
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
            // signingCertificateV2（RFC 5816・RFC 5035。本番の TSA は必ず入れ、OpenSSL の `ts -verify` はこれを確かめる）：
            // SEQUENCE { SEQUENCE OF { ESSCertIDv2 { certHash（TSA の証明書の SHA-256。hashAlgorithm は既定の SHA-256） } } }
            Attribute {
                attr_type: der::asn1::ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.16.2.47"),
                attr_values: SetOfVec::try_from(vec![Any::from_der(&{
                    let mut v = vec![0x30, 0x26, 0x30, 0x24, 0x30, 0x22, 0x04, 0x20];
                    v.extend_from_slice(&sha2::Sha256::digest(&self.tsa_cert_der));
                    v
                })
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

    pub fn credential(&self, order: u32) -> TsaCredential {
        TsaCredential {
            id: format!("test{order}"),
            url: self.url.clone(),
            roots: vec![self.root_pem.clone()],
            order,
            auth: None,
            retired: false,
        }
    }
}

/// 手元の HTTP（POST の本文を読んで応答を返す）。
pub fn serve(tsa: FakeTsa) -> FakeTsa {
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

/// 作品データの見本（SNS 用。原本の SHA-256 は `original` のファイルから、読めなければ0の並び）。core-sign の試験と、
/// 上のブロックの試験（作品の要約から原本を選ぶ core-backup 等）が使う。
pub fn sample_work(
    id: core_common::ids::WorkId,
    original: &std::path::Path,
    batch: &str,
) -> crate::model::WorkData {
    use crate::model::*;
    let h = core_common::hash::sha256_file(original)
        .map(|h| core_common::hash::hex(&h))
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
            pdq_quality: None,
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
            pdq_quality: Some(100),
            iscc: Some("ISCC:X".into()),
            iscc_content: Some("ISCC:X".into()),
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
