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

use crate::aut;
use crate::keystore::Keystore;

/// 今の証明書（署名用、個人のルート）と過去のルート。
#[derive(Clone, Debug, Default)]
pub(crate) struct CertState {
    pub(crate) signing_cert: CertDer,
    pub(crate) root_cert: CertDer,
    pub(crate) past_roots: Vec<CertDer>,
}

pub struct IdentitySigner {
    pub(crate) keystore: Arc<Keystore>,
    pub(crate) certs: Arc<RwLock<CertState>>,
}

impl IdentitySigner {
    pub(crate) fn new(keystore: Arc<Keystore>, certs: Arc<RwLock<CertState>>) -> IdentitySigner {
        IdentitySigner { keystore, certs }
    }
    fn now_rfc3339() -> String {
        core_common::clock::now()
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
    /// 鍵と連なりは対で取る：作り直しの固定 → 一括の写し → 鍵保管と今の証明書（段2設計の内側6）。
    fn sign(&self, payload: &[u8]) -> Result<Jws, Event> {
        let live_x5c = || {
            let c = self.certs.read().unwrap();
            if c.signing_cert.is_empty() || c.root_cert.is_empty() {
                return Err(aut(2));
            }
            Ok(vec![c.signing_cert.clone(), c.root_cert.clone()])
        };
        if let Some((key, x5c)) = self.keystore.held_for_record() {
            let x5c = match x5c {
                Some(v) => v,
                None => live_x5c()?,
            };
            return Self::sign_with(&key, &x5c, payload);
        }
        let x5c = live_x5c()?;
        let key = self
            .keystore
            .store()
            .get(crate::ITEM_SIGNING_KEY)?
            .ok_or_else(|| aut(2))?;
        Self::sign_with(&key, &x5c, payload)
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
    /// 鍵保管の端末の番号の誤りをそのまま返す（段1設計 決め37。連鎖の追記が使う）。
    fn try_device_id(&self) -> Result<DeviceId, Event> {
        self.keystore.device_id()
    }
}
