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
