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
use crate::{now, rfc3339, syn, MAX_DEVICES};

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

    /// 身元のある端末は新しい端末としてリンクを待たない（SYN-008。段2設計 3）。
    fn ensure_new_device(&self) -> Result<(), Event> {
        if self.node.shared.env.identity.current().is_some() {
            return Err(syn(8));
        }
        Ok(())
    }

    /// 新しい端末に出す QR（第1章 10.10 の `link`）。読まれるまで待つ。
    pub fn link_qr(&self) -> Result<AppUrl, Event> {
        self.ensure_new_device()?;
        let mut nonce = [0u8; 16];
        getrandom::fill(&mut nonce).expect("random");
        *self.node.shared.link_wait.lock().unwrap() = Some(LinkWait {
            nonce,
            phrase: None,
        });
        self.node.publish();
        Ok(AppUrl::Link {
            device_pubkey: self.node.shared.device_pubkey(),
            nonce,
        })
    }

    /// 新しい端末が出す合い言葉（QR を見せ合えない時）。
    pub fn link_phrase(&self) -> Result<CodePhrase, Event> {
        self.ensure_new_device()?;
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
        // 今の身元（鍵、証明書、身元の記録、宣言）。受け側は core-identity の `adopt_initial` で入れる（段2設計 3）
        let mine = env.identity.export_received()?;
        let v: Verified = self.node.block_on(async {
            let conn = self.node.connect_async(&target, crate::ALPN).await?;
            let v = handshake_client(&shared, &conn, &opts).await?;
            let reply = proto::call(&conn, &Msg::Keys(mine)).await?;
            match reply {
                Msg::Accept => {}
                Msg::Reject(c) => return Err(crate::server::reject_code_of(&c)),
                _ => return Err(syn(2)),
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
            // つなぎ先の読めない端末も届かなかった物として返す（消す側が利用者に示す。段1設計 決め34）
            let Some(id) = node_of(&d) else {
                ok.push((d.id, Err(syn(1))));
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
