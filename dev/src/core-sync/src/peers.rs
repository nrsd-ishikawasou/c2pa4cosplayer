// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! `peers.json`（`nrsd.peers/1`。第8章 2.1「最上位。控えに含む・同期しない」）：リンクした端末と相手。

use core_common::error::Event;
use core_common::ids::{DeviceId, NoticeCode};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{now, rfc3339, sto, syn, SyncEnv, MAX_DEVICES, SCHEMA_PEERS};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Device {
    pub id: DeviceId,
    /// 端末の公開鍵（Ed25519。iroh の `EndpointId`）の hex。
    pub node: String,
    pub name: String,
    pub linked_at: String,
    #[serde(default)]
    pub last_synced: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "lowercase")]
pub enum PeerState {
    Pending,
    Confirmed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PeerDevice {
    pub id: DeviceId,
    pub node: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Peer {
    pub id: Uuid,
    pub notice_code: NoticeCode,
    pub root_sha256: String,
    /// 個人のルートの証明書（DER の base64。安全番号の元）。
    pub root_cert: String,
    pub name: String,
    pub state: PeerState,
    #[serde(default)]
    pub confirmed_at: Option<String>,
    #[serde(default)]
    pub devices: Vec<PeerDevice>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeersFile {
    pub schema: String,
    pub devices: Vec<Device>,
    pub peers: Vec<Peer>,
}

impl Default for PeersFile {
    fn default() -> Self {
        PeersFile {
            schema: SCHEMA_PEERS.into(),
            devices: Vec::new(),
            peers: Vec::new(),
        }
    }
}

pub struct Peers<'a> {
    pub env: &'a SyncEnv,
}

impl<'a> Peers<'a> {
    pub fn new(env: &'a SyncEnv) -> Peers<'a> {
        Peers { env }
    }

    pub fn load(&self) -> PeersFile {
        let p = self.env.peers_path();
        let Ok(text) = std::fs::read_to_string(&p) else {
            return PeersFile::default();
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
            return PeersFile::default();
        };
        if self.env.schema.validate(SCHEMA_PEERS, &v).is_err() {
            tracing::warn!(
                error_number = "STO-002",
                "peers.json does not match the schema"
            );
            return PeersFile::default();
        }
        serde_json::from_value(v).unwrap_or_default()
    }

    pub fn save(&self, f: &PeersFile) -> Result<(), Event> {
        let v = serde_json::to_value(f).map_err(|_| sto(2))?;
        self.env.schema.validate(SCHEMA_PEERS, &v)?;
        let bytes = serde_json::to_vec_pretty(&v).expect("json");
        core_store::atomic::atomic_write(&self.env.peers_path(), &bytes).map_err(|_| sto(6))
    }

    /// 端末を足す（上限5台。同じ端末は名前を直す）。
    pub fn add_device(&self, d: Device) -> Result<(), Event> {
        let mut f = self.load();
        if let Some(e) = f.devices.iter_mut().find(|e| e.node == d.node) {
            e.name = d.name;
            return self.save(&f);
        }
        if f.devices.len() >= MAX_DEVICES {
            return Err(syn(3));
        }
        f.devices.push(d);
        self.save(&f)
    }
    pub fn remove_device(&self, id: DeviceId) -> Result<bool, Event> {
        let mut f = self.load();
        let before = f.devices.len();
        f.devices.retain(|d| d.id != id);
        self.save(&f)?;
        Ok(f.devices.len() != before)
    }
    pub fn device_by_node(&self, node_hex: &str) -> Option<Device> {
        self.load().devices.into_iter().find(|d| d.node == node_hex)
    }
    pub fn touch_synced(&self, id: DeviceId) -> Result<(), Event> {
        let mut f = self.load();
        if let Some(d) = f.devices.iter_mut().find(|d| d.id == id) {
            d.last_synced = Some(rfc3339(now()));
        }
        self.save(&f)
    }

    pub fn peer_by_root(&self, root_sha256: &str) -> Option<Peer> {
        self.load()
            .peers
            .into_iter()
            .find(|p| p.root_sha256 == root_sha256)
    }
    pub fn peer_by_node(&self, node_hex: &str) -> Option<Peer> {
        self.load()
            .peers
            .into_iter()
            .find(|p| p.devices.iter().any(|d| d.node == node_hex))
    }
    pub fn peer_by_id(&self, id: &Uuid) -> Option<Peer> {
        self.load().peers.into_iter().find(|p| &p.id == id)
    }

    /// 相手を足す（同じルートなら端末を足し、名前を直す。状態は変えない）。
    pub fn upsert_peer(
        &self,
        notice_code: NoticeCode,
        root_sha256: &str,
        root_cert: &str,
        name: &str,
        device: PeerDevice,
    ) -> Result<Peer, Event> {
        let mut f = self.load();
        let found = f.peers.iter_mut().find(|p| p.root_sha256 == root_sha256);
        let peer = match found {
            Some(p) => {
                if !p.devices.iter().any(|d| d.node == device.node) {
                    p.devices.push(device);
                }
                if !name.is_empty() {
                    p.name = name.to_string();
                }
                p.clone()
            }
            None => {
                let p = Peer {
                    id: Uuid::now_v7(),
                    notice_code,
                    root_sha256: root_sha256.to_string(),
                    root_cert: root_cert.to_string(),
                    name: name.to_string(),
                    state: PeerState::Pending,
                    confirmed_at: None,
                    devices: vec![device],
                };
                f.peers.push(p.clone());
                p
            }
        };
        self.save(&f)?;
        Ok(peer)
    }
    pub fn confirm(&self, id: &Uuid) -> Result<(), Event> {
        let mut f = self.load();
        let p = f
            .peers
            .iter_mut()
            .find(|p| &p.id == id)
            .ok_or_else(|| syn(4))?;
        p.state = PeerState::Confirmed;
        p.confirmed_at = Some(rfc3339(now()));
        self.save(&f)
    }
    pub fn remove_peer(&self, id: &Uuid) -> Result<(), Event> {
        let mut f = self.load();
        f.peers.retain(|p| &p.id != id);
        self.save(&f)
    }
}
