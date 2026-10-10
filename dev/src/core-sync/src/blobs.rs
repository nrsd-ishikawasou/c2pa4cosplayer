// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 大きい物の転送（第8章 5.4：iroh-blobs。BLAKE3 で指し、途中から再開できる）。

use std::path::Path;

use core_common::error::Event;
use iroh::{Endpoint, EndpointAddr};
use iroh_blobs::api::Store;
use iroh_blobs::Hash;

use crate::proto::BlobRef;
use crate::syn;

/// ファイルを blob にして、相手に伝える参照を返す。
pub async fn add_file(store: &Store, path: &Path, name: &str) -> Result<BlobRef, Event> {
    let abs = std::path::absolute(path).map_err(|_| syn(7))?;
    let size = std::fs::metadata(&abs).map_err(|_| syn(7))?.len();
    let tag = store.blobs().add_path(&abs).await.map_err(|_| syn(7))?;
    Ok(BlobRef {
        path: name.to_string(),
        blake3: *tag.hash.as_bytes(),
        size,
    })
}

pub async fn add_bytes(store: &Store, bytes: Vec<u8>, name: &str) -> Result<BlobRef, Event> {
    let size = bytes.len() as u64;
    let tag = store.blobs().add_bytes(bytes).await.map_err(|_| syn(7))?;
    Ok(BlobRef {
        path: name.to_string(),
        blake3: *tag.hash.as_bytes(),
        size,
    })
}

/// 相手から取り（手元に無ければ）、`dest` に書き出す。切れたら SYN-007（次の接続で続きから）。
pub async fn fetch_to(
    endpoint: &Endpoint,
    store: &Store,
    peer: &EndpointAddr,
    blake3: &[u8; 32],
    dest: &Path,
) -> Result<(), Event> {
    let hash = Hash::from(*blake3);
    let have = store.blobs().has(hash).await.map_err(|_| syn(7))?;
    if !have {
        let conn = crate::node::connect_with(endpoint, peer, iroh_blobs::ALPN).await?;
        store.remote().fetch(conn, hash).await.map_err(|_| syn(7))?;
    }
    if let Some(p) = dest.parent() {
        std::fs::create_dir_all(p).map_err(|_| syn(7))?;
    }
    let abs = std::path::absolute(dest).map_err(|_| syn(7))?;
    store.blobs().export(hash, &abs).await.map_err(|_| syn(7))?;
    Ok(())
}
