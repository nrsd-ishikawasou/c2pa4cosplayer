// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 線上の形（第8章 5.4：CBOR。段1設計 3）。各メッセージは長さ（u32 BE）＋ CBOR。

use core_common::error::Event;
use core_common::ids::DeviceId;
use core_identity::identity::ReceivedIdentity;
use core_store::jws::Jws;
use core_store::transition::Transition;
use iroh::endpoint::{RecvStream, SendStream};
use serde::{Deserialize, Serialize};

use crate::{syn, MAX_MESSAGE};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    /// 同じ個人のルートの端末どうし。
    Device,
    /// 確認済み（または追加中）の相手。
    Contact,
    /// 新しい端末のリンク（鍵の受け渡し）。
    Link,
}

/// 連鎖の先端（stream ごと）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeadInfo {
    pub stream: String,
    pub seq: u64,
    pub last_sha256: String,
}

/// 同期するファイル（データの場所からの相対パス）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileInfo {
    pub path: String,
    pub sha256: String,
    pub size: u64,
}

/// blob（iroh-blobs。BLAKE3）で受け取る物。`path` は種類つきの名前：`file:<相対パス>`、`backup:<名前>`、`tpl:<id>`、`session:<id>`、`bundle:<版>`。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlobRef {
    pub path: String,
    pub blake3: [u8; 32],
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TplInfo {
    pub id: String,
    pub version: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionInfo {
    pub id: String,
    pub updated_at: String,
    pub save_seq: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Msg {
    /// 名乗り。`addr` は iroh の `EndpointAddr` の CBOR（相手が blob を取りに来るため）。
    Hello {
        role: Role,
        device_id: DeviceId,
        name: String,
        app_version: String,
        /// `[署名用, 個人のルート]` の DER。新しい端末（Link の待つ側）は空。
        cert_chain: Vec<Vec<u8>>,
        nonce: [u8; 16],
        /// Link の QR の乱数（読んだ側が示す）。
        qr_nonce: Option<[u8; 16]>,
        /// 合い言葉（SPAKE2）を使うか。
        pake: bool,
        addr: Vec<u8>,
        /// 送る側の作り直しの宣言（全端末の変更の履歴から。相手が自分の古いルートからたどる。段2設計 1）。
        transitions: Vec<Transition>,
    },
    /// 相手の乱数への証明。`jws` は core-store の JWS（`x5c` つき）、`device_sig` は端末の鍵（Ed25519）の署名。
    Prove {
        jws: Option<Jws>,
        device_sig: Vec<u8>,
        device_pubkey: [u8; 32],
    },
    /// SPAKE2 の1回目の値（互いに送る）。
    PakeShare(Vec<u8>),
    PakeConfirm([u8; 32]),
    Accept,
    Reject(String),
    /// リンク：送る側の今の身元（鍵、証明書、身元の記録、宣言。core-identity の `export_received`。段2設計 3）。
    Keys(ReceivedIdentity),
    /// 身元の名乗り合い（行を揃えた後。段2設計 2）：今の個人のルート、署名用の証明書の通し番号、作り直しの宣言。
    IdentityHello {
        root_cert: Vec<u8>,
        signing_serial: String,
        transitions: Vec<Transition>,
    },
    /// 相手の身元が新しい時に求める（同期を始めた側だけ）。
    WantIdentity,
    Identity(ReceivedIdentity),
    Heads(Vec<HeadInfo>),
    WantRows {
        stream: String,
        from_seq: u64,
    },
    /// 行は保存したバイト列そのまま（JSON）。
    Rows {
        stream: String,
        rows: Vec<Vec<u8>>,
    },
    RowsResult {
        added: u32,
        conflicts: u32,
        rejected: u32,
    },
    Files(Vec<FileInfo>),
    /// 相手に blob として用意してほしいパス。
    WantFiles(Vec<String>),
    /// 用意した blob（取りに来てよい）。
    Blobs(Vec<BlobRef>),
    /// 受け取った（取り込んだ）パス。
    Received(Vec<String>),
    Tpls(Vec<TplInfo>),
    Sessions(Vec<SessionInfo>),
    /// リンクした端末の一覧（同じルートの端末どうしで足りない端末を知る）。
    Devices(Vec<crate::peers::Device>),
    /// 設定（`nrsd.settings/1` の項目の JSON）。
    Settings(Vec<u8>),
    /// 書類（承認書等の JSON）。
    Doc(Vec<u8>),
    DocResult {
        ok: bool,
        code: Option<String>,
    },
    Removed(DeviceId),
    /// 参照情報の版を名乗る（応答は相手の版）。
    BundleOffer(u32),
    Done,
}

pub fn encode(m: &Msg) -> Result<Vec<u8>, Event> {
    let mut v = Vec::new();
    ciborium::into_writer(m, &mut v).map_err(|_| syn(1))?;
    Ok(v)
}
pub fn decode(b: &[u8]) -> Result<Msg, Event> {
    ciborium::from_reader(b).map_err(|_| syn(1))
}

pub async fn send(s: &mut SendStream, m: &Msg) -> Result<(), Event> {
    let body = encode(m)?;
    if body.len() > MAX_MESSAGE {
        return Err(syn(1));
    }
    let len = (body.len() as u32).to_be_bytes();
    s.write_all(&len).await.map_err(|_| syn(1))?;
    s.write_all(&body).await.map_err(|_| syn(1))?;
    Ok(())
}

pub async fn recv(r: &mut RecvStream) -> Result<Msg, Event> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len).await.map_err(|_| syn(1))?;
    let n = u32::from_be_bytes(len) as usize;
    if n > MAX_MESSAGE {
        return Err(syn(1));
    }
    let mut body = vec![0u8; n];
    r.read_exact(&mut body).await.map_err(|_| syn(1))?;
    decode(&body)
}

/// 1本の双方向ストリームで「要求 → 応答」。
pub async fn call(conn: &iroh::endpoint::Connection, m: &Msg) -> Result<Msg, Event> {
    let (mut s, mut r) = conn.open_bi().await.map_err(|_| syn(1))?;
    send(&mut s, m).await?;
    s.finish().map_err(|_| syn(1))?;
    let reply = recv(&mut r).await?;
    Ok(reply)
}
