// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! core-store の `RecordSigner` の実装（依存の逆転。第1章 8.3、DD-2-10）。

use std::sync::{Arc, RwLock};

use core_common::error::Event;
use core_common::ids::DeviceId;
use core_store::jws::{CertDer, Jws, RecordSigner};
use p256::ecdsa::SigningKey;
use p256::pkcs8::DecodePrivateKey;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use crate::aut;
use crate::keystore::Keystore;

/// 今の証明書（署名用、個人のルート）と過去のルート。
#[derive(Clone, Debug, Default)]
pub struct CertState {
    pub signing_cert: CertDer,
    pub root_cert: CertDer,
    pub past_roots: Vec<CertDer>,
}

pub struct IdentitySigner {
    pub keystore: Arc<Keystore>,
    pub certs: Arc<RwLock<CertState>>,
}

impl IdentitySigner {
    pub fn new(keystore: Arc<Keystore>, certs: Arc<RwLock<CertState>>) -> IdentitySigner {
        IdentitySigner { keystore, certs }
    }
    fn now_rfc3339() -> String {
        OffsetDateTime::now_utc()
            .replace_nanosecond(0)
            .unwrap()
            .format(&Rfc3339)
            .unwrap()
    }
    /// 鍵の DER（PKCS#8）で署名する（鍵は呼ぶ側が渡し、使い終えたら消える）。
    pub fn sign_with(pkcs8: &[u8], x5c: &[CertDer], payload: &[u8]) -> Result<Jws, Event> {
        let key = SigningKey::from_pkcs8_der(pkcs8).map_err(|_| aut(2))?;
        Ok(Jws::sign_es256(&key, x5c, &Self::now_rfc3339(), payload))
    }
}

impl RecordSigner for IdentitySigner {
    fn sign(&self, payload: &[u8]) -> Result<Jws, Event> {
        let certs = self.certs.read().unwrap();
        if certs.signing_cert.is_empty() || certs.root_cert.is_empty() {
            return Err(aut(2));
        }
        let x5c = vec![certs.signing_cert.clone(), certs.root_cert.clone()];
        self.keystore
            .with_signing_key(|k| Self::sign_with(k, &x5c, payload))
    }
    fn own_roots(&self) -> Vec<CertDer> {
        let c = self.certs.read().unwrap();
        let mut v = vec![c.root_cert.clone()];
        v.extend(c.past_roots.iter().cloned());
        v.retain(|r| !r.is_empty());
        v
    }
    fn device_id(&self) -> DeviceId {
        self.keystore
            .device_id()
            .unwrap_or_else(|_| DeviceId::from_pubkey(&[0; 32]))
    }
}
