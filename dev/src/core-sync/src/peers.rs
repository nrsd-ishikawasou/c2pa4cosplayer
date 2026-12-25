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

    /// 読む（B-024 の読み口。読めない物は `.bad` に退けて STO-002 を記録し空、新しい版は読むだけ。段1設計 決め20）。
    pub fn load(&self) -> PeersFile {
        match self
            .env
            .schema
            .read_record(&self.env.peers_path(), "nrsd.peers")
        {
            Ok(Some(r)) => serde_json::from_value(r.value).unwrap_or_default(),
            Ok(None) => PeersFile::default(),
            Err(e) => {
                tracing::warn!(error_number = %e.number_text(), "peers.json unreadable");
                PeersFile::default()
            }
        }
    }

    /// 変える口（段2設計 4）：`peers.json` の道ごとのプロセスで1つの鍵を、読んでから書き終えるまで持つ（並んだ変更が
    /// 互いを消さない）。読めない時はその誤り、新しい版は STO-005（前の版のアプリで新しい記録を書かない）。書くのは
    /// B-024 の書き口。
    pub fn update<T>(
        &self,
        change: impl FnOnce(&mut PeersFile) -> Result<T, Event>,
    ) -> Result<T, Event> {
        self.update_if(|f| Ok((change(f)?, true)))
    }

    /// `update` と同じ鍵の中で、閉包が偽を返した時は書かない（変える物が無い時に書き直さない。段1設計 決め128）。
    pub fn update_if<T>(
        &self,
        change: impl FnOnce(&mut PeersFile) -> Result<(T, bool), Event>,
    ) -> Result<T, Event> {
        let path = self.env.peers_path();
        let lock = lock_for(&path);
        let _g = lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut f = match self.env.schema.read_record(&path, "nrsd.peers")? {
            Some(r) if r.newer => return Err(sto(5)),
            Some(r) => serde_json::from_value(r.value).map_err(|_| sto(2))?,
            None => PeersFile::default(),
        };
        let (out, write) = change(&mut f)?;
        if write {
            let v = serde_json::to_value(&f).map_err(|_| sto(2))?;
            self.env.schema.write_record(&path, SCHEMA_PEERS, &v)?;
        }
        Ok(out)
    }

    /// 端末を足す（上限5台。同じ端末は名前を直す）。
    pub fn add_device(&self, d: Device) -> Result<(), Event> {
        self.update(|f| {
            if let Some(e) = f.devices.iter_mut().find(|e| e.node == d.node) {
                e.name = d.name;
                return Ok(());
            }
            if f.devices.len() >= MAX_DEVICES {
                return Err(syn(3));
            }
            f.devices.push(d);
            Ok(())
        })
    }
    pub fn remove_device(&self, id: DeviceId) -> Result<bool, Event> {
        self.update(|f| {
            let before = f.devices.len();
            f.devices.retain(|d| d.id != id);
            Ok(f.devices.len() != before)
        })
    }
    pub fn device_by_node(&self, node_hex: &str) -> Option<Device> {
        self.load().devices.into_iter().find(|d| d.node == node_hex)
    }
    /// 最後に同期した日時を書く。一覧に無い端末（外した端末の接続の終わり等）では書き直さない（段1設計 決め128）。
    pub fn touch_synced(&self, id: DeviceId) -> Result<(), Event> {
        self.update_if(|f| match f.devices.iter_mut().find(|d| d.id == id) {
            Some(d) => {
                d.last_synced = Some(rfc3339(now()));
                Ok(((), true))
            }
            None => Ok(((), false)),
        })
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

    /// 相手を足す（同じルート（指紋）なら端末を足し、名前を直す。状態は変えない）。
    pub fn upsert_peer(
        &self,
        notice_code: NoticeCode,
        root_sha256: &str,
        root_cert: &str,
        name: &str,
        device: PeerDevice,
    ) -> Result<Peer, Event> {
        self.update(|f| {
            let found = f.peers.iter_mut().find(|p| p.root_sha256 == root_sha256);
            Ok(match found {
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
            })
        })
    }
    /// 作り直した確認済みの相手のルートを新しい物に替える（宣言でたどれた時。状態は変えない。段2設計 1）。
    pub fn replace_root(
        &self,
        id: &Uuid,
        notice_code: NoticeCode,
        root_sha256: &str,
        root_cert: &str,
        device: PeerDevice,
    ) -> Result<Peer, Event> {
        self.update(|f| {
            let p = f
                .peers
                .iter_mut()
                .find(|p| &p.id == id)
                .ok_or_else(|| syn(4))?;
            p.notice_code = notice_code;
            p.root_sha256 = root_sha256.to_string();
            p.root_cert = root_cert.to_string();
            if !p.devices.iter().any(|d| d.node == device.node) {
                p.devices.push(device);
            }
            Ok(p.clone())
        })
    }
    pub fn confirm(&self, id: &Uuid) -> Result<(), Event> {
        self.update(|f| {
            let p = f
                .peers
                .iter_mut()
                .find(|p| &p.id == id)
                .ok_or_else(|| syn(4))?;
            p.state = PeerState::Confirmed;
            p.confirmed_at = Some(rfc3339(now()));
            Ok(())
        })
    }
    pub fn remove_peer(&self, id: &Uuid) -> Result<(), Event> {
        self.update(|f| {
            f.peers.retain(|p| &p.id != id);
            Ok(())
        })
    }
}

/// `peers.json` の道ごとの鍵（プロセスの中。段2設計 4）。
fn lock_for(path: &std::path::Path) -> std::sync::Arc<std::sync::Mutex<()>> {
    static LOCKS: std::sync::LazyLock<
        std::sync::Mutex<
            std::collections::HashMap<std::path::PathBuf, std::sync::Arc<std::sync::Mutex<()>>>,
        >,
    > = std::sync::LazyLock::new(Default::default);
    LOCKS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry(path.to_path_buf())
        .or_default()
        .clone()
}
