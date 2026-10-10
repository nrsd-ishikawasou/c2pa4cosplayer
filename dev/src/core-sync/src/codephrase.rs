// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 合い言葉（第8章 5.4。段1設計 5）：`<番号>-<偶数の語>-<奇数の語>`。Argon2id で Ed25519 の種、pkarr に10分の記録、SPAKE2（RFC 9382）で確かめる。

use std::collections::HashMap;
use std::sync::Mutex;

use core_common::error::Event;
use iroh::EndpointId;
use spake2::{Ed25519Group, Identity, Password, Spake2};
use zeroize::Zeroizing;

use crate::wordlist::{lookup, WORDS};
use crate::{hex, syn, unhex, PHRASE_TTL_SECS};

/// Argon2id の値（段1設計 5）。
pub const ARGON_M_KIB: u32 = 64 * 1024;
pub const ARGON_T: u32 = 3;
pub const ARGON_P: u32 = 1;
pub const ARGON_SALT: &[u8] = b"c2pa4cosplayer/code/1";
pub const PAKE_IDENTITY: &[u8] = b"c2pa4cosplayer/sync/1";
pub const TXT_NAME: &str = "_c2pa";

#[derive(Clone, PartialEq, Eq)]
pub struct CodePhrase {
    pub number: u16,
    pub even: u8,
    pub odd: u8,
}

impl std::fmt::Debug for CodePhrase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CodePhrase(***)")
    }
}

impl CodePhrase {
    pub fn new() -> CodePhrase {
        let mut b = [0u8; 4];
        getrandom::fill(&mut b).expect("random");
        let number = (u16::from_be_bytes([b[0], b[1]]) % 999) + 1;
        CodePhrase {
            number,
            even: b[2],
            odd: b[3],
        }
    }

    /// 文字列から（空白・全角のハイフンも区切りにする。語は大文字小文字を区別しない）。形が違えば SYN-005。
    pub fn parse(text: &str) -> Result<CodePhrase, Event> {
        let parts: Vec<&str> = text
            .split(|c: char| c == '-' || c == '－' || c == '‐' || c.is_whitespace())
            .filter(|s| !s.is_empty())
            .collect();
        if parts.len() != 3 {
            return Err(syn(5));
        }
        let number: u16 = parts[0].parse().map_err(|_| syn(5))?;
        if !(1..=999).contains(&number) {
            return Err(syn(5));
        }
        let (even, is_even) = lookup(parts[1]).ok_or_else(|| syn(5))?;
        let (odd, is_odd_even) = lookup(parts[2]).ok_or_else(|| syn(5))?;
        if !is_even || is_odd_even {
            return Err(syn(5));
        }
        Ok(CodePhrase { number, even, odd })
    }

    /// 伝える形（`123-apple-hazardous`）。
    pub fn phrase(&self) -> String {
        format!(
            "{}-{}-{}",
            self.number,
            WORDS[self.even as usize].0.to_ascii_lowercase(),
            WORDS[self.odd as usize].1.to_ascii_lowercase()
        )
    }

    /// Argon2id で32バイトの種。
    pub fn seed(&self) -> Zeroizing<[u8; 32]> {
        use argon2::{Algorithm, Argon2, Params, Version};
        let params = Params::new(ARGON_M_KIB, ARGON_T, ARGON_P, Some(32)).expect("params");
        let a = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
        let mut out = Zeroizing::new([0u8; 32]);
        a.hash_password_into(self.phrase().as_bytes(), ARGON_SALT, out.as_mut())
            .expect("argon2");
        out
    }

    pub fn password(&self) -> Password {
        Password::new(self.phrase().as_bytes())
    }
}

impl Default for CodePhrase {
    fn default() -> Self {
        CodePhrase::new()
    }
}

/// 合い言葉の記録の置き場（公開の DHT。試験は記憶）。
pub trait PhraseDirectory: Send + Sync + std::fmt::Debug {
    fn publish(&self, seed: &[u8; 32], node: &EndpointId, ttl_secs: u64) -> Result<(), Event>;
    /// 期限内の記録があれば端末の番号。
    fn resolve(&self, seed: &[u8; 32]) -> Result<Option<EndpointId>, Event>;
    fn remove(&self, seed: &[u8; 32]);
}

#[derive(Debug, Default)]
pub struct MemoryDirectory {
    map: Mutex<HashMap<[u8; 32], (EndpointId, u64)>>,
}

impl MemoryDirectory {
    pub fn new() -> MemoryDirectory {
        MemoryDirectory::default()
    }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

impl PhraseDirectory for MemoryDirectory {
    fn publish(&self, seed: &[u8; 32], node: &EndpointId, ttl_secs: u64) -> Result<(), Event> {
        self.map
            .lock()
            .unwrap()
            .insert(*seed, (*node, unix_now() + ttl_secs));
        Ok(())
    }
    fn resolve(&self, seed: &[u8; 32]) -> Result<Option<EndpointId>, Event> {
        Ok(self
            .map
            .lock()
            .unwrap()
            .get(seed)
            .filter(|(_, exp)| *exp > unix_now())
            .map(|(n, _)| *n))
    }
    fn remove(&self, seed: &[u8; 32]) {
        self.map.lock().unwrap().remove(seed);
    }
}

/// pkarr（BEP 44）：鍵は合い言葉から導いた Ed25519。TXT `_c2pa` に `node=<hex> exp=<unix>`。
#[derive(Debug)]
pub struct PkarrDirectory {
    client: pkarr::Client,
}

impl PkarrDirectory {
    pub fn new() -> Result<PkarrDirectory, Event> {
        let client = pkarr::Client::builder()
            .no_relays()
            .build()
            .map_err(|_| syn(5))?;
        Ok(PkarrDirectory { client })
    }
    pub fn with_client(client: pkarr::Client) -> PkarrDirectory {
        PkarrDirectory { client }
    }
}

fn block<F: std::future::Future>(f: F) -> F::Output {
    match tokio::runtime::Handle::try_current() {
        Ok(h) => tokio::task::block_in_place(|| h.block_on(f)),
        Err(_) => tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime")
            .block_on(f),
    }
}

impl PhraseDirectory for PkarrDirectory {
    fn publish(&self, seed: &[u8; 32], node: &EndpointId, ttl_secs: u64) -> Result<(), Event> {
        let kp = pkarr::Keypair::from_secret_key(seed);
        let exp = unix_now() + ttl_secs;
        let value = format!("node={} exp={exp}", hex(node.as_bytes()));
        let name = pkarr::dns::Name::new(TXT_NAME).map_err(|_| syn(5))?;
        let txt = pkarr::dns::rdata::TXT::new()
            .with_string(&value)
            .map_err(|_| syn(5))?;
        let p = pkarr::SignedPacket::builder()
            .txt(name, txt, ttl_secs as u32)
            .sign(&kp)
            .map_err(|_| syn(5))?;
        let c = self.client.clone();
        block(async move { c.publish(&p).await }).map_err(|_| syn(5))?;
        Ok(())
    }
    fn resolve(&self, seed: &[u8; 32]) -> Result<Option<EndpointId>, Event> {
        let kp = pkarr::Keypair::from_secret_key(seed);
        let key = kp.public_key();
        let c = self.client.clone();
        let p = match block(async move { c.resolve(&key, pkarr::ResolvePolicy::CacheFirst).await })
        {
            Ok(p) => p,
            Err(_) => return Ok(None),
        };
        for r in p.resource_records(TXT_NAME) {
            if let pkarr::dns::rdata::RData::TXT(t) = &r.rdata {
                let Ok(s) = String::try_from(t.clone()) else {
                    continue;
                };
                let mut node = None;
                let mut exp = 0u64;
                for part in s.split_whitespace() {
                    if let Some(h) = part.strip_prefix("node=") {
                        node = unhex(h)
                            .and_then(|b| <[u8; 32]>::try_from(b).ok())
                            .and_then(|b| EndpointId::from_bytes(&b).ok());
                    } else if let Some(e) = part.strip_prefix("exp=") {
                        exp = e.parse().unwrap_or(0);
                    }
                }
                if exp > unix_now() {
                    return Ok(node);
                }
            }
        }
        Ok(None)
    }
    fn remove(&self, seed: &[u8; 32]) {
        // 記録は TTL（10分）で消える。期限0の空の記録で上書きする。
        let kp = pkarr::Keypair::from_secret_key(seed);
        if let Ok(p) = pkarr::SignedPacket::builder().sign(&kp) {
            let c = self.client.clone();
            let _ = block(async move { c.publish(&p).await });
        }
    }
}

/// 既定の寿命で公開する。
pub fn publish_phrase(
    dir: &dyn PhraseDirectory,
    phrase: &CodePhrase,
    node: &EndpointId,
) -> Result<(), Event> {
    dir.publish(&phrase.seed(), node, PHRASE_TTL_SECS)
}

/// SPAKE2（対称。identity は本手順の名前）。
pub fn pake_start(phrase: &CodePhrase) -> (Spake2<Ed25519Group>, Vec<u8>) {
    Spake2::<Ed25519Group>::start_symmetric(&phrase.password(), &Identity::new(PAKE_IDENTITY))
}
pub fn pake_start_with(password: &[u8]) -> (Spake2<Ed25519Group>, Vec<u8>) {
    Spake2::<Ed25519Group>::start_symmetric(&Password::new(password), &Identity::new(PAKE_IDENTITY))
}
pub fn pake_finish(state: Spake2<Ed25519Group>, their: &[u8]) -> Result<Zeroizing<Vec<u8>>, Event> {
    state.finish(their).map(Zeroizing::new).map_err(|_| syn(5))
}

/// 確かめの値：SHA-256(鍵 ‖ 名札)。双方が相手の名札で計算して突き合わせる。
pub fn confirm_mac(key: &[u8], label: &[u8]) -> [u8; 32] {
    use sha2::Digest as _;
    let mut h = sha2::Sha256::new();
    h.update(key);
    h.update(label);
    h.finalize().into()
}
