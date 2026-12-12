// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-023・B-033：記録の電子署名の形（第1章 8.3、第2章 DD-2-10）。JWS detached、flattened JSON（段1設計 3）。
//! 署名は p256 の ES256（r||s の64バイト）。josekit は使わない（段2設計 jws）。

use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine as _;
use core_common::error::{Category, Event};
use core_common::ids::DeviceId;
use der::{Decode, Encode};
use p256::ecdsa::signature::{Signer, Verifier};
use p256::ecdsa::{Signature, SigningKey, VerifyingKey};
use x509_cert::Certificate;

/// 保護された見出し。
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ProtectedHeader {
    /// 常に `ES256`。
    pub alg: String,
    /// 署名用の証明書、個人のルートの証明書の順（DER の base64）。
    pub x5c: Vec<String>,
    /// JAdES の署名の時刻（ETSI TS 119 182-1 V1.2.1 の 5.1.11。RFC 7519 の NumericDate で秒の整数）。同 5.2.1 の `sigT` は
    /// 2025-07-15 から新しい署名に入れないので書かず、`iat` の無い見出しは `header()` で形の誤り（第1章 8.3。段1設計 決め66）。
    pub iat: i64,
}

/// `payload` を持たない flattened JSON。本文は JCS で正規化した JSON（呼ぶ側が持つ）。
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Jws {
    /// base64url の見出し。
    pub protected: String,
    /// base64url の署名。
    pub signature: String,
}

/// DER の証明書。
pub type CertDer = Vec<u8>;

fn bad_form() -> Event {
    Event::new(Category::STO, 2)
}
fn bad_sig() -> Event {
    Event::new(Category::STO, 1)
}

impl Jws {
    pub fn header(&self) -> Result<ProtectedHeader, Event> {
        let bytes = URL_SAFE_NO_PAD
            .decode(&self.protected)
            .map_err(|_| bad_form())?;
        serde_json::from_slice(&bytes).map_err(|_| bad_form())
    }

    /// RFC 7515 5.1 の署名の入力。
    fn signing_input(protected_b64: &str, payload: &[u8]) -> Vec<u8> {
        let mut v = protected_b64.as_bytes().to_vec();
        v.push(b'.');
        v.extend_from_slice(URL_SAFE_NO_PAD.encode(payload).as_bytes());
        v
    }

    /// ES256 で署名する（core-identity の `RecordSigner` の実装が使う。形を1か所に置く）。
    pub fn sign_es256(key: &SigningKey, x5c: &[CertDer], iat: i64, payload: &[u8]) -> Jws {
        let header = ProtectedHeader {
            alg: "ES256".to_string(),
            x5c: x5c.iter().map(|c| STANDARD.encode(c)).collect(),
            iat,
        };
        let protected = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&header).expect("header"));
        let sig: Signature = key.sign(&Self::signing_input(&protected, payload));
        Jws {
            protected,
            signature: URL_SAFE_NO_PAD.encode(sig.to_bytes()),
        }
    }
}

/// 署名する者。core-identity が実装して渡す（依存の逆転）。
pub trait RecordSigner: Send + Sync {
    /// 本文（JCS の出力）に署名する。`x5c` と `iat` も付ける。
    fn sign(&self, payload: &[u8]) -> Result<Jws, Event>;
    /// 今と過去の個人のルートの証明書（第2章 3.6）。
    fn own_roots(&self) -> Vec<CertDer>;
    fn device_id(&self) -> DeviceId;
    /// 端末の番号。取れない（鍵保管が読めない）時はその誤り（段1設計 決め57）。既定は `device_id`。
    fn try_device_id(&self) -> Result<DeviceId, Event> {
        Ok(self.device_id())
    }
}

/// DER の証明書から公開鍵（P-256）。
pub(crate) fn verifying_key_of(cert_der: &[u8]) -> Result<VerifyingKey, Event> {
    let cert = Certificate::from_der(cert_der).map_err(|_| bad_form())?;
    let point = cert
        .tbs_certificate()
        .subject_public_key_info()
        .subject_public_key
        .raw_bytes();
    VerifyingKey::from_sec1_bytes(point).map_err(|_| bad_form())
}

/// `child` が `issuer` の鍵で署名されていること（ECDSA-SHA256、DER の署名）。
pub fn cert_signed_by(child_der: &[u8], issuer_der: &[u8]) -> Result<(), Event> {
    let child = Certificate::from_der(child_der).map_err(|_| bad_form())?;
    let tbs = child.tbs_certificate().to_der().map_err(|_| bad_form())?;
    let sig = Signature::from_der(child.signature().raw_bytes()).map_err(|_| bad_form())?;
    let key = verifying_key_of(issuer_der)?;
    key.verify(&tbs, &sig).map_err(|_| bad_sig())
}

/// 検証して見出しを返す。署名は `x5c[0]`（署名用）の公開鍵で、署名用が `x5c[1]`（個人のルート）から発行されたことも確かめる（段1設計 4）。
pub fn verify(jws: &Jws, payload: &[u8]) -> Result<ProtectedHeader, Event> {
    let header = jws.header()?;
    if header.alg != "ES256" || header.x5c.len() < 2 {
        return Err(bad_form());
    }
    let certs: Vec<CertDer> = header
        .x5c
        .iter()
        .map(|c| STANDARD.decode(c).map_err(|_| bad_form()))
        .collect::<Result<_, _>>()?;
    let key = verifying_key_of(&certs[0])?;
    let sig_bytes = URL_SAFE_NO_PAD
        .decode(&jws.signature)
        .map_err(|_| bad_form())?;
    let sig = Signature::from_slice(&sig_bytes).map_err(|_| bad_form())?;
    key.verify(&Jws::signing_input(&jws.protected, payload), &sig)
        .map_err(|_| bad_sig())?;
    cert_signed_by(&certs[0], &certs[1])?;
    Ok(header)
}

/// 検証した見出しの `x5c` を DER に戻す。
pub fn x5c_der(header: &ProtectedHeader) -> Result<Vec<CertDer>, Event> {
    header
        .x5c
        .iter()
        .map(|c| STANDARD.decode(c).map_err(|_| bad_form()))
        .collect()
}

/// 証明書の SubjectPublicKeyInfo の DER（告知コードの元。第2章 2.4）。
pub fn spki_der_of(cert_der: &[u8]) -> Result<Vec<u8>, Event> {
    let cert = Certificate::from_der(cert_der).map_err(|_| bad_form())?;
    cert.tbs_certificate()
        .subject_public_key_info()
        .to_der()
        .map_err(|_| bad_form())
}

/// 個人のルートの指紋：SubjectPublicKeyInfo の DER の SHA-256（第2章 2.4 の 2。告知コードはその先頭100ビット）。
/// 個人のルートは公開鍵で見分けるので、同じ鍵で延ばした証明書（第2章 3.1）も同じ指紋になる（段1設計 決め53）。
pub fn root_fingerprint(cert_der: &[u8]) -> Result<core_common::Hash, Event> {
    Ok(core_common::hash::sha256(&spki_der_of(cert_der)?))
}

/// 同じ個人のルートか：両方の SubjectPublicKeyInfo の DER が同じ（段1設計 決め53）。読めなければ偽。
pub fn same_root(a: &[u8], b: &[u8]) -> bool {
    match (spki_der_of(a), spki_der_of(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}
