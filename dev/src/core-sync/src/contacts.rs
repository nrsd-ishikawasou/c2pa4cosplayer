// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-261：相手の追加（第2章 5.5。段1設計 6）。QR か合い言葉でつなぎ、安全番号（Signal の形）を見比べて「確認済み」。

use core_common::error::Event;
use core_common::ids::NoticeCode;
use core_common::url::AppUrl;
use core_store::jws;
use iroh::EndpointId;
use uuid::Uuid;

use crate::codephrase::{publish_phrase, CodePhrase};
use crate::node::{ContactWait, Node};
use crate::peers::{Peer, PeerDevice, Peers};
use crate::proto::Role;
use crate::server::{b64, handshake_client, unb64, HelloOpts};
use crate::{hex, sha256_hex, syn, unhex};

/// 安全番号の元（個人のルートの SPKI と告知コード）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fingerprint {
    pub spki_der: Vec<u8>,
    pub notice_code: String,
}

pub trait SafetyNumber: Send + Sync {
    fn compute(&self, mine: &Fingerprint, theirs: &Fingerprint) -> String;
}

/// Signal の安全番号：版 0（2バイト）、SPKI の DER、告知コードの ASCII を SHA-512 で 5,200 回、先頭30バイトを5桁×6。2人分を小さい順に並べ、60桁を5桁×12。
pub struct SignalSafetyNumber;

pub const ITERATIONS: u32 = 5200;

impl SignalSafetyNumber {
    pub fn half(fp: &Fingerprint) -> String {
        use sha2::Digest as _;
        let mut h = sha2::Sha512::new();
        h.update([0u8, 0u8]);
        h.update(&fp.spki_der);
        h.update(fp.notice_code.as_bytes());
        let mut hash: [u8; 64] = h.finalize().into();
        for _ in 1..ITERATIONS {
            let mut h = sha2::Sha512::new();
            h.update(hash);
            h.update(&fp.spki_der);
            hash = h.finalize().into();
        }
        let mut out = String::new();
        for chunk in hash[..30].chunks(5) {
            let mut v: u64 = 0;
            for b in chunk {
                v = (v << 8) | *b as u64;
            }
            out.push_str(&format!("{:05}", v % 100000));
        }
        out
    }
}

impl SafetyNumber for SignalSafetyNumber {
    fn compute(&self, mine: &Fingerprint, theirs: &Fingerprint) -> String {
        let a = Self::half(mine);
        let b = Self::half(theirs);
        let joined = if a <= b { a + &b } else { b + &a };
        joined
            .as_bytes()
            .chunks(5)
            .map(|c| String::from_utf8_lossy(c).into_owned())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

pub enum ContactSource {
    Qr(AppUrl),
    Phrase(CodePhrase),
}

pub struct Contacts<'a> {
    pub node: &'a Node,
}

impl<'a> Contacts<'a> {
    pub fn new(node: &'a Node) -> Contacts<'a> {
        Contacts { node }
    }

    /// 自分の QR（第1章 10.10 の `contact`）。読まれるまで待つ。
    pub fn contact_qr(&self) -> Result<AppUrl, Event> {
        let env = &self.node.shared.env;
        let id = env.identity.current().ok_or_else(|| syn(2))?;
        *self.node.shared.contact_wait.lock().unwrap() = Some(ContactWait { phrase: None });
        self.node.publish();
        let sha = sha256_hex(&id.root_cert);
        let root: [u8; 32] = unhex(&sha)
            .and_then(|v| v.try_into().ok())
            .ok_or_else(|| syn(2))?;
        Ok(AppUrl::Contact {
            code: id.notice_code,
            root_sha256: root,
            device_pubkey: self.node.shared.device_pubkey(),
        })
    }

    /// 合い言葉（離れている時）。
    pub fn contact_passphrase(&self) -> Result<CodePhrase, Event> {
        let env = &self.node.shared.env;
        if env.identity.current().is_none() {
            return Err(syn(2));
        }
        let phrase = CodePhrase::new();
        *self.node.shared.contact_wait.lock().unwrap() = Some(ContactWait {
            phrase: Some(phrase.phrase().into_bytes()),
        });
        self.node.publish();
        publish_phrase(env.directory.as_ref(), &phrase, &self.node.id())?;
        Ok(phrase)
    }

    /// 読んだ側：つないで確かめ、`Pending` の相手として記録する。
    pub fn add_contact(&self, src: ContactSource) -> Result<Peer, Event> {
        let shared = self.node.shared.clone();
        let env = &shared.env;
        if env.identity.current().is_none() {
            return Err(syn(2));
        }
        let (target, opts, phrase) = match src {
            ContactSource::Qr(AppUrl::Contact {
                root_sha256,
                device_pubkey,
                ..
            }) => (
                EndpointId::from_bytes(&device_pubkey).map_err(|_| syn(2))?,
                HelloOpts {
                    role: Role::Contact,
                    qr_nonce: None,
                    pake: None,
                    expect_root_sha256: Some(hex(&root_sha256)),
                    expect_device_pubkey: Some(device_pubkey),
                },
                None,
            ),
            ContactSource::Qr(_) => return Err(syn(2)),
            ContactSource::Phrase(p) => {
                let id = env.directory.resolve(&p.seed())?.ok_or_else(|| syn(5))?;
                (
                    id,
                    HelloOpts {
                        role: Role::Contact,
                        qr_nonce: None,
                        pake: Some(p.phrase().into_bytes()),
                        expect_root_sha256: None,
                        expect_device_pubkey: None,
                    },
                    Some(p),
                )
            }
        };
        let v = self.node.block_on(async {
            let conn = self.node.connect_async(&target, crate::ALPN).await?;
            let v = handshake_client(&shared, &conn, &opts).await?;
            let _ = crate::proto::call(&conn, &crate::proto::Msg::Done).await;
            conn.close(0u32.into(), b"contact");
            Ok::<_, Event>(v)
        })?;
        if let Some(p) = phrase {
            env.directory.remove(&p.seed());
        }
        let root = v.root_cert.ok_or_else(|| syn(2))?;
        Peers::new(env).upsert_peer(
            v.notice_code.ok_or_else(|| syn(2))?,
            &sha256_hex(&root),
            &b64(&root),
            &v.name,
            PeerDevice {
                id: v.device_id,
                node: v.node_hex,
            },
        )
    }

    /// 60桁を5桁×12（双方の画面に同じ番号が出る）。
    pub fn safety_number(&self, peer: &Peer) -> Result<String, Event> {
        let env = &self.node.shared.env;
        let me = env.identity.current().ok_or_else(|| syn(2))?;
        let mine = Fingerprint {
            spki_der: jws::spki_der_of(&me.root_cert)?,
            notice_code: me.notice_code.display(),
        };
        let their_root = unb64(&peer.root_cert).ok_or_else(|| syn(2))?;
        let theirs = Fingerprint {
            spki_der: jws::spki_der_of(&their_root)?,
            notice_code: peer.notice_code.display(),
        };
        Ok(SignalSafetyNumber.compute(&mine, &theirs))
    }

    pub fn confirm(&self, peer: &Uuid) -> Result<(), Event> {
        Peers::new(&self.node.shared.env).confirm(peer)
    }
    pub fn peers(&self) -> Vec<Peer> {
        Peers::new(&self.node.shared.env).load().peers
    }
    pub fn remove(&self, peer: &Uuid) -> Result<(), Event> {
        Peers::new(&self.node.shared.env).remove_peer(peer)
    }

    pub fn notice_code_of(peer: &Peer) -> NoticeCode {
        peer.notice_code.clone()
    }
}
