// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 住所の探し方（段1設計 2）：端末の番号（iroh の `EndpointId`）から中継の URL と直接の番地を得る。
//! 本番は pkarr（公開の DHT）に端末の鍵で署名した `_addr` の TXT を置く。試験は記憶の表。

use std::collections::HashMap;
use std::sync::Mutex;

use iroh::{EndpointAddr, EndpointId, TransportAddr};

pub trait AddressLookup: Send + Sync + std::fmt::Debug {
    /// 自分の番地を公開する（失敗は記録して続ける）。
    fn publish(&self, secret: &[u8; 32], addr: &EndpointAddr);
    fn resolve(&self, id: &EndpointId) -> Option<EndpointAddr>;
}

/// 記憶の表（試験）。
#[derive(Debug, Default)]
pub struct MemoryLookup {
    map: Mutex<HashMap<EndpointId, EndpointAddr>>,
}

impl MemoryLookup {
    pub fn new() -> MemoryLookup {
        MemoryLookup::default()
    }
}

impl AddressLookup for MemoryLookup {
    fn publish(&self, _secret: &[u8; 32], addr: &EndpointAddr) {
        self.map.lock().unwrap().insert(addr.id, addr.clone());
    }
    fn resolve(&self, id: &EndpointId) -> Option<EndpointAddr> {
        self.map.lock().unwrap().get(id).cloned()
    }
}

/// TXT の値の形（iroh の `_iroh` と同じ：`relay=<url>`・`addr=<ip:port>`）。
pub const TXT_NAME: &str = "_addr";

pub fn encode_txt(addr: &EndpointAddr) -> Vec<String> {
    let mut v = Vec::new();
    for a in &addr.addrs {
        match a {
            TransportAddr::Relay(u) => v.push(format!("relay={u}")),
            TransportAddr::Ip(s) => v.push(format!("addr={s}")),
            _ => {}
        }
    }
    v
}

pub fn decode_txt(id: EndpointId, values: &[String]) -> EndpointAddr {
    let mut addrs = Vec::new();
    for s in values {
        if let Some(u) = s.strip_prefix("relay=") {
            if let Ok(url) = u.parse::<iroh::RelayUrl>() {
                addrs.push(TransportAddr::Relay(url));
            }
        } else if let Some(a) = s.strip_prefix("addr=") {
            if let Ok(sa) = a.parse::<std::net::SocketAddr>() {
                addrs.push(TransportAddr::Ip(sa));
            }
        }
    }
    EndpointAddr::from_parts(id, addrs)
}

/// pkarr（BEP 44 の DHT）。鍵は端末の鍵（iroh の `EndpointId` と同じ Ed25519）。
#[derive(Debug)]
pub struct PkarrLookup {
    client: pkarr::Client,
    ttl: u32,
}

impl PkarrLookup {
    pub fn new() -> Result<PkarrLookup, core_common::error::Event> {
        let client = pkarr::Client::builder()
            .no_relays()
            .build()
            .map_err(|_| crate::syn(1))?;
        Ok(PkarrLookup {
            client,
            ttl: crate::PHRASE_TTL_SECS as u32,
        })
    }
    pub fn with_client(client: pkarr::Client, ttl: u32) -> PkarrLookup {
        PkarrLookup { client, ttl }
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

impl AddressLookup for PkarrLookup {
    fn publish(&self, secret: &[u8; 32], addr: &EndpointAddr) {
        let kp = pkarr::Keypair::from_secret_key(secret);
        let mut b = pkarr::SignedPacket::builder();
        for v in encode_txt(addr) {
            let name = pkarr::dns::Name::new(TXT_NAME).expect("name");
            let txt = pkarr::dns::rdata::TXT::new().with_string(&v).expect("txt");
            b = b.txt(name, txt, self.ttl);
        }
        match b.sign(&kp) {
            Ok(p) => {
                let c = self.client.clone();
                let r = block(async move { c.publish(&p).await });
                if r.is_err() {
                    tracing::warn!("pkarr publish failed");
                }
            }
            Err(_) => tracing::warn!("pkarr sign failed"),
        }
    }
    fn resolve(&self, id: &EndpointId) -> Option<EndpointAddr> {
        let key = pkarr::PublicKey::try_from(id.as_bytes()).ok()?;
        let c = self.client.clone();
        let p =
            block(async move { c.resolve(&key, pkarr::ResolvePolicy::CacheFirst).await }).ok()?;
        let values: Vec<String> = p
            .resource_records(TXT_NAME)
            .filter_map(|r| match &r.rdata {
                pkarr::dns::rdata::RData::TXT(t) => String::try_from(t.clone()).ok(),
                _ => None,
            })
            .collect();
        Some(decode_txt(*id, &values))
    }
}
