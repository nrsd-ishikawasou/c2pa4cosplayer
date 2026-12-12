// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 自前の RFC 3161（第3章 4。段1設計 2）。der 0.8 の形で `TimeStampReq` を作り、`TimeStampResp` を確かめる。
//! CMS の SignedData も自前（cms crate は der 0.7 のため）。

use core_common::error::Event;
use der::asn1::{Any, BitString, GeneralizedTime, Int, ObjectIdentifier, OctetString, SetOfVec};
use der::oid::AssociatedOid;
use der::{Decode, DecodePem, Encode, Sequence, Tag, Tagged, ValueOrd};
use sha2::{Digest, Sha256, Sha384, Sha512};
use spki::AlgorithmIdentifierOwned;
use x509_cert::ext::pkix::ExtendedKeyUsage;
use x509_cert::ext::Extension;
use x509_cert::Certificate;

use crate::tsa;

pub const OID_SHA256: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.1");
pub const OID_SHA384: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.2");
pub const OID_SHA512: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.3");
pub const OID_SIGNED_DATA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.2");
pub const OID_TST_INFO: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.16.1.4");
pub const OID_MESSAGE_DIGEST: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.4");
pub const OID_RSA_ENCRYPTION: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.1");
pub const OID_SHA256_RSA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.11");
pub const OID_SHA384_RSA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.12");
pub const OID_SHA512_RSA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.13");
pub const OID_ECDSA_SHA256: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.10045.4.3.2");
pub const OID_ECDSA_SHA384: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.10045.4.3.3");
pub const OID_ECDSA_SHA512: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.10045.4.3.4");
pub const OID_P256: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.10045.3.1.7");
pub const OID_P384: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.3.132.0.34");
pub const OID_P521: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.3.132.0.35");
pub const OID_EC_PUBLIC_KEY: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.10045.2.1");
pub const OID_KP_TIME_STAMPING: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("1.3.6.1.5.5.7.3.8");

// ---- RFC 3161 の形

#[derive(Clone, Debug, PartialEq, Eq, Sequence)]
pub struct MessageImprint {
    pub hash_algorithm: AlgorithmIdentifierOwned,
    pub hashed_message: OctetString,
}

#[derive(Clone, Debug, PartialEq, Eq, Sequence)]
pub struct TimeStampReq {
    pub version: u8,
    pub message_imprint: MessageImprint,
    #[asn1(optional = "true")]
    pub req_policy: Option<ObjectIdentifier>,
    #[asn1(optional = "true")]
    pub nonce: Option<Int>,
    #[asn1(default = "default_false")]
    pub cert_req: bool,
    #[asn1(context_specific = "0", tag_mode = "IMPLICIT", optional = "true")]
    pub extensions: Option<Vec<Extension>>,
}

fn default_false() -> bool {
    false
}

#[derive(Clone, Debug, PartialEq, Eq, Sequence)]
pub struct PkiStatusInfo {
    pub status: u32,
    #[asn1(optional = "true")]
    pub status_string: Option<Any>,
    #[asn1(optional = "true")]
    pub fail_info: Option<BitString>,
}

#[derive(Clone, Debug, PartialEq, Eq, Sequence)]
pub struct ContentInfo {
    pub content_type: ObjectIdentifier,
    #[asn1(context_specific = "0", tag_mode = "EXPLICIT")]
    pub content: Any,
}

#[derive(Clone, Debug, PartialEq, Eq, Sequence)]
pub struct TimeStampResp {
    pub status: PkiStatusInfo,
    #[asn1(optional = "true")]
    pub time_stamp_token: Option<ContentInfo>,
}

#[derive(Clone, Debug, PartialEq, Eq, Sequence)]
pub struct EncapsulatedContentInfo {
    pub e_content_type: ObjectIdentifier,
    #[asn1(context_specific = "0", tag_mode = "EXPLICIT", optional = "true")]
    pub e_content: Option<OctetString>,
}

#[derive(Clone, Debug, PartialEq, Eq, Sequence, ValueOrd)]
pub struct Attribute {
    pub attr_type: ObjectIdentifier,
    pub attr_values: SetOfVec<Any>,
}

#[derive(Clone, Debug, PartialEq, Eq, Sequence, ValueOrd)]
pub struct IssuerAndSerialNumber {
    pub issuer: x509_cert::name::Name,
    pub serial_number: x509_cert::serial_number::SerialNumber,
}

/// `sid`：IssuerAndSerialNumber（SEQUENCE）か `[0] SubjectKeyIdentifier`。両方を Any で受けて後で読む。
#[derive(Clone, Debug, PartialEq, Eq, Sequence, ValueOrd)]
pub struct SignerInfo {
    pub version: u8,
    pub sid: Any,
    pub digest_algorithm: AlgorithmIdentifierOwned,
    #[asn1(context_specific = "0", tag_mode = "IMPLICIT", optional = "true")]
    pub signed_attrs: Option<SetOfVec<Attribute>>,
    pub signature_algorithm: AlgorithmIdentifierOwned,
    pub signature: OctetString,
    #[asn1(context_specific = "1", tag_mode = "IMPLICIT", optional = "true")]
    pub unsigned_attrs: Option<SetOfVec<Attribute>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Sequence)]
pub struct SignedData {
    pub version: u8,
    pub digest_algorithms: SetOfVec<AlgorithmIdentifierOwned>,
    pub encap_content_info: EncapsulatedContentInfo,
    #[asn1(context_specific = "0", tag_mode = "IMPLICIT", optional = "true")]
    pub certificates: Option<SetOfVec<Any>>,
    #[asn1(context_specific = "1", tag_mode = "IMPLICIT", optional = "true")]
    pub crls: Option<SetOfVec<Any>>,
    pub signer_infos: SetOfVec<SignerInfo>,
}

#[derive(Clone, Debug, PartialEq, Eq, Sequence)]
pub struct Accuracy {
    #[asn1(optional = "true")]
    pub seconds: Option<u32>,
    #[asn1(context_specific = "0", tag_mode = "IMPLICIT", optional = "true")]
    pub millis: Option<u16>,
    #[asn1(context_specific = "1", tag_mode = "IMPLICIT", optional = "true")]
    pub micros: Option<u16>,
}

#[derive(Clone, Debug, PartialEq, Eq, Sequence)]
pub struct TstInfo {
    pub version: u8,
    pub policy: ObjectIdentifier,
    pub message_imprint: MessageImprint,
    pub serial_number: Int,
    pub gen_time: GeneralizedTime,
    #[asn1(optional = "true")]
    pub accuracy: Option<Accuracy>,
    #[asn1(default = "default_false")]
    pub ordering: bool,
    #[asn1(optional = "true")]
    pub nonce: Option<Int>,
    #[asn1(context_specific = "0", tag_mode = "EXPLICIT", optional = "true")]
    pub tsa: Option<Any>,
    #[asn1(context_specific = "1", tag_mode = "IMPLICIT", optional = "true")]
    pub extensions: Option<Vec<Extension>>,
}

/// 確かめに通った応答の中身。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TsInfo {
    pub gen_time: time::OffsetDateTime,
    /// TSTInfo の accuracy（RFC 3161 2.4.2）。時計のずれの学びに渡す（段1設計 決め25）。
    pub accuracy: Option<time::Duration>,
    pub serial_hex: String,
    pub policy: String,
    pub hash_alg: String,
    /// TSA の署名者の証明書（DER）。
    pub tsa_cert: Vec<u8>,
    pub tsa_cert_not_after: time::OffsetDateTime,
    /// `TimeStampToken`（ContentInfo）の DER。`sigTst2` と ERS に入れる物。
    pub token_der: Vec<u8>,
    /// 照合に通った信頼の起点の証明書（DER）の SHA-256（16進。第3章 4）。
    pub root_sha256: String,
}

pub struct Rfc3161;

fn alg(oid: ObjectIdentifier) -> AlgorithmIdentifierOwned {
    AlgorithmIdentifierOwned {
        oid,
        parameters: Some(Any::null()),
    }
}

/// 刻印の元（段1設計 決め61）：ハッシュする前のバイト列（刻印はその SHA-256）か、SHA-256 の値そのもの（RFC 4998 の
/// ハッシュの木の根。4.2 の5・4.3 の4 は根を hashedMessage にすることを求める）。
#[derive(Clone, Copy, Debug)]
pub enum Imprint<'a> {
    Message(&'a [u8]),
    Digest(&'a [u8]),
}

impl Imprint<'_> {
    /// 要求に入れる SHA-256 の刻印。値そのものは32バイトでなければ TSA-002。
    fn sha256(&self) -> Result<Vec<u8>, Event> {
        match self {
            Imprint::Message(m) => Ok(Sha256::digest(m).to_vec()),
            Imprint::Digest(d) if d.len() == 32 => Ok(d.to_vec()),
            Imprint::Digest(_) => Err(tsa(2)),
        }
    }
}

impl Rfc3161 {
    /// 要求（SHA-256、nonce、certReq 真、policy なし）。`nonce` は8バイトの乱数。刻印は `message` の SHA-256。
    pub fn request(message: &[u8], nonce: &[u8; 8]) -> Result<Vec<u8>, Event> {
        Self::request_imprint(Imprint::Message(message), nonce)
    }

    /// `request` の本体（刻印の元を `Imprint` で渡す）。
    pub fn request_imprint(imprint: Imprint<'_>, nonce: &[u8; 8]) -> Result<Vec<u8>, Event> {
        let digest = imprint.sha256()?;
        let req = TimeStampReq {
            version: 1,
            message_imprint: MessageImprint {
                hash_algorithm: alg(OID_SHA256),
                hashed_message: OctetString::new(digest).map_err(|_| tsa(2))?,
            },
            req_policy: None,
            nonce: Some(Int::new(&positive(nonce)).map_err(|_| tsa(2))?),
            cert_req: true,
            extensions: None,
        };
        req.to_der().map_err(|_| tsa(2))
    }

    pub fn random_nonce() -> [u8; 8] {
        let mut n = [0u8; 8];
        getrandom::fill(&mut n).expect("OS の乱数");
        n
    }

    /// 応答を確かめる（段1設計 2）。`roots` は `tsa.json` の `roots`（PEM）。通らなければ TSA-002。
    pub fn verify(
        response_der: &[u8],
        message: &[u8],
        nonce: Option<&[u8; 8]>,
        roots_pem: &[String],
    ) -> Result<TsInfo, Event> {
        Self::verify_imprint(response_der, Imprint::Message(message), nonce, roots_pem)
    }

    /// `verify` の本体（刻印の元を `Imprint` で渡す）。
    pub fn verify_imprint(
        response_der: &[u8],
        imprint: Imprint<'_>,
        nonce: Option<&[u8; 8]>,
        roots_pem: &[String],
    ) -> Result<TsInfo, Event> {
        let resp = TimeStampResp::from_der(response_der).map_err(|_| tsa(2))?;
        if resp.status.status > 1 {
            return Err(tsa(2));
        }
        let token = resp.time_stamp_token.ok_or_else(|| tsa(2))?;
        Self::verify_token_imprint(&token, imprint, nonce, roots_pem)
    }

    /// `TimeStampToken`（ContentInfo）の確かめ。刻印は `message` のハッシュ（刻印の算法で）と比べる。
    pub fn verify_token(
        token: &ContentInfo,
        message: &[u8],
        nonce: Option<&[u8; 8]>,
        roots_pem: &[String],
    ) -> Result<TsInfo, Event> {
        Self::verify_token_imprint(token, Imprint::Message(message), nonce, roots_pem)
    }

    /// `verify_token` の本体。`Imprint::Digest` は刻印の算法が SHA-256 で、hashedMessage がその値そのものであること
    /// （ERS の根。段1設計 決め61）。
    pub fn verify_token_imprint(
        token: &ContentInfo,
        imprint: Imprint<'_>,
        nonce: Option<&[u8; 8]>,
        roots_pem: &[String],
    ) -> Result<TsInfo, Event> {
        if token.content_type != OID_SIGNED_DATA {
            return Err(tsa(2));
        }
        let sd = SignedData::from_der(&token.content.to_der().map_err(|_| tsa(2))?)
            .map_err(|_| tsa(2))?;
        if sd.encap_content_info.e_content_type != OID_TST_INFO {
            return Err(tsa(2));
        }
        let e_content = sd
            .encap_content_info
            .e_content
            .as_ref()
            .ok_or_else(|| tsa(2))?;
        let tst = TstInfo::from_der(e_content.as_bytes()).map_err(|_| tsa(2))?;
        // messageImprint と nonce。
        let hash_oid = tst.message_imprint.hash_algorithm.oid;
        let expect = match imprint {
            Imprint::Message(m) => hash_with(hash_oid, m)?,
            Imprint::Digest(d) => {
                if hash_oid != OID_SHA256 {
                    return Err(tsa(2));
                }
                d.to_vec()
            }
        };
        if tst.message_imprint.hashed_message.as_bytes() != expect.as_slice() {
            return Err(tsa(2));
        }
        if let Some(n) = nonce {
            let got = tst.nonce.as_ref().ok_or_else(|| tsa(2))?;
            if strip_leading_zero(got.as_bytes()) != strip_leading_zero(&positive(n)) {
                return Err(tsa(2));
            }
        }
        // 署名者の証明書。
        let certs: Vec<Certificate> = sd
            .certificates
            .as_ref()
            .map(|set| {
                set.iter()
                    .filter_map(|a| Certificate::from_der(&a.to_der().ok()?).ok())
                    .collect()
            })
            .unwrap_or_default();
        let si = sd.signer_infos.iter().next().ok_or_else(|| tsa(2))?;
        let signer_cert = find_signer_cert(&certs, &si.sid).ok_or_else(|| tsa(2))?;
        // signedAttrs の messageDigest。
        let attrs = si.signed_attrs.as_ref().ok_or_else(|| tsa(2))?;
        let md = attrs
            .iter()
            .find(|a| a.attr_type == OID_MESSAGE_DIGEST)
            .and_then(|a| a.attr_values.iter().next())
            .and_then(|v| OctetString::from_der(&v.to_der().ok()?).ok())
            .ok_or_else(|| tsa(2))?;
        let content_hash = hash_with(si.digest_algorithm.oid, e_content.as_bytes())?;
        if md.as_bytes() != content_hash.as_slice() {
            return Err(tsa(2));
        }
        // 署名（signedAttrs の DER の SET への署名）。
        let signed = attrs.to_der().map_err(|_| tsa(2))?;
        verify_signature(
            signer_cert,
            si.signature_algorithm.oid,
            &signed,
            si.signature.as_bytes(),
        )?;
        // EKU と連なり。
        if !has_timestamping_eku(signer_cert) {
            return Err(tsa(2));
        }
        let roots: Vec<Certificate> = roots_pem
            .iter()
            .filter_map(|p| Certificate::from_pem(p.as_bytes()).ok())
            .collect();
        let root = verify_chain(signer_cert, &certs, &roots)?;
        let root_sha256 = crate::sha256_hex(&root.to_der().map_err(|_| tsa(2))?);
        let not_after = x509_time(&signer_cert.tbs_certificate().validity().not_after)?;
        // RFC 3161 2.4.2：欠けた欄は0。accuracy が無ければ無し（core-common の `TsaTime.accuracy`）
        let accuracy = tst.accuracy.as_ref().map(|a| {
            time::Duration::seconds(i64::from(a.seconds.unwrap_or(0)))
                + time::Duration::milliseconds(i64::from(a.millis.unwrap_or(0)))
                + time::Duration::microseconds(i64::from(a.micros.unwrap_or(0)))
        });
        Ok(TsInfo {
            gen_time: gt(&tst.gen_time)?,
            accuracy,
            serial_hex: core_common::hash::hex(tst.serial_number.as_bytes()),
            policy: tst.policy.to_string(),
            hash_alg: hash_oid.to_string(),
            tsa_cert: signer_cert.to_der().map_err(|_| tsa(2))?,
            tsa_cert_not_after: not_after,
            token_der: token.to_der().map_err(|_| tsa(2))?,
            root_sha256,
        })
    }

    /// `TimeStampResp` から `TimeStampToken` の DER を取り出す（sigTst2 と同じ）。
    pub fn token_of(response_der: &[u8]) -> Result<Vec<u8>, Event> {
        let resp = TimeStampResp::from_der(response_der).map_err(|_| tsa(2))?;
        resp.time_stamp_token
            .ok_or_else(|| tsa(2))?
            .to_der()
            .map_err(|_| tsa(2))
    }

    /// 応答の `genTime` だけ（確かめ無し。表示用）。
    pub fn gen_time_of(response_der: &[u8]) -> Option<time::OffsetDateTime> {
        let resp = TimeStampResp::from_der(response_der).ok()?;
        let token = resp.time_stamp_token?;
        let sd = SignedData::from_der(&token.content.to_der().ok()?).ok()?;
        let tst = TstInfo::from_der(sd.encap_content_info.e_content?.as_bytes()).ok()?;
        gt(&tst.gen_time).ok()
    }
}

/// 正の数の DER の INTEGER の中身（X.690 8.3.2：先頭の 0x00 は次のバイトの上位ビットが立つ時だけ）。
fn positive(n: &[u8; 8]) -> Vec<u8> {
    let mut v = strip_leading_zero(n).to_vec();
    if v[0] & 0x80 != 0 {
        v.insert(0, 0);
    }
    v
}

fn strip_leading_zero(b: &[u8]) -> &[u8] {
    let mut s = b;
    while s.len() > 1 && s[0] == 0 {
        s = &s[1..];
    }
    s
}

pub(crate) fn hash_with(oid: ObjectIdentifier, data: &[u8]) -> Result<Vec<u8>, Event> {
    Ok(match oid {
        OID_SHA256 => Sha256::digest(data).to_vec(),
        OID_SHA384 => Sha384::digest(data).to_vec(),
        OID_SHA512 => Sha512::digest(data).to_vec(),
        _ => return Err(tsa(2)),
    })
}

fn find_signer_cert<'a>(certs: &'a [Certificate], sid: &Any) -> Option<&'a Certificate> {
    if let Ok(ias) = IssuerAndSerialNumber::from_der(&sid.to_der().ok()?) {
        return certs.iter().find(|c| {
            c.tbs_certificate().issuer() == &ias.issuer
                && c.tbs_certificate().serial_number() == &ias.serial_number
        });
    }
    // [0] IMPLICIT SubjectKeyIdentifier（中身は OCTET STRING の値そのもの）
    if !matches!(sid.tag(), Tag::ContextSpecific { number, .. } if number.value() == 0) {
        return None;
    }
    let ski = sid.value().to_vec();
    certs.iter().find(|c| {
        c.tbs_certificate()
            .extensions()
            .map(|exts| {
                exts.iter().any(|e| {
                    e.extn_id == x509_cert::ext::pkix::SubjectKeyIdentifier::OID
                        && OctetString::from_der(e.extn_value.as_bytes())
                            .map(|v| v.as_bytes() == ski.as_slice())
                            .unwrap_or(false)
                })
            })
            .unwrap_or(false)
    })
}

fn has_timestamping_eku(cert: &Certificate) -> bool {
    cert.tbs_certificate()
        .extensions()
        .map(|exts| {
            exts.iter().any(|e| {
                e.extn_id == ExtendedKeyUsage::OID
                    && ExtendedKeyUsage::from_der(e.extn_value.as_bytes())
                        .map(|eku| eku.0.contains(&OID_KP_TIME_STAMPING))
                        .unwrap_or(false)
            })
        })
        .unwrap_or(false)
}

/// `child` の署名を `issuer` の鍵で確かめる（RSA PKCS#1 v1.5 と ECDSA P-256）。
pub fn verify_cert_signature(child: &Certificate, issuer: &Certificate) -> Result<(), Event> {
    let tbs = child.tbs_certificate().to_der().map_err(|_| tsa(2))?;
    let sig = child.signature().raw_bytes();
    verify_signature(issuer, child.signature_algorithm().oid, &tbs, sig)
}

fn verify_signature(
    cert: &Certificate,
    sig_oid: ObjectIdentifier,
    data: &[u8],
    sig: &[u8],
) -> Result<(), Event> {
    let spki = cert.tbs_certificate().subject_public_key_info();
    let spki_der = spki.to_der().map_err(|_| tsa(2))?;
    match sig_oid {
        OID_SHA256_RSA | OID_SHA384_RSA | OID_SHA512_RSA => {
            // rsa 0.9 は digest 0.10 のため、ハッシュは rsa が再輸出する sha2 で取る。
            use rsa::pkcs8::DecodePublicKey;
            use rsa::sha2::Digest as _;
            let key = rsa::RsaPublicKey::from_public_key_der(&spki_der).map_err(|_| tsa(2))?;
            let r = match sig_oid {
                OID_SHA256_RSA => key.verify(
                    rsa::Pkcs1v15Sign::new::<rsa::sha2::Sha256>(),
                    &rsa::sha2::Sha256::digest(data),
                    sig,
                ),
                OID_SHA384_RSA => key.verify(
                    rsa::Pkcs1v15Sign::new::<rsa::sha2::Sha384>(),
                    &rsa::sha2::Sha384::digest(data),
                    sig,
                ),
                _ => key.verify(
                    rsa::Pkcs1v15Sign::new::<rsa::sha2::Sha512>(),
                    &rsa::sha2::Sha512::digest(data),
                    sig,
                ),
            };
            r.map_err(|_| tsa(2))
        }
        OID_ECDSA_SHA256 | OID_ECDSA_SHA384 | OID_ECDSA_SHA512 => {
            // 曲線は SPKI の parameters、ハッシュは署名の算法で決める（ECDSA は prehash で確かめる）。
            use p256::ecdsa::signature::hazmat::PrehashVerifier;
            let digest = hash_with(
                match sig_oid {
                    OID_ECDSA_SHA256 => OID_SHA256,
                    OID_ECDSA_SHA384 => OID_SHA384,
                    _ => OID_SHA512,
                },
                data,
            )?;
            let curve = spki
                .algorithm
                .parameters
                .as_ref()
                .and_then(|p| ObjectIdentifier::from_der(&p.to_der().ok()?).ok())
                .ok_or_else(|| tsa(2))?;
            let point = spki.subject_public_key.raw_bytes();
            match curve {
                OID_P256 => {
                    let key =
                        p256::ecdsa::VerifyingKey::from_sec1_bytes(point).map_err(|_| tsa(2))?;
                    let s = p256::ecdsa::Signature::from_der(sig).map_err(|_| tsa(2))?;
                    key.verify_prehash(&digest, &s).map_err(|_| tsa(2))
                }
                OID_P384 => {
                    let key =
                        p384::ecdsa::VerifyingKey::from_sec1_bytes(point).map_err(|_| tsa(2))?;
                    let s = p384::ecdsa::Signature::from_der(sig).map_err(|_| tsa(2))?;
                    key.verify_prehash(&digest, &s).map_err(|_| tsa(2))
                }
                OID_P521 => {
                    let key =
                        p521::ecdsa::VerifyingKey::from_sec1_bytes(point).map_err(|_| tsa(2))?;
                    let s = p521::ecdsa::Signature::from_der(sig).map_err(|_| tsa(2))?;
                    key.verify_prehash(&digest, &s).map_err(|_| tsa(2))
                }
                _ => Err(tsa(2)),
            }
        }
        _ => Err(tsa(2)),
    }
}

/// 署名者 → 中間（応答の中）→ `roots` のどれか。各段で発行者の鍵による署名を確かめ、照合に通った根を返す。
fn verify_chain<'a>(
    signer: &Certificate,
    pool: &[Certificate],
    roots: &'a [Certificate],
) -> Result<&'a Certificate, Event> {
    let mut current = signer.clone();
    for _ in 0..6 {
        let issuer_name = current.tbs_certificate().issuer().clone();
        if let Some(root) = roots
            .iter()
            .find(|r| r.tbs_certificate().subject() == &issuer_name)
        {
            verify_cert_signature(&current, root)?;
            return Ok(root);
        }
        let next = pool
            .iter()
            .find(|c| {
                c.tbs_certificate().subject() == &issuer_name
                    && c.tbs_certificate().subject() != current.tbs_certificate().subject()
            })
            .ok_or_else(|| tsa(2))?;
        verify_cert_signature(&current, next)?;
        current = next.clone();
    }
    Err(tsa(2))
}

pub(crate) fn x509_time(t: &x509_cert::time::Time) -> Result<time::OffsetDateTime, Event> {
    let secs = t.to_unix_duration().as_secs() as i64;
    time::OffsetDateTime::from_unix_timestamp(secs).map_err(|_| tsa(2))
}

fn gt(t: &GeneralizedTime) -> Result<time::OffsetDateTime, Event> {
    let secs = t.to_unix_duration().as_secs() as i64;
    time::OffsetDateTime::from_unix_timestamp(secs).map_err(|_| tsa(2))
}
