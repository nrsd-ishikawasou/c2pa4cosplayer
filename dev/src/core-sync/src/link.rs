// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-260：端末のリンク（第8章 5.4。段1設計 4・9）。QR か合い言葉で確かめ、既存の端末が鍵を線上で渡す。

use core_common::error::Event;
use core_common::ids::DeviceId;
use core_common::url::AppUrl;
use iroh::EndpointId;

use crate::codephrase::{publish_phrase, CodePhrase};
use crate::node::{LinkWait, Node};
use crate::peers::{Device, Peers};
use crate::proto::{self, Msg, Role};
use crate::server::{handshake_client, HelloOpts, Verified};
use crate::sync::node_of;
use crate::{hex, now, rfc3339, sto, syn, MAX_DEVICES};

pub enum LinkSource {
    Qr(AppUrl),
    Phrase(CodePhrase),
}

pub struct Link<'a> {
    pub node: &'a Node,
}

impl<'a> Link<'a> {
    pub fn new(node: &'a Node) -> Link<'a> {
        Link { node }
    }

    /// 新しい端末に出す QR（第1章 10.10 の `link`）。読まれるまで待つ。
    pub fn link_qr(&self) -> AppUrl {
        let mut nonce = [0u8; 16];
        getrandom::fill(&mut nonce).expect("random");
        *self.node.shared.link_wait.lock().unwrap() = Some(LinkWait {
            nonce,
            phrase: None,
        });
        self.node.publish();
        AppUrl::Link {
            device_pubkey: self.node.shared.device_pubkey(),
            nonce,
        }
    }

    /// 新しい端末が出す合い言葉（QR を見せ合えない時）。
    pub fn link_phrase(&self) -> Result<CodePhrase, Event> {
        let phrase = CodePhrase::new();
        let mut nonce = [0u8; 16];
        getrandom::fill(&mut nonce).expect("random");
        *self.node.shared.link_wait.lock().unwrap() = Some(LinkWait {
            nonce,
            phrase: Some(phrase.phrase().into_bytes()),
        });
        self.node.publish();
        publish_phrase(
            self.node.shared.env.directory.as_ref(),
            &phrase,
            &self.node.id(),
        )?;
        Ok(phrase)
    }

    /// 既存の端末が QR か合い言葉から新しい端末につなぎ、確かめの後に鍵を渡す。
    pub fn link_from(&self, src: LinkSource) -> Result<Device, Event> {
        let shared = self.node.shared.clone();
        let env = &shared.env;
        if env.identity.current().is_none() {
            return Err(syn(2));
        }
        let peers = Peers::new(env);
        if peers.load().devices.len() >= MAX_DEVICES {
            return Err(syn(3));
        }
        let (target, opts) = match src {
            LinkSource::Qr(AppUrl::Link {
                device_pubkey,
                nonce,
            }) => (
                EndpointId::from_bytes(&device_pubkey).map_err(|_| syn(2))?,
                HelloOpts {
                    role: Role::Link,
                    qr_nonce: Some(nonce),
                    pake: None,
                    expect_root_sha256: None,
                    expect_device_pubkey: Some(device_pubkey),
                },
            ),
            LinkSource::Qr(_) => return Err(syn(2)),
            LinkSource::Phrase(p) => {
                let id = env.directory.resolve(&p.seed())?.ok_or_else(|| syn(5))?;
                (
                    id,
                    HelloOpts {
                        role: Role::Link,
                        qr_nonce: None,
                        pake: Some(p.phrase().into_bytes()),
                        expect_root_sha256: None,
                        expect_device_pubkey: None,
                    },
                )
            }
        };
        let keys = env.keystore.export_keys()?;
        let files = identity_files(env)?;
        let v: Verified = self.node.block_on(async {
            let conn = self.node.connect_async(&target, crate::ALPN).await?;
            let v = handshake_client(&shared, &conn, &opts).await?;
            let reply = proto::call(
                &conn,
                &Msg::Keys {
                    root_pkcs8: keys.root.to_vec(),
                    signing_pkcs8: keys.signing.to_vec(),
                    files,
                },
            )
            .await?;
            if reply != Msg::Accept {
                return Err(syn(2));
            }
            let _ = proto::call(&conn, &Msg::Done).await;
            conn.close(0u32.into(), b"linked");
            Ok::<_, Event>(v)
        })?;
        if let LinkSource::Phrase(p) = &src_phrase_marker(&opts) {
            env.directory.remove(&p.seed());
        }
        let d = Device {
            id: v.device_id,
            node: v.node_hex,
            name: v.name,
            linked_at: rfc3339(now()),
            last_synced: None,
        };
        peers.add_device(d.clone())?;
        Ok(d)
    }

    pub fn devices(&self) -> Vec<Device> {
        Peers::new(&self.node.shared.env).load().devices
    }

    /// G-20「この端末を外す」：一覧から消す（相手には `announce_removed` で伝える）。
    pub fn remove_device(&self, id: DeviceId) -> Result<bool, Event> {
        Peers::new(&self.node.shared.env).remove_device(id)
    }

    /// 「この端末を外した」をリンクした端末に送る（第9章 2.3 の4。届かない端末は飛ばす）。戻りは届いた端末。
    pub fn announce_removed(&self, removed: DeviceId) -> Vec<DeviceId> {
        self.announce_removed_report(removed)
            .into_iter()
            .filter_map(|(id, r)| r.is_ok().then_some(id))
            .collect()
    }

    /// 同上。端末ごとの結果つき。
    pub fn announce_removed_report(&self, removed: DeviceId) -> Vec<(DeviceId, Result<(), Event>)> {
        let shared = self.node.shared.clone();
        let mut ok = Vec::new();
        for d in Peers::new(&shared.env).load().devices {
            if d.id == removed {
                continue;
            }
            let Some(id) = node_of(&d) else {
                continue;
            };
            let r: Result<(), Event> = self.node.block_on(async {
                let conn = self.node.connect_async(&id, crate::ALPN).await?;
                handshake_client(
                    &shared,
                    &conn,
                    &HelloOpts {
                        role: Role::Device,
                        qr_nonce: None,
                        pake: None,
                        expect_root_sha256: None,
                        expect_device_pubkey: None,
                    },
                )
                .await?;
                match proto::call(&conn, &Msg::Removed(removed)).await? {
                    Msg::Accept => Ok(()),
                    _ => Err(syn(1)),
                }
            });
            ok.push((d.id, r));
        }
        ok
    }

    /// 証明書の連なりと乱数への署名の相互の確かめ（つなぐ側。同期・相手・リンクで共通）。
    pub fn challenge(
        &self,
        conn: &iroh::endpoint::Connection,
        opts: &HelloOpts,
    ) -> Result<Verified, Event> {
        let shared = self.node.shared.clone();
        self.node
            .block_on(async { handshake_client(&shared, conn, opts).await })
    }
}

fn src_phrase_marker(opts: &HelloOpts) -> LinkSource {
    match &opts.pake {
        Some(pw) => match CodePhrase::parse(&String::from_utf8_lossy(pw)) {
            Ok(p) => LinkSource::Phrase(p),
            Err(_) => LinkSource::Qr(AppUrl::Import {
                path: std::path::PathBuf::new(),
            }),
        },
        None => LinkSource::Qr(AppUrl::Import {
            path: std::path::PathBuf::new(),
        }),
    }
}

/// `identity/` のファイル（連鎖の `history/` を除く）。
pub fn identity_files(env: &crate::SyncEnv) -> Result<Vec<(String, Vec<u8>)>, Event> {
    let dir = env.paths.data_dir().join("identity");
    let mut out = Vec::new();
    let mut stack = vec![dir.clone()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if p.is_dir() {
                if name != "history" {
                    stack.push(p);
                }
            } else if !(name.ends_with(".jsonl") || name.ends_with(".sig")) {
                let rel = p
                    .strip_prefix(&dir)
                    .map_err(|_| sto(6))?
                    .to_string_lossy()
                    .replace('\\', "/");
                out.push((rel, std::fs::read(&p).map_err(|_| sto(6))?));
            }
        }
    }
    Ok(out)
}

pub fn node_hex_of(id: &EndpointId) -> String {
    hex(id.as_bytes())
}
