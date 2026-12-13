// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! c2pa の `Signer`（第3章 3.5、3.1 の cawg.identity。段1設計 10）。鍵は PKCS#8 の DER から PEM にして c2pa_raw_crypto に渡す。

use std::sync::{Arc, Mutex};

use base64::Engine as _;
use c2pa::identity::builder::IdentityAssertionBuilder;
use c2pa::identity::x509::X509CredentialHolder;
use c2pa::{RawSigner, Signer, SigningAlg};
use core_common::error::Event;
use core_net::http::Http;

use crate::sig;
use crate::timestamps::{Timestamps, TsResponse, TsaCredential};

/// 役割（第3章 3.1 の cawg.identity）。作業の役割から作る（第2章 2.3「マニフェスト（`cawg.identity` の役割）にはその作業の
/// 役割を書く」。署名の情報の役割は作業の既定にすぎない。段1設計 決め53）。
pub fn cawg_role(role: core_work::Role) -> &'static str {
    match role {
        core_work::Role::Photographer => "cawg.creator",
        core_work::Role::Cosplayer => "jp.nrsd.subject",
        core_work::Role::Authorized => "cawg.publisher",
    }
}

pub fn pkcs8_der_to_pem(der: &[u8]) -> String {
    let b64 = base64::engine::general_purpose::STANDARD.encode(der);
    let mut out = String::from("-----BEGIN PRIVATE KEY-----\n");
    for chunk in b64.as_bytes().chunks(64) {
        out.push_str(std::str::from_utf8(chunk).unwrap_or(""));
        out.push('\n');
    }
    out.push_str("-----END PRIVATE KEY-----\n");
    out
}

/// 時刻証明の入口（段1設計 3）。
pub struct TsHook<'a> {
    pub http: &'a Http,
    pub tsa_set: Vec<TsaCredential>,
    /// 時計を持つ時刻証明の口（段1設計 決め25）。
    pub timestamps: &'a Timestamps,
}

pub struct NrsdSigner<'a> {
    raw: Box<dyn RawSigner + Send + Sync>,
    certs: Vec<Vec<u8>>,
    identity: Option<Arc<IdentityAssertionBuilder>>,
    ts: Option<TsHook<'a>>,
    /// 届いた応答（最初の1つは sigTst2 へ、全部を作品データへ）。
    responses: Mutex<Vec<TsResponse>>,
    /// 時刻証明を求めたが1つも得られなかった。
    pending: Mutex<bool>,
}

impl<'a> NrsdSigner<'a> {
    /// `pkcs8_der` は署名用の鍵、`certs` は署名用→個人のルート。`role` が `Some` なら cawg.identity を付ける。
    pub fn new(
        pkcs8_der: &[u8],
        certs: Vec<Vec<u8>>,
        role: Option<&str>,
        ts: Option<TsHook<'a>>,
    ) -> Result<NrsdSigner<'a>, Event> {
        let pem = pkcs8_der_to_pem(pkcs8_der);
        let raw = c2pa_raw_crypto::signer_from_private_key(pem.as_bytes(), SigningAlg::Es256)
            .map_err(|e| {
                tracing::warn!(error = %e, "raw signer");
                sig(7)
            })?;
        let identity = match role {
            Some(r) => {
                let raw2 =
                    c2pa_raw_crypto::signer_from_private_key(pem.as_bytes(), SigningAlg::Es256)
                        .map_err(|_| sig(7))?;
                let holder = X509CredentialHolder::from_raw_signer(raw2, certs.clone());
                let mut b = IdentityAssertionBuilder::for_credential_holder(holder);
                b.add_referenced_assertions(&["c2pa.hash.data", "cawg.metadata", "jp.nrsd.rights"]);
                b.add_roles(&[r]);
                Some(Arc::new(b))
            }
            None => None,
        };
        Ok(NrsdSigner {
            raw,
            certs,
            identity,
            ts,
            responses: Mutex::new(Vec::new()),
            pending: Mutex::new(false),
        })
    }

    pub fn take_responses(&self) -> Vec<TsResponse> {
        std::mem::take(&mut *self.responses.lock().unwrap())
    }
    pub fn was_pending(&self) -> bool {
        *self.pending.lock().unwrap()
    }
}

impl Signer for NrsdSigner<'_> {
    fn sign(&self, data: &[u8]) -> c2pa::Result<Vec<u8>> {
        self.raw
            .sign(data)
            .map_err(|e| c2pa::Error::OtherError(Box::new(e)))
    }
    fn alg(&self) -> SigningAlg {
        SigningAlg::Es256
    }
    fn certs(&self) -> c2pa::Result<Vec<Vec<u8>>> {
        Ok(self.certs.clone())
    }
    fn reserve_size(&self) -> usize {
        let certs: usize = self.certs.iter().map(|c| c.len()).sum();
        self.raw.max_signature_size() + certs + 8192
    }
    // c2pa 0.92 で引数に `Context` が足された。時刻証明は core-net で取るので使わない（段1設計 決め64 の PS7）
    fn send_timestamp_request(
        &self,
        message: &[u8],
        _context: &c2pa::Context,
    ) -> Option<c2pa::Result<Vec<u8>>> {
        let hook = self.ts.as_ref()?;
        match hook.timestamps.timestamp(hook.http, message, &hook.tsa_set) {
            Ok(resps) => {
                let first = resps[0].response_der.clone();
                *self.responses.lock().unwrap() = resps;
                Some(Ok(first))
            }
            Err(_) => {
                *self.pending.lock().unwrap() = true;
                None
            }
        }
    }
    fn dynamic_assertions(&self) -> Vec<Box<dyn c2pa::dynamic_assertion::DynamicAssertion>> {
        match &self.identity {
            Some(b) => vec![Box::new(Arc::clone(b))],
            None => Vec::new(),
        }
    }
}
