// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-082：証明書（第2章 3.1・3.2・3.5）。rcgen で個人のルート（自己署名の CA）と署名用の末端の証明書を作る。

use core_common::error::Event;
use der::Decode;
use rcgen::{
    BasicConstraints, CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, IsCa,
    Issuer, KeyIdMethod, KeyPair, KeyUsagePurpose, SanType, SerialNumber, PKCS_ECDSA_P256_SHA256,
};
use sha1::{Digest, Sha1};
use time::{Date, Month, OffsetDateTime, PrimitiveDateTime, Time};
use x509_cert::Certificate;

use crate::aut;

pub type CertDer = Vec<u8>;

/// 1.3.6.1.4.1.62558.2.1（c2pa-kp-claimSigning）。
pub(crate) const OID_C2PA_CLAIM_SIGNING: &[u64] = &[1, 3, 6, 1, 4, 1, 62558, 2, 1];
/// 1.3.6.1.5.5.7.3.36（id-kp-documentSigning）。
pub(crate) const OID_DOCUMENT_SIGNING: &[u64] = &[1, 3, 6, 1, 5, 5, 7, 3, 36];

/// 固定の notBefore（第2章 3.1）。
pub fn not_before() -> OffsetDateTime {
    PrimitiveDateTime::new(
        Date::from_calendar_date(2020, Month::January, 1).unwrap(),
        Time::MIDNIGHT,
    )
    .assume_utc()
}

/// 初めて時刻証明を得る前の notAfter：2060-01-01 と「今の40年後」の遅い方。
pub(crate) fn provisional_not_after(now: OffsetDateTime) -> OffsetDateTime {
    let fixed = PrimitiveDateTime::new(
        Date::from_calendar_date(2060, Month::January, 1).unwrap(),
        Time::MIDNIGHT,
    )
    .assume_utc();
    let plus40 = add_years(now, 40);
    if plus40 > fixed {
        plus40
    } else {
        fixed
    }
}

/// 年を足す（2月29日は2月28日に）。
pub(crate) fn add_years(t: OffsetDateTime, years: i32) -> OffsetDateTime {
    let y = t.year() + years;
    let d = Date::from_calendar_date(y, t.month(), t.day())
        .or_else(|_| Date::from_calendar_date(y, t.month(), 28))
        .unwrap();
    t.replace_date(d)
}

/// 128ビットの乱数、最上位ビットを0にして正の数（第2章 3.5）。
pub(crate) fn random_serial() -> [u8; 16] {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).expect("OS の乱数");
    b[0] &= 0x7F;
    b
}

/// RFC 5280 の方法1：公開鍵の BIT STRING の SHA-1。
pub(crate) fn subject_key_identifier(public_key_raw: &[u8]) -> Vec<u8> {
    Sha1::digest(public_key_raw).to_vec()
}

pub struct Keys {
    /// PKCS#8 の DER。
    pub pkcs8: Vec<u8>,
}

impl Keys {
    pub fn generate() -> Keys {
        let kp = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).expect("P-256");
        Keys {
            pkcs8: kp.serialize_der(),
        }
    }
    fn key_pair(&self) -> Result<KeyPair, Event> {
        KeyPair::from_pkcs8_der_and_sign_algo(
            &self.pkcs8.as_slice().into(),
            &PKCS_ECDSA_P256_SHA256,
        )
        .map_err(|_| aut(2))
    }
    /// 公開鍵（圧縮しない点）。受けた身元の鍵と証明書の突き合わせにも使う（段1設計 決め21）。
    pub(crate) fn public_key_raw(&self) -> Result<Vec<u8>, Event> {
        Ok(self.key_pair()?.public_key_raw().to_vec())
    }
}

fn cn(handle: &str) -> DistinguishedName {
    let mut dn = DistinguishedName::new();
    dn.push(DnType::CommonName, handle);
    dn
}

pub(crate) struct CertBuilder;

impl CertBuilder {
    fn root_params(handle: &str, not_after: OffsetDateTime, ski: Vec<u8>) -> CertificateParams {
        let mut p = CertificateParams::new(Vec::<String>::new()).expect("params");
        p.distinguished_name = cn(handle);
        p.serial_number = Some(SerialNumber::from_slice(&random_serial()));
        p.not_before = not_before();
        p.not_after = not_after;
        p.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
        p.key_usages = vec![KeyUsagePurpose::KeyCertSign];
        p.key_identifier_method = KeyIdMethod::PreSpecified(ski);
        p.use_authority_key_identifier_extension = false;
        p
    }

    /// 個人のルート（自己署名）。
    pub fn root(
        root_keys: &Keys,
        handle: &str,
        not_after: OffsetDateTime,
    ) -> Result<CertDer, Event> {
        let kp = root_keys.key_pair()?;
        let p = Self::root_params(
            handle,
            not_after,
            subject_key_identifier(kp.public_key_raw()),
        );
        Ok(p.self_signed(&kp).map_err(|_| aut(1))?.der().to_vec())
    }

    /// 署名用の証明書（個人のルートが発行。cA 偽、digitalSignature、EKU 2つ、SAN は告知先アカウントの順）。
    /// 発行者の名は個人のルートの主体（第2章 3.5 の表。ハンドルネームを直しても作った時の名。段1設計 決め28）。
    pub fn signing(
        root_keys: &Keys,
        root_cert: &[u8],
        signing_keys: &Keys,
        handle: &str,
        accounts: &[String],
    ) -> Result<CertDer, Event> {
        let root_kp = root_keys.key_pair()?;
        let root = Certificate::from_der(root_cert).map_err(|_| aut(2))?;
        let not_after = x509_time(&root.tbs_certificate().validity().not_after)?;
        let root_params = Self::root_params(
            &subject_cn_of(root_cert)?,
            not_after,
            subject_key_identifier(root_kp.public_key_raw()),
        );
        let issuer = Issuer::from_params(&root_params, &root_kp);
        let skp = signing_keys.key_pair()?;
        let mut p = CertificateParams::new(Vec::<String>::new()).expect("params");
        p.distinguished_name = cn(handle);
        p.serial_number = Some(SerialNumber::from_slice(&random_serial()));
        p.not_before = not_before();
        p.not_after = not_after;
        p.is_ca = IsCa::ExplicitNoCa;
        p.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        p.extended_key_usages = vec![
            ExtendedKeyUsagePurpose::Other(OID_C2PA_CLAIM_SIGNING.to_vec()),
            ExtendedKeyUsagePurpose::Other(OID_DOCUMENT_SIGNING.to_vec()),
        ];
        p.subject_alt_names = accounts
            .iter()
            .map(|a| a.as_str().try_into().map(SanType::URI).map_err(|_| aut(1)))
            .collect::<Result<Vec<_>, _>>()?;
        p.key_identifier_method =
            KeyIdMethod::PreSpecified(subject_key_identifier(skp.public_key_raw()));
        p.use_authority_key_identifier_extension = true;
        Ok(p.signed_by(&skp, &issuer)
            .map_err(|_| aut(1))?
            .der()
            .to_vec())
    }

    /// 同じ鍵で notAfter だけ延ばした個人のルート（第2章 3.1。告知コードは変わらない）。主体は前のルートの物を写し
    /// （段1設計 決め28）、SKI は同じ鍵から同じ値、通し番号は新しい乱数（RFC 5280 の一意）。
    pub fn extend_root(
        root_keys: &Keys,
        old_root: &[u8],
        new_not_after: OffsetDateTime,
    ) -> Result<CertDer, Event> {
        Self::root(root_keys, &subject_cn_of(old_root)?, new_not_after)
    }
}

/// 個人のルートの主体の CN（段1設計 決め28）：主体の RDN を順に見て CN（2.5.4.3）の値を UTF8String のまま読む。
/// 主体は `cn(ハンドルネーム)` の1つの CN（rcgen の UTF8String）なので、同じ `cn` で同じ DER の名に戻る。
/// RFC 4514 の文字列（`inspect` の `subject_cn`）は特別な字を逃がすので使わない。
pub(crate) fn subject_cn_of(cert_der: &[u8]) -> Result<String, Event> {
    let c = Certificate::from_der(cert_der).map_err(|_| aut(2))?;
    // x509-cert 0.3 の `Name::iter` は RDN の中の属性を順に返す
    for atv in c.tbs_certificate().subject().iter() {
        if atv.oid.to_string() == "2.5.4.3" {
            let s = der::asn1::Utf8StringRef::try_from(&atv.value).map_err(|_| aut(2))?;
            return Ok(s.as_str().to_string());
        }
    }
    Err(aut(2))
}

/// x509-cert の Time を OffsetDateTime に。
pub(crate) fn x509_time(t: &x509_cert::time::Time) -> Result<OffsetDateTime, Event> {
    let secs = t.to_unix_duration().as_secs();
    OffsetDateTime::from_unix_timestamp(secs as i64).map_err(|_| aut(2))
}

/// 証明書の項目（確かめと表示に）。
pub struct CertInfo {
    pub subject_cn: String,
    pub serial: Vec<u8>,
    pub not_after: OffsetDateTime,
    pub is_ca: bool,
    pub san_uris: Vec<String>,
    pub spki_der: Vec<u8>,
    pub ski: Option<Vec<u8>>,
}

pub fn inspect(der_bytes: &[u8]) -> Result<CertInfo, Event> {
    use der::Encode;
    let c = Certificate::from_der(der_bytes).map_err(|_| aut(2))?;
    let tbs = c.tbs_certificate();
    let subject_cn = tbs
        .subject()
        .to_string()
        .trim_start_matches("CN=")
        .to_string();
    let serial = tbs.serial_number().as_bytes().to_vec();
    let not_after = x509_time(&tbs.validity().not_after)?;
    let spki_der = tbs.subject_public_key_info().to_der().map_err(|_| aut(2))?;
    let mut is_ca = false;
    let mut san_uris = Vec::new();
    let mut ski = None;
    if let Some(exts) = tbs.extensions() {
        for e in exts {
            match e.extn_id.to_string().as_str() {
                "2.5.29.19" => {
                    if let Ok(bc) =
                        x509_cert::ext::pkix::BasicConstraints::from_der(e.extn_value.as_bytes())
                    {
                        is_ca = bc.ca;
                    }
                }
                "2.5.29.17" => {
                    if let Ok(san) =
                        x509_cert::ext::pkix::SubjectAltName::from_der(e.extn_value.as_bytes())
                    {
                        for g in san.0 {
                            if let x509_cert::ext::pkix::name::GeneralName::UniformResourceIdentifier(u) = g {
                                san_uris.push(u.to_string());
                            }
                        }
                    }
                }
                "2.5.29.14" => {
                    if let Ok(s) = x509_cert::ext::pkix::SubjectKeyIdentifier::from_der(
                        e.extn_value.as_bytes(),
                    ) {
                        ski = Some(s.0.as_bytes().to_vec());
                    }
                }
                _ => {}
            }
        }
    }
    Ok(CertInfo {
        subject_cn,
        serial,
        not_after,
        is_ca,
        san_uris,
        spki_der,
        ski,
    })
}

/// 証明書の SKI。拡張が無ければ RFC 5280 の方法1（公開鍵の BIT STRING の SHA-1）で計算する（段2設計 V6）。
pub(crate) fn ski_of(der_bytes: &[u8]) -> Result<Vec<u8>, Event> {
    let info = inspect(der_bytes)?;
    if let Some(s) = info.ski {
        return Ok(s);
    }
    let spki =
        x509_cert::spki::SubjectPublicKeyInfoOwned::from_der(&info.spki_der).map_err(|_| aut(2))?;
    Ok(subject_key_identifier(spki.subject_public_key.raw_bytes()))
}

/// 証明書の公開鍵の点（SubjectPublicKeyInfo の BIT STRING の中身。P-256 は圧縮しない65バイト）。受けた鍵と
/// 証明書の突き合わせに使う（段1設計 決め21）。
pub(crate) fn public_point_of(der_bytes: &[u8]) -> Result<Vec<u8>, Event> {
    let info = inspect(der_bytes)?;
    let spki =
        x509_cert::spki::SubjectPublicKeyInfoOwned::from_der(&info.spki_der).map_err(|_| aut(2))?;
    Ok(spki.subject_public_key.raw_bytes().to_vec())
}

/// 自己署名の CA か（発行者＝主体、cA 真）。
pub fn is_self_signed_ca(der_bytes: &[u8]) -> bool {
    let Ok(c) = Certificate::from_der(der_bytes) else {
        return false;
    };
    let tbs = c.tbs_certificate();
    let same = tbs.issuer() == tbs.subject();
    same && inspect(der_bytes).map(|i| i.is_ca).unwrap_or(false)
        && core_store::jws::cert_signed_by(der_bytes, der_bytes).is_ok()
}
