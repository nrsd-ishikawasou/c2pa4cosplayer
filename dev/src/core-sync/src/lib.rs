// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! core-sync（業務）。dev/docs/jp/ブロック/core-sync.md の外側。決めは claude_plan/loop/core-sync/段1設計.md。
//! 下は core-common・core-store・core-net・core-identity・core-ref・core-work。

pub mod blobs;
pub mod codephrase;
pub mod contacts;
pub mod link;
pub mod lookup;
pub mod node;
pub mod peers;
pub mod proto;
pub mod server;
pub mod sync;
pub mod transfer;
pub mod wordlist;

#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::Arc;

use core_common::error::{Category, Event};
use core_identity::identity::IdentityStore;
use core_identity::keystore::Keystore;
use core_store::chain::Chain;
use core_store::paths::Paths;
use core_store::schema::Schema;
use core_store::settings::Settings;

pub(crate) fn syn(n: u16) -> Event {
    Event::new(Category::SYN, n)
}
pub(crate) fn sto(n: u16) -> Event {
    Event::new(Category::STO, n)
}

/// 手順の名前（第8章 5.4）。
pub const ALPN: &[u8] = b"c2pa4cosplayer/sync/1";
pub const SCHEMA_PEERS: &str = "nrsd.peers/1";
pub const SCHEMA_OUTBOX: &str = "nrsd.outbox/1";
/// 端末の上限（第8章 5.4）。
pub const MAX_DEVICES: usize = 5;
/// 1つのメッセージの上限（段1設計 11）。それより大きい物は blob。
pub const MAX_MESSAGE: usize = 16 * 1024 * 1024;
/// 合い言葉の記録の寿命（第8章 5.4。10分）。
pub const PHRASE_TTL_SECS: u64 = 600;
/// 相手の端末の控えを受ける場所と、相手へ渡す控えの置き場（段1設計 8）。
pub const PEER_BACKUPS_DIR: &str = "peer-backups";
pub const SYNC_OUT_DIR: &str = "sync-out";

/// 設定の鍵（第10章 10）。
pub mod keys {
    pub const USE_RELAY: &str = "device.sync.use_relay";
}

/// 参照情報の包みを渡す側（core-ref の `Fetcher::export_bundle`。app-client が結ぶ）。
pub type BundleExporter = Arc<dyn Fn() -> Result<Vec<u8>, Event> + Send + Sync>;

/// 本ブロックが呼ぶ下の部品（呼ぶ側 app-client が組む）。
pub struct SyncEnv {
    pub paths: Paths,
    pub chain: Arc<Chain>,
    pub schema: Arc<Schema>,
    pub identity: Arc<IdentityStore>,
    pub keystore: Arc<Keystore>,
    pub settings: Arc<Settings>,
    pub ref_store: Arc<core_ref::store::Store>,
    pub ref_export: Option<BundleExporter>,
    /// 参照情報の `relays.json` の URL（空なら iroh の既定の中継）。
    pub relays: Vec<String>,
    /// この端末の名前（G-20 の一覧に出す）。
    pub device_name: String,
    pub app_version: String,
    pub lookup: Arc<dyn lookup::AddressLookup>,
    pub directory: Arc<dyn codephrase::PhraseDirectory>,
}

impl SyncEnv {
    pub fn use_relay(&self) -> bool {
        self.settings
            .get(keys::USE_RELAY)
            .and_then(|v| v.as_bool())
            .unwrap_or(true)
    }
    pub fn templates(&self) -> core_work::templates::Templates {
        core_work::templates::Templates::new(self.paths.data_dir(), self.schema.clone())
    }
    pub fn sessions(&self) -> core_work::sessions::Sessions {
        core_work::sessions::Sessions::new(self.paths.data_dir(), self.schema.clone())
    }
    pub fn peers_path(&self) -> PathBuf {
        self.paths.data_dir().join("peers.json")
    }
    pub fn outbox_dir(&self) -> PathBuf {
        self.paths.state_dir().join("outbox")
    }
    pub fn inbox_templates_dir(&self) -> PathBuf {
        self.paths.data_dir().join("inbox").join("templates")
    }
    pub fn work_dir(&self) -> PathBuf {
        self.paths.cache_dir().join("sync-work")
    }
    pub fn device_id(&self) -> Result<core_common::ids::DeviceId, Event> {
        self.keystore.device_id()
    }
}

pub(crate) fn now() -> time::OffsetDateTime {
    time::OffsetDateTime::now_utc()
}
pub(crate) fn rfc3339(t: time::OffsetDateTime) -> String {
    t.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}
pub(crate) fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
pub(crate) fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}
pub(crate) fn sha256_hex(b: &[u8]) -> String {
    use sha2::Digest as _;
    hex(&sha2::Sha256::digest(b))
}
pub(crate) fn sha256_file(p: &std::path::Path) -> Option<String> {
    use sha2::Digest as _;
    use std::io::Read as _;
    let mut f = std::fs::File::open(p).ok()?;
    let mut h = sha2::Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Some(hex(&h.finalize()))
}
