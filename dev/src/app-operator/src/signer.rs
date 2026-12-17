// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-310：`BundleSigner`（core-ref）の実装。ソフトの鍵（鍵のファイル。試験・開発・オフラインの PC の TUF の鍵）と
//! ハードウェアトークン（feature `piv`。yubikey の PIV の 9c。pcsclite の無いこの機械では未確認。段1設計 6）。

use core_common::error::Event;
use core_ref::{BundleSigner, SignerKey};
use ed25519_dalek::{Signer as _, SigningKey};

use crate::keyfile::KeyFile;
use crate::r#ref;

pub struct SoftSigner {
    key: SigningKey,
}

impl SoftSigner {
    pub fn new(key: &KeyFile) -> SoftSigner {
        SoftSigner {
            key: key.signing.clone(),
        }
    }
    pub fn from_seed(seed: [u8; 32]) -> SoftSigner {
        SoftSigner {
            key: SigningKey::from_bytes(&seed),
        }
    }
}

impl BundleSigner for SoftSigner {
    fn public_key(&self) -> SignerKey {
        SignerKey::Ed25519(self.key.verifying_key().to_bytes().to_vec())
    }
    fn sign(&self, msg: &[u8]) -> Result<Vec<u8>, Event> {
        Ok(self.key.sign(msg).to_bytes().to_vec())
    }
    fn attestation_pem(&self) -> Option<String> {
        None
    }
}

/// 公開鍵だけ（役割の鍵の一覧に入れるため。署名はできない：REF-015）。
pub struct PublicOnly(pub SignerKey);

impl BundleSigner for PublicOnly {
    fn public_key(&self) -> SignerKey {
        self.0.clone()
    }
    fn sign(&self, _msg: &[u8]) -> Result<Vec<u8>, Event> {
        Err(r#ref(15))
    }
    fn attestation_pem(&self) -> Option<String> {
        None
    }
}

/// Ed25519 の公開鍵の SubjectPublicKeyInfo（RFC 8410 の 4：`SEQUENCE { SEQUENCE { OID 1.3.101.112 } BIT STRING }`、
/// 44バイト）の頭の12バイト。
const ED25519_SPKI_PREFIX: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];

/// Ed25519 の公開鍵（32バイト）の SPKI の PEM（開発と試験でトークンの公開鍵のファイルの代わり。決め33）。
pub fn ed25519_spki_pem(public: &[u8; 32]) -> String {
    let mut der = ED25519_SPKI_PREFIX.to_vec();
    der.extend_from_slice(public);
    pem("PUBLIC KEY", &der)
}

/// `PUBLIC KEY` の PEM が Ed25519 の SPKI なら公開鍵の32バイト。他（ECDSA 等）は None。
pub fn ed25519_from_spki_pem(text: &str) -> Option<[u8; 32]> {
    use base64::Engine as _;
    let body: String = text
        .lines()
        .filter(|l| !l.starts_with("-----"))
        .map(str::trim)
        .collect();
    let der = base64::engine::general_purpose::STANDARD
        .decode(body)
        .ok()?;
    if der.len() != 44 || der[..12] != ED25519_SPKI_PREFIX {
        return None;
    }
    der[12..].try_into().ok()
}

/// DER を PEM に（64字で折る）。
pub fn pem(label: &str, der: &[u8]) -> String {
    use base64::Engine as _;
    let b = base64::engine::general_purpose::STANDARD.encode(der);
    let mut s = format!("-----BEGIN {label}-----\n");
    for chunk in b.as_bytes().chunks(64) {
        s.push_str(std::str::from_utf8(chunk).unwrap_or(""));
        s.push('\n');
    }
    s.push_str(&format!("-----END {label}-----\n"));
    s
}

#[cfg(feature = "piv")]
pub mod piv {
    //! yubikey 0.8：`YubiKey::open`／`open_by_serial`、`Certificate::read(9c)`、`piv::attest`、`verify_pin` のたびに `piv::sign_data`（ECC P-256。入力は SHA-256）。
    use std::sync::Mutex;

    use core_common::error::Event;
    use core_ref::{BundleSigner, SignerKey};
    use der::Encode as _;
    use yubikey::piv::{AlgorithmId, SlotId};
    use yubikey::{Certificate, Serial, YubiKey};
    use zeroize::Zeroizing;

    use crate::r#ref;

    pub struct PivSigner {
        yk: Mutex<YubiKey>,
        pin: Zeroizing<Vec<u8>>,
        spki_pem: String,
        attestation: String,
    }

    impl PivSigner {
        pub fn open(serial: Option<u32>, pin: &str) -> Result<PivSigner, Event> {
            let mut yk = match serial {
                Some(s) => YubiKey::open_by_serial(Serial::from(s)),
                None => YubiKey::open(),
            }
            .map_err(|_| r#ref(15))?;
            let cert = Certificate::read(&mut yk, SlotId::Signature).map_err(|_| r#ref(15))?;
            let spki = cert.subject_pki().to_der().map_err(|_| r#ref(15))?;
            let att = yubikey::piv::attest(&mut yk, SlotId::Signature).map_err(|_| r#ref(15))?;
            Ok(PivSigner {
                yk: Mutex::new(yk),
                pin: Zeroizing::new(pin.as_bytes().to_vec()),
                spki_pem: super::pem("PUBLIC KEY", &spki),
                attestation: super::pem("CERTIFICATE", &att),
            })
        }
    }

    impl BundleSigner for PivSigner {
        fn public_key(&self) -> SignerKey {
            SignerKey::EcdsaP256Pem(self.spki_pem.clone())
        }
        fn sign(&self, msg: &[u8]) -> Result<Vec<u8>, Event> {
            use sha2::Digest as _;
            let digest = sha2::Sha256::digest(msg);
            let mut yk = self.yk.lock().map_err(|_| r#ref(15))?;
            yk.verify_pin(&self.pin).map_err(|_| r#ref(15))?;
            let sig =
                yubikey::piv::sign_data(&mut yk, &digest, AlgorithmId::EccP256, SlotId::Signature)
                    .map_err(|_| r#ref(15))?;
            Ok(sig.to_vec())
        }
        fn attestation_pem(&self) -> Option<String> {
            Some(self.attestation.clone())
        }
    }
}
