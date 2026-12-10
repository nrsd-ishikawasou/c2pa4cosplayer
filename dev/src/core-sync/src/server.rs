// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 双方の確かめ（第8章 5.4 の相互の挑戦応答。段1設計 3・4・6）と、受け側の要求の処理。

use std::sync::Arc;

use core_common::error::{Category, Event};
use core_common::ids::{DeviceId, NoticeCode};
use core_identity::grants::{Grants, ImportResult};
use core_identity::identity::ReceivedIdentity;
use core_store::jws::{self, RecordSigner as _};
use core_store::transition::{open, transition_path, Transition, TransitionReason};
use iroh::endpoint::Connection;
use iroh::EndpointAddr;
use serde_json::Value;

use crate::codephrase::{confirm_mac, pake_finish, pake_start_with};
use crate::node::{decode_addr, encode_addr, Inbound, Shared};
use crate::peers::{Device, PeerDevice, Peers};
use crate::proto::{self, Msg, Role};
use crate::sync::{
    local_files, local_heads, local_sessions, local_tpls, merge_devices, place_blob, prepare_blob,
    rows_from,
};
use crate::{hex, now, rfc3339, root_fingerprint_hex, syn, unhex};

/// 名乗りの選択（つなぐ側）。
pub struct HelloOpts {
    pub role: Role,
    /// Link の QR の乱数（読んだ側）。
    pub qr_nonce: Option<[u8; 16]>,
    /// 合い言葉（SPAKE2 の秘密）。
    pub pake: Option<Vec<u8>>,
    /// 相手の個人のルートの指紋（相手の QR か peers.json から。段1設計 決め30）。
    pub expect_root_sha256: Option<String>,
    /// 相手の端末の公開鍵（新しい端末の QR から）。
    pub expect_device_pubkey: Option<[u8; 32]>,
}

/// 確かめの通った相手。
#[derive(Clone, Debug)]
pub struct Verified {
    pub role: Role,
    pub device_id: DeviceId,
    pub name: String,
    pub node_hex: String,
    pub root_cert: Option<Vec<u8>>,
    /// 相手の個人のルートの指紋（公開鍵の SHA-256 の16進。段1設計 決め30）。
    pub root_sha256: Option<String>,
    pub notice_code: Option<NoticeCode>,
    pub addr: EndpointAddr,
    /// 知っていた指紋から作り直しの宣言でたどって受け入れた時の、知っていた指紋（相手の記録を新しいルートに替える）。
    pub rotated_from: Option<String>,
}

/// 自分の作り直しの宣言（全端末の変更の履歴から。`Hello` と身元の名乗り合いで渡す）。
fn own_transitions(env: &crate::SyncEnv) -> Vec<Transition> {
    env.identity
        .root_transitions()
        .into_iter()
        .filter_map(|v| serde_json::from_value(v).ok())
        .collect()
}

/// 知っている指紋 `from` から相手のルート `root` まで、相手と自分の作り直しの宣言でたどれるか（段2設計 1。第2章 3.6）。
/// 道に漏れの疑いの作り直しがあれば AUT-014（自動では受け入れない）、道が無ければ SYN-002。
fn follow_transitions(
    shared: &Shared,
    from: &str,
    root: &[u8],
    theirs: &[Transition],
) -> Result<(), Event> {
    let from: core_common::Hash = unhex(from)
        .and_then(|b| b.try_into().ok())
        .ok_or_else(|| syn(2))?;
    let mut pool = theirs.to_vec();
    pool.extend(own_transitions(&shared.env));
    let path = transition_path(&from, &root.to_vec(), &pool).ok_or_else(|| syn(2))?;
    if path
        .iter()
        .any(|t| open(t).is_none_or(|(_, _, h)| h.reason == TransitionReason::SuspectedLeak))
    {
        return Err(Event::new(Category::AUT, 14));
    }
    Ok(())
}

fn random16() -> [u8; 16] {
    let mut n = [0u8; 16];
    getrandom::fill(&mut n).expect("random");
    n
}

fn my_hello(
    shared: &Shared,
    role: Role,
    nonce: [u8; 16],
    qr_nonce: Option<[u8; 16]>,
    pake: bool,
) -> Result<Msg, Event> {
    let env = &shared.env;
    let id = env.identity.current();
    let cert_chain = match (&id, role) {
        (Some(i), _) => vec![i.signing_cert.clone(), i.root_cert.clone()],
        (None, Role::Link) => vec![],
        (None, _) => return Err(syn(2)),
    };
    let name = match (role, &id) {
        (Role::Contact, Some(i)) => i.handle.clone(),
        _ => env.device_name.clone(),
    };
    let addr = {
        let a = shared.endpoint().addr();
        if a.is_empty() {
            crate::node::local_addr_of(shared.endpoint())
        } else {
            a
        }
    };
    Ok(Msg::Hello {
        role,
        device_id: env.device_id()?,
        name,
        app_version: env.app_version.clone(),
        cert_chain,
        nonce,
        qr_nonce,
        pake,
        addr: encode_addr(&addr),
        transitions: if id.is_some() {
            own_transitions(env)
        } else {
            Vec::new()
        },
    })
}

/// 身元の名乗り合い（段2設計 2）：今の個人のルート、署名用の証明書の通し番号、宣言。
pub(crate) fn my_identity_hello(env: &crate::SyncEnv) -> Result<Msg, Event> {
    let me = env.identity.current().ok_or_else(|| syn(2))?;
    Ok(Msg::IdentityHello {
        root_cert: me.root_cert,
        signing_serial: me.signing_serial,
        transitions: own_transitions(env),
    })
}

fn my_prove(shared: &Shared, their_nonce: &[u8; 16]) -> Msg {
    let jws = shared.env.identity.signer().sign(their_nonce).ok();
    Msg::Prove {
        jws,
        device_sig: shared.sign_with_device_key(their_nonce),
        device_pubkey: shared.device_pubkey(),
    }
}

struct Hello {
    role: Role,
    device_id: DeviceId,
    name: String,
    nonce: [u8; 16],
    qr_nonce: Option<[u8; 16]>,
    pake: bool,
    addr: EndpointAddr,
    transitions: Vec<Transition>,
}

fn read_hello(m: Msg, remote: &iroh::EndpointId) -> Result<Hello, Event> {
    match m {
        Msg::Hello {
            role,
            device_id,
            name,
            nonce,
            qr_nonce,
            pake,
            addr,
            transitions,
            ..
        } => Ok(Hello {
            role,
            device_id,
            name,
            nonce,
            qr_nonce,
            pake,
            addr: decode_addr(&addr).unwrap_or_else(|| EndpointAddr::new(*remote)),
            transitions,
        }),
        Msg::Reject(c) => Err(reject_code(&c)),
        _ => Err(syn(2)),
    }
}

/// 断りの文の番号を誤りに戻す（つなぐ側。リンクの鍵の受け渡しの断りも）。
pub(crate) fn reject_code_of(c: &str) -> Event {
    reject_code(c)
}

fn reject_code(c: &str) -> Event {
    match c {
        "SYN-003" => syn(3),
        "SYN-004" => syn(4),
        "SYN-005" => syn(5),
        "SYN-008" => syn(8),
        "AUT-014" => Event::new(Category::AUT, 14),
        _ => syn(2),
    }
}

/// 相手の証明を確かめる（段1設計 3）。端末の公開鍵は QUIC の相手の番号と同じでなければならない。
fn check_prove(
    shared: &Shared,
    remote: &iroh::EndpointId,
    hello: &Hello,
    prove: Msg,
    my_nonce: &[u8; 16],
    expect_root_sha256: Option<&str>,
    expect_device_pubkey: Option<&[u8; 32]>,
) -> Result<Verified, Event> {
    use ed25519_dalek::Verifier as _;
    let Msg::Prove {
        jws: j,
        device_sig,
        device_pubkey,
    } = prove
    else {
        return Err(syn(2));
    };
    if &device_pubkey != remote.as_bytes() {
        return Err(syn(2));
    }
    if let Some(e) = expect_device_pubkey {
        if e != &device_pubkey {
            return Err(syn(2));
        }
    }
    if DeviceId::from_pubkey(&device_pubkey) != hello.device_id {
        return Err(syn(2));
    }
    let vk = ed25519_dalek::VerifyingKey::from_bytes(&device_pubkey).map_err(|_| syn(2))?;
    let sig = ed25519_dalek::Signature::from_slice(&device_sig).map_err(|_| syn(2))?;
    vk.verify(my_nonce, &sig).map_err(|_| syn(2))?;
    let mut v = Verified {
        role: hello.role,
        device_id: hello.device_id,
        name: hello.name.clone(),
        node_hex: hex(&device_pubkey),
        root_cert: None,
        root_sha256: None,
        notice_code: None,
        addr: hello.addr.clone(),
        rotated_from: None,
    };
    match (hello.role, j) {
        (Role::Link, None) => {
            // 新しい端末（記録なし）。端末の鍵の署名だけ。
        }
        (_, Some(jws)) => {
            let header = jws::verify(&jws, my_nonce).map_err(|_| syn(2))?;
            let certs = jws::x5c_der(&header).map_err(|_| syn(2))?;
            let root = certs.get(1).cloned().ok_or_else(|| syn(2))?;
            // ルートは鍵で見る（延ばした証明書も同じ。段1設計 決め30）
            let fp = root_fingerprint_hex(&root).map_err(|_| syn(2))?;
            let nc = NoticeCode::from_spki_der(&jws::spki_der_of(&root).map_err(|_| syn(2))?);
            match hello.role {
                Role::Device => {
                    // 自分の今か過去のルートでなければ、自分の今のルートから相手の宣言でたどれるか（段2設計 1）
                    if shared.env.identity.is_own_root(&root).is_none() {
                        let me = shared.env.identity.current().ok_or_else(|| syn(2))?;
                        let from = root_fingerprint_hex(&me.root_cert).map_err(|_| syn(2))?;
                        follow_transitions(shared, &from, &root, &hello.transitions)?;
                    }
                }
                Role::Contact => {
                    // 知っている指紋と違えば、その指紋から相手の宣言でたどれるか（作り直した相手。DT1）
                    if let Some(e) = expect_root_sha256 {
                        if e != fp {
                            follow_transitions(shared, e, &root, &hello.transitions)?;
                            v.rotated_from = Some(e.to_string());
                        }
                    }
                }
                Role::Link => {}
            }
            v.root_cert = Some(root);
            v.root_sha256 = Some(fp);
            v.notice_code = Some(nc);
        }
        _ => return Err(syn(2)),
    }
    Ok(v)
}

/// 受け側で、知っている相手のどれかの指紋から作り直しの宣言でたどれる相手（作り直した確認済みの相手。DT1）。漏れの
/// 疑いの道は AUT-014 で断る。
fn rotated_peer(
    shared: &Shared,
    peers: &Peers<'_>,
    root: &[u8],
    theirs: &[Transition],
) -> Result<Option<crate::peers::Peer>, Event> {
    for p in peers.load().peers {
        match follow_transitions(shared, &p.root_sha256, root, theirs) {
            Ok(()) => return Ok(Some(p)),
            Err(e) if e.category == Category::AUT => return Err(e),
            Err(_) => continue,
        }
    }
    Ok(None)
}

/// つなぐ側の確かめ（1本の双方向ストリーム）。
pub async fn handshake_client(
    shared: &Shared,
    conn: &Connection,
    opts: &HelloOpts,
) -> Result<Verified, Event> {
    let remote = conn.remote_id();
    let (mut s, mut r) = conn.open_bi().await.map_err(|_| syn(1))?;
    let my_nonce = random16();
    let hello = my_hello(
        shared,
        opts.role,
        my_nonce,
        opts.qr_nonce,
        opts.pake.is_some(),
    )?;
    proto::send(&mut s, &hello).await?;
    let theirs = read_hello(proto::recv(&mut r).await?, &remote)?;
    if let Some(pw) = &opts.pake {
        let (state, msg) = pake_start_with(pw);
        proto::send(&mut s, &Msg::PakeShare(msg)).await?;
        let Msg::PakeShare(their_msg) = proto::recv(&mut r).await? else {
            return Err(syn(5));
        };
        let key = pake_finish(state, &their_msg)?;
        proto::send(&mut s, &Msg::PakeConfirm(confirm_mac(&key, b"initiator"))).await?;
        match proto::recv(&mut r).await? {
            Msg::PakeConfirm(m) if m == confirm_mac(&key, b"responder") => {}
            _ => return Err(syn(5)),
        }
    }
    proto::send(&mut s, &my_prove(shared, &theirs.nonce)).await?;
    let prove = proto::recv(&mut r).await?;
    let v = check_prove(
        shared,
        &remote,
        &theirs,
        prove,
        &my_nonce,
        opts.expect_root_sha256.as_deref(),
        opts.expect_device_pubkey.as_ref(),
    )?;
    match proto::recv(&mut r).await? {
        Msg::Accept => {}
        Msg::Reject(c) => return Err(reject_code(&c)),
        _ => return Err(syn(2)),
    }
    s.finish().map_err(|_| syn(1))?;
    Ok(v)
}

/// 受け側の確かめと受け入れの規則（段1設計 4・6・9）。
pub async fn handshake_server(shared: &Shared, conn: &Connection) -> Result<Verified, Event> {
    let remote = conn.remote_id();
    let (mut s, mut r) = conn.accept_bi().await.map_err(|_| syn(1))?;
    let theirs = read_hello(proto::recv(&mut r).await?, &remote)?;
    let my_nonce = random16();
    let link_wait = shared.link_wait.lock().unwrap().clone();
    let contact_wait = shared.contact_wait.lock().unwrap().clone();
    // 役割ごとの受け入れの前提
    let pre: Result<(), Event> = match theirs.role {
        Role::Link => {
            // 身元のある端末は新しい端末としてリンクされない（SYN-008。段2設計 3）
            if shared.env.identity.current().is_some() {
                Err(syn(8))
            } else if link_wait.is_none() {
                Err(syn(4))
            } else {
                Ok(())
            }
        }
        Role::Device | Role::Contact => {
            if shared.env.identity.current().is_none() {
                Err(syn(2))
            } else {
                Ok(())
            }
        }
    };
    if let Err(e) = pre {
        let _ = proto::send(&mut s, &Msg::Reject(e.number_text())).await;
        let _ = s.finish();
        return Err(e);
    }
    let hello = my_hello(shared, theirs.role, my_nonce, None, theirs.pake)?;
    proto::send(&mut s, &hello).await?;
    if theirs.pake {
        let pw = match theirs.role {
            Role::Link => link_wait.as_ref().and_then(|w| w.phrase.clone()),
            Role::Contact => contact_wait.as_ref().and_then(|w| w.phrase.clone()),
            Role::Device => None,
        };
        let Some(pw) = pw else {
            let _ = proto::send(&mut s, &Msg::Reject("SYN-005".into())).await;
            return Err(syn(5));
        };
        let Msg::PakeShare(their_msg) = proto::recv(&mut r).await? else {
            return Err(syn(5));
        };
        let (state, msg) = pake_start_with(&pw);
        proto::send(&mut s, &Msg::PakeShare(msg)).await?;
        let key = pake_finish(state, &their_msg)?;
        match proto::recv(&mut r).await? {
            Msg::PakeConfirm(m) if m == confirm_mac(&key, b"initiator") => {}
            _ => {
                let _ = proto::send(&mut s, &Msg::Reject("SYN-005".into())).await;
                return Err(syn(5));
            }
        }
        proto::send(&mut s, &Msg::PakeConfirm(confirm_mac(&key, b"responder"))).await?;
    } else if theirs.role == Role::Link {
        // QR の乱数で、読んだ相手であることを確かめる
        let ok = link_wait
            .as_ref()
            .is_some_and(|w| theirs.qr_nonce == Some(w.nonce));
        if !ok {
            let _ = proto::send(&mut s, &Msg::Reject("SYN-002".into())).await;
            return Err(syn(2));
        }
    }
    let prove = proto::recv(&mut r).await?;
    let v = match check_prove(shared, &remote, &theirs, prove, &my_nonce, None, None) {
        Ok(v) => v,
        Err(e) => {
            let _ = proto::send(&mut s, &Msg::Reject(e.number_text())).await;
            return Err(e);
        }
    };
    // 受け入れ
    let peers = Peers::new(&shared.env);
    let decision: Result<(), Event> = match v.role {
        Role::Link => {
            if v.root_cert.is_none() {
                Err(syn(2))
            } else {
                Ok(())
            }
        }
        Role::Device => {
            if peers.device_by_node(&v.node_hex).is_some() {
                Ok(())
            } else {
                Err(syn(4))
            }
        }
        Role::Contact => {
            let root = v.root_sha256.clone().unwrap_or_default();
            let root_der = v.root_cert.clone().unwrap_or_default();
            let dev = PeerDevice {
                id: v.device_id,
                node: v.node_hex.clone(),
            };
            // 相手はルート（指紋）で見る。知っている端末でも違うルートは同じ相手でない（第8章 2.1 の peers.json）
            if peers.peer_by_root(&root).is_some() {
                peers
                    .upsert_peer(
                        v.notice_code.clone().unwrap(),
                        &root,
                        &b64(&root_der),
                        "",
                        dev,
                    )
                    .map(|_| ())
            } else if let Some(p) =
                match rotated_peer(shared, &peers, &root_der, &theirs.transitions) {
                    Ok(p) => p,
                    Err(e) => {
                        let _ = proto::send(&mut s, &my_prove(shared, &theirs.nonce)).await;
                        let _ = proto::send(&mut s, &Msg::Reject(e.number_text())).await;
                        let _ = s.finish();
                        return Err(e);
                    }
                }
            {
                // 作り直した確認済みの相手：ルートと告知コードを新しい物に替え、呼ぶ側に知らせる（DT1）
                let updated = peers.replace_root(
                    &p.id,
                    v.notice_code.clone().unwrap(),
                    &root,
                    &b64(&root_der),
                    dev,
                )?;
                shared.push(Inbound::ContactRotated(updated));
                Ok(())
            } else if contact_wait.is_some() {
                let p = peers.upsert_peer(
                    v.notice_code.clone().unwrap(),
                    &root,
                    &b64(v.root_cert.as_deref().unwrap_or_default()),
                    &v.name,
                    dev,
                )?;
                shared.push(Inbound::ContactPending(p));
                *shared.contact_wait.lock().unwrap() = None;
                Ok(())
            } else {
                Err(syn(4))
            }
        }
    };
    match decision {
        Ok(()) => {
            proto::send(&mut s, &my_prove(shared, &theirs.nonce)).await?;
            proto::send(&mut s, &Msg::Accept).await?;
            s.finish().map_err(|_| syn(1))?;
            Ok(v)
        }
        Err(e) => {
            let _ = proto::send(&mut s, &my_prove(shared, &theirs.nonce)).await;
            let _ = proto::send(&mut s, &Msg::Reject(e.number_text())).await;
            let _ = s.finish();
            Err(e)
        }
    }
}

pub(crate) fn b64(b: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(b)
}
pub(crate) fn unb64(s: &str) -> Option<Vec<u8>> {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.decode(s).ok()
}

/// 受け側の本体：確かめ → 要求ごとに応答。
pub async fn serve(shared: Arc<Shared>, conn: Connection) {
    let v = match handshake_server(&shared, &conn).await {
        Ok(v) => v,
        Err(e) => {
            tracing::info!(error_number = %e.number_text(), "connection refused");
            // 断りの文が相手に届いてから閉じる（相手が閉じるのを3秒まで待つ）
            let _ = tokio::time::timeout(std::time::Duration::from_secs(3), conn.closed()).await;
            conn.close(1u32.into(), e.number_text().as_bytes());
            return;
        }
    };
    loop {
        let Ok((mut s, mut r)) = conn.accept_bi().await else {
            break;
        };
        let Ok(req) = proto::recv(&mut r).await else {
            break;
        };
        let reply = handle(&shared, &v, req).await;
        if proto::send(&mut s, &reply).await.is_err() {
            break;
        }
        let _ = s.finish();
    }
    if v.role == Role::Device {
        let _ = Peers::new(&shared.env).touch_synced(v.device_id);
    }
}

async fn handle(shared: &Arc<Shared>, v: &Verified, req: Msg) -> Msg {
    match handle_inner(shared, v, req).await {
        Ok(m) => m,
        Err(e) => Msg::Reject(e.number_text()),
    }
}

async fn handle_inner(shared: &Arc<Shared>, v: &Verified, req: Msg) -> Result<Msg, Event> {
    let env = &shared.env;
    match (v.role, req) {
        (Role::Link, Msg::Keys(r)) => {
            receive_keys(shared, v, &r)?;
            Ok(Msg::Accept)
        }
        // 身元の名乗り合い（段2設計 2）。鍵を渡すのは自分の端末どうしだけ
        (Role::Device, Msg::IdentityHello { .. }) => my_identity_hello(env),
        (Role::Device, Msg::WantIdentity) => Ok(Msg::Identity(env.identity.export_received()?)),
        (Role::Device, Msg::Heads(_)) => Ok(Msg::Heads(local_heads(env))),
        (Role::Device, Msg::WantRows { stream, from_seq }) => Ok(Msg::Rows {
            rows: rows_from(env, &stream, from_seq)?,
            stream,
        }),
        (Role::Device, Msg::Rows { stream, rows }) => {
            let parsed: Vec<core_store::chain::Row> = rows
                .iter()
                .filter_map(|b| serde_json::from_slice(b).ok())
                .collect();
            let rep = env.chain.merge_rows(&stream, parsed)?;
            Ok(Msg::RowsResult {
                added: rep.added,
                conflicts: rep.conflicts.len() as u32,
                rejected: rep.rejected.len() as u32,
            })
        }
        (Role::Device, Msg::Files(_)) => Ok(Msg::Files(local_files(env, Some(v.device_id)))),
        (Role::Device, Msg::WantFiles(names)) => {
            let mut out = Vec::new();
            for n in names {
                if let Ok(b) = prepare_blob(shared, &n, v.device_id).await {
                    out.push(b);
                }
            }
            Ok(Msg::Blobs(out))
        }
        (Role::Device | Role::Contact, Msg::Blobs(refs)) => {
            let mut got = Vec::new();
            for b in refs {
                if place_blob(shared, v, &b).await.is_ok() {
                    got.push(b.path);
                }
            }
            Ok(Msg::Received(got))
        }
        (Role::Device, Msg::Tpls(_)) => Ok(Msg::Tpls(local_tpls(env))),
        (Role::Device, Msg::Sessions(_)) => Ok(Msg::Sessions(local_sessions(env))),
        (Role::Device, Msg::Devices(theirs)) => {
            let mine = merge_devices(shared, &theirs)?;
            Ok(Msg::Devices(mine))
        }
        (Role::Device, Msg::Settings(bytes)) => {
            let remote: std::collections::BTreeMap<String, core_store::settings::SettingEntry> =
                serde_json::from_slice(&bytes).map_err(|_| syn(1))?;
            env.settings.merge_remote(remote)?;
            Ok(Msg::Settings(
                serde_json::to_vec(&env.settings.all()).map_err(|_| syn(1))?,
            ))
        }
        (Role::Device, Msg::Removed(id)) => {
            Peers::new(env).remove_device(id)?;
            shared.push(Inbound::Removed(id));
            Ok(Msg::Accept)
        }
        // 参照情報の版（確認済みの相手とも。段2設計 8。取り込みの検証は core-ref）
        (Role::Device | Role::Contact, Msg::BundleOffer(_)) => {
            Ok(Msg::BundleOffer(env.ref_store.current_version()))
        }
        (Role::Contact, Msg::WantFiles(names)) => {
            let mut out = Vec::new();
            for n in names.iter().filter(|n| n.starts_with("bundle:")) {
                if let Ok(b) = prepare_blob(shared, n, v.device_id).await {
                    out.push(b);
                }
            }
            Ok(Msg::Blobs(out))
        }
        (Role::Contact, Msg::Doc(bytes)) => {
            let r = Grants::new(&env.identity).import(&bytes)?;
            let (ok, code) = match &r {
                ImportResult::Imported(_)
                | ImportResult::OutOfTerm(_)
                | ImportResult::SuspectedLeakCode(_) => (true, None),
                ImportResult::NotForMe => (false, Some("AUT-008".to_string())),
                ImportResult::Invalid(e) => (false, Some(e.number_text())),
            };
            shared.push(Inbound::Document(Box::new(r)));
            Ok(Msg::DocResult { ok, code })
        }
        (_, Msg::Done) => Ok(Msg::Done),
        _ => Err(syn(1)),
    }
}

/// 新しい端末：受けた身元を core-identity の `adopt_initial` で入れる（形を確かめて B-024 で書き、受けたルートが確かめで
/// 通った相手のルートと同じ鍵の事を見る。段1設計 決め16、段2設計 3。第8章 5.4「新しい端末は鍵保管に入れる」）。
fn receive_keys(shared: &Shared, v: &Verified, r: &ReceivedIdentity) -> Result<(), Event> {
    let env = &shared.env;
    let root = v.root_cert.as_deref().ok_or_else(|| syn(2))?;
    env.identity.adopt_initial(r, root)?;
    let d = Device {
        id: v.device_id,
        node: v.node_hex.clone(),
        name: v.name.clone(),
        linked_at: rfc3339(now()),
        last_synced: None,
    };
    Peers::new(env).add_device(d.clone())?;
    *shared.link_wait.lock().unwrap() = None;
    shared.push(Inbound::Linked(d));
    Ok(())
}

#[allow(dead_code)]
fn _value_type(_: &Value) {}
