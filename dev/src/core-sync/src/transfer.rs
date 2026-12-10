// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-262・B-263：確認済みの相手への書類・テンプレートの直接の受け渡し（第2章 5.5。段1設計 7）。届くまで待ち行列（`state/outbox/`）。

use std::path::{Path, PathBuf};

use core_common::error::Event;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::blobs::add_file;
use crate::node::Node;
use crate::peers::{Peer, PeerState, Peers};
use crate::proto::{self, Msg, Role};
use crate::server::{handshake_client, HelloOpts};
use crate::{now, rfc3339, sha256_hex, sto, syn, SCHEMA_OUTBOX};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "lowercase")]
pub enum TransferKind {
    Document,
    Template,
}

/// 待ち行列の1件（`nrsd.outbox/1`）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Queued {
    pub schema: String,
    pub to: Uuid,
    pub kind: TransferKind,
    pub sha256: String,
    pub created_at: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(type = Option<core_common::specta::Unknown>))]
    pub body: Option<Value>,
    /// テンプレートのファイル（待ち行列の中の名前）。
    #[serde(default)]
    pub file: Option<String>,
    #[serde(skip)]
    pub path: PathBuf,
}

pub struct Transfer<'a> {
    pub node: &'a Node,
}

impl<'a> Transfer<'a> {
    pub fn new(node: &'a Node) -> Transfer<'a> {
        Transfer { node }
    }

    fn dir_of(&self, peer: &Uuid) -> PathBuf {
        self.node.shared.env.outbox_dir().join(peer.to_string())
    }

    fn put(&self, q: &Queued) -> Result<Queued, Event> {
        let env = &self.node.shared.env;
        let v = serde_json::to_value(q).map_err(|_| sto(2))?;
        env.schema.validate(SCHEMA_OUTBOX, &v)?;
        let dir = self.dir_of(&q.to);
        std::fs::create_dir_all(&dir).map_err(|_| sto(6))?;
        let path = dir.join(format!("{}.json", Uuid::now_v7()));
        // 記録の書き口（形・最新の版・読み取り専用の間は書かない。core-store の段1設計 決め17。2026-12-10 に検証の無い道から移した）
        env.schema.write_record(&path, SCHEMA_OUTBOX, &v)?;
        let mut q = q.clone();
        q.path = path;
        Ok(q)
    }

    fn confirmed(&self, peer: &Uuid) -> Result<Peer, Event> {
        let p = Peers::new(&self.node.shared.env)
            .peer_by_id(peer)
            .ok_or_else(|| syn(4))?;
        if p.state != PeerState::Confirmed {
            return Err(syn(4));
        }
        Ok(p)
    }

    /// 書類（承認書・取り消し書・共同の権利の書面・更新の書類の JSON）を積む。相手が確認済みでなければ SYN-004。
    pub fn send_document(&self, peer: &Uuid, doc: &Value) -> Result<Queued, Event> {
        self.confirmed(peer)?;
        let bytes = serde_json::to_vec(doc).map_err(|_| sto(2))?;
        self.put(&Queued {
            schema: SCHEMA_OUTBOX.into(),
            to: *peer,
            kind: TransferKind::Document,
            sha256: sha256_hex(&bytes),
            created_at: rfc3339(now()),
            body: Some(doc.clone()),
            file: None,
            path: PathBuf::new(),
        })
    }

    /// `.nrsdtpl` を積む（待ち行列に写す）。
    pub fn send_template(&self, peer: &Uuid, tpl: &Path) -> Result<Queued, Event> {
        self.confirmed(peer)?;
        let bytes = std::fs::read(tpl).map_err(|_| sto(6))?;
        let dir = self.dir_of(peer);
        std::fs::create_dir_all(&dir).map_err(|_| sto(6))?;
        let name = format!(
            "{}.nrsdtpl",
            core_common::ids::misc::sanitize_filename(
                &tpl.file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "template".into())
            )
        );
        // 待ち行列の写しは置き換えで書く（途中で落ちても半端な写しを残さない。段2設計 6）
        core_common::atomic::replace_file(&dir.join(&name), &bytes).map_err(|_| sto(6))?;
        self.put(&Queued {
            schema: SCHEMA_OUTBOX.into(),
            to: *peer,
            kind: TransferKind::Template,
            sha256: sha256_hex(&bytes),
            created_at: rfc3339(now()),
            body: None,
            file: Some(name),
            path: PathBuf::new(),
        })
    }

    pub fn outbox(&self) -> Vec<Queued> {
        let mut out = Vec::new();
        let Ok(rd) = std::fs::read_dir(self.node.shared.env.outbox_dir()) else {
            return out;
        };
        for d in rd.flatten() {
            let Ok(files) = std::fs::read_dir(d.path()) else {
                continue;
            };
            for f in files.flatten() {
                let p = f.path();
                if p.extension().is_some_and(|e| e == "json") {
                    if let Ok(text) = std::fs::read_to_string(&p) {
                        if let Ok(mut q) = serde_json::from_str::<Queued>(&text) {
                            q.path = p;
                            out.push(q);
                        }
                    }
                }
            }
        }
        out.sort_by(|a, b| a.created_at.cmp(&b.created_at));
        out
    }

    /// つながる相手に待ち行列を送る。戻りは届いた数。相手の端末のどれかに届けばよい。
    pub fn flush(&self) -> u32 {
        let mut sent = 0u32;
        let queued = self.outbox();
        let peers = Peers::new(&self.node.shared.env);
        let mut by_peer: std::collections::BTreeMap<Uuid, Vec<Queued>> = Default::default();
        for q in queued {
            by_peer.entry(q.to).or_default().push(q);
        }
        for (peer_id, items) in by_peer {
            let Some(peer) = peers.peer_by_id(&peer_id) else {
                continue;
            };
            if peer.state != PeerState::Confirmed {
                continue;
            }
            match self.deliver(&peer, &items) {
                Ok(n) => sent += n,
                Err(e) => tracing::info!(error_number = %e.number_text(), "outbox not delivered"),
            }
        }
        sent
    }

    fn deliver(&self, peer: &Peer, items: &[Queued]) -> Result<u32, Event> {
        let shared = self.node.shared.clone();
        let mut last_err = syn(1);
        for d in &peer.devices {
            let Some(id) = crate::unhex(&d.node)
                .and_then(|b| <[u8; 32]>::try_from(b).ok())
                .and_then(|b| iroh::EndpointId::from_bytes(&b).ok())
            else {
                continue;
            };
            let r: Result<u32, Event> = self.node.block_on(async {
                let conn = self.node.connect_async(&id, crate::ALPN).await?;
                let v = handshake_client(
                    &shared,
                    &conn,
                    &HelloOpts {
                        role: Role::Contact,
                        qr_nonce: None,
                        pake: None,
                        expect_root_sha256: Some(peer.root_sha256.clone()),
                        expect_device_pubkey: None,
                    },
                )
                .await?;
                // 相手が鍵を作り直し、宣言でたどれた：記録のルートを新しい物に替えて知らせる（段2設計 1、DT1）
                if v.rotated_from.is_some() {
                    if let (Some(nc), Some(fp), Some(root)) =
                        (v.notice_code.clone(), v.root_sha256.clone(), v.root_cert.clone())
                    {
                        let updated = Peers::new(&shared.env).replace_root(
                            &peer.id,
                            nc,
                            &fp,
                            &crate::server::b64(&root),
                            crate::peers::PeerDevice {
                                id: v.device_id,
                                node: v.node_hex.clone(),
                            },
                        )?;
                        shared.push(crate::node::Inbound::ContactRotated(updated));
                    }
                }
                let mut n = 0u32;
                for q in items {
                    let ok = match q.kind {
                        TransferKind::Document => {
                            let bytes = serde_json::to_vec(q.body.as_ref().unwrap_or(&Value::Null))
                                .map_err(|_| sto(2))?;
                            match proto::call(&conn, &Msg::Doc(bytes)).await? {
                                Msg::DocResult { ok, code } => {
                                    if !ok {
                                        tracing::info!(code = ?code, "document refused by peer");
                                    }
                                    // 相手が受け付けなかった書類は列から外す（送り直しても同じ）
                                    true
                                }
                                _ => false,
                            }
                        }
                        TransferKind::Template => {
                            let Some(name) = &q.file else {
                                continue;
                            };
                            let p = q.path.parent().unwrap().join(name);
                            let b = add_file(&shared.store, &p, &format!("tpl:{name}")).await?;
                            matches!(proto::call(&conn, &Msg::Blobs(vec![b])).await?, Msg::Received(r) if !r.is_empty())
                        }
                    };
                    if ok {
                        let _ = std::fs::remove_file(&q.path);
                        if let Some(name) = &q.file {
                            let _ = std::fs::remove_file(q.path.parent().unwrap().join(name));
                        }
                        n += 1;
                    }
                }
                // 参照情報の版を名乗り合い、相手が新しければ包みを受ける（端末どうしと同じ。取り込みの検証は core-ref。
                // 段2設計 8）。失敗は書類の受け渡しの結果にしない
                if let Err(e) = exchange_bundle(&shared, &conn, &v).await {
                    tracing::info!(error_number = %e.number_text(), "reference bundle not exchanged with peer");
                }
                let _ = proto::call(&conn, &Msg::Done).await;
                conn.close(0u32.into(), b"done");
                Ok(n)
            });
            match r {
                Ok(n) => return Ok(n),
                Err(e) => last_err = e,
            }
        }
        Err(last_err)
    }
}

/// 確認済みの相手と参照情報の版を名乗り合い、相手が新しければ包みを求めて受ける（段2設計 8）。置くのは core-sync の
/// `place_blob`（`bundle:` は呼ぶ側の core-ref の取り込みが検証する）。
async fn exchange_bundle(
    shared: &std::sync::Arc<crate::node::Shared>,
    conn: &iroh::endpoint::Connection,
    v: &crate::server::Verified,
) -> Result<(), Event> {
    let my_v = shared.env.ref_store.current_version();
    let Msg::BundleOffer(their_v) = proto::call(conn, &Msg::BundleOffer(my_v)).await? else {
        return Err(syn(1));
    };
    if their_v <= my_v {
        return Ok(());
    }
    let Msg::Blobs(refs) =
        proto::call(conn, &Msg::WantFiles(vec![format!("bundle:{their_v}")])).await?
    else {
        return Err(syn(1));
    };
    for b in refs.iter().filter(|b| b.path.starts_with("bundle:")) {
        crate::sync::place_blob(shared, v, b).await?;
    }
    Ok(())
}
