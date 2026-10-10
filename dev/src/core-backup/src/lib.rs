// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! core-backup（業務）。dev/docs/jp/ブロック/core-backup.md の外側。決めは claude_plan/loop/core-backup/段1設計.md。
//! 下は core-common・core-store・core-hash・core-identity・core-image・core-render・core-work・core-sign。

pub mod container;
pub mod destinations;
pub mod kit;
pub mod manifest;
pub mod passphrase;
pub mod reader;
pub mod recovery;
pub mod scheduler;
pub mod writer;

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_common::error::{Category, Event};
use core_identity::identity::IdentityStore;
use core_identity::keystore::Keystore;
use core_store::chain::Chain;
use core_store::paths::Paths;
use core_store::schema::Schema;
use core_store::settings::Settings;
use core_store::work_index::WorkIndex;

pub(crate) fn bak(n: u16) -> Event {
    Event::new(Category::BAK, n)
}
pub(crate) fn sto(n: u16) -> Event {
    Event::new(Category::STO, n)
}

pub const SCHEMA_MANIFEST: &str = "nrsd.backup/1";
pub const SCHEMA_PROGRESS: &str = "nrsd.backup_progress/1";
/// 拡張子（第8章 5.1）。
pub const EXT: &str = "nrsdbak";
/// scrypt の強さ（age の公式の既定。第8章 5.1）と、受け付ける上限（5.3 の2）。
pub const SCRYPT_LOG_N: u8 = 18;
pub const SCRYPT_MAX_LOG_N: u8 = 22;
/// 自動の控えの間隔（第8章 5.5。初期値）。
pub const INTERVAL_SECS: i64 = 3600;
/// 置き場が届かない知らせ（5.5。初期値）。
pub const UNREACHABLE_NOTICE_DAYS: i64 = 7;
/// まとめ直しと月1の確かめ（5.5・5.6。初期値）。
pub const MONTHLY_DAYS: i64 = 30;

/// 設定の鍵（第10章 10）。
pub mod keys {
    pub const RECOVERY_PUBLIC: &str = "backup.recovery_public_key";
    pub const INCLUDE_ORIGINALS: &str = "backup.include_originals";
    pub const RECOVERY_WRAPPED: &str = "device.backup.recovery_wrapped";
    pub const DESTINATIONS: &str = "device.backup.destinations";
    pub const LAST_BACKUP_AT: &str = "device.backup.last_backup_at";
    pub const LAST_REACHABLE_AT: &str = "device.backup.last_reachable_at";
    pub const LAST_VERIFIED: &str = "device.backup.last_verified";
    pub const LAST_CONSOLIDATED: &str = "device.backup.last_consolidated_at";
    pub const HAS_KIT: &str = "device.backup.has_kit";
    pub const TSA_ACCOUNTS: &str = "device.registration.tsa_accounts";
    /// 鍵保管の項目の名前（回復の鍵の秘密鍵）。
    pub const KEYSTORE_RECOVERY: &str = "backup-recovery-key";
}

/// 本ブロックが呼ぶ下の部品（呼ぶ側 app-client が組む）。
pub struct BackupEnv {
    pub paths: Paths,
    pub chain: Arc<Chain>,
    pub schema: Arc<Schema>,
    pub identity: Arc<IdentityStore>,
    pub keystore: Arc<Keystore>,
    pub settings: Arc<Settings>,
    pub work_index: Arc<WorkIndex>,
    pub app_version: String,
    /// 同梱の素材（合言葉の一覧 `passwords/common.txt`、フォント）。
    pub assets_dir: PathBuf,
}

impl BackupEnv {
    pub fn work_dir(&self) -> PathBuf {
        self.paths.cache_dir().join("backup-work")
    }
    pub fn state_dir_for(&self, dest_id: &str) -> PathBuf {
        self.paths.state_dir().join("backup").join(dest_id)
    }
    pub fn progress_path(&self) -> PathBuf {
        self.paths.state_dir().join("backup-progress.json")
    }
}

pub(crate) fn now() -> time::OffsetDateTime {
    time::OffsetDateTime::now_utc()
}
pub(crate) fn rfc3339(t: time::OffsetDateTime) -> String {
    t.replace_nanosecond(0)
        .unwrap_or(t)
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}
pub(crate) fn parse_rfc3339(s: &str) -> Option<time::OffsetDateTime> {
    time::OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339).ok()
}
pub(crate) fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
pub(crate) fn sha256_file_hex(p: &Path) -> Result<String, Event> {
    core_hash::sha256::sha256_file(p)
        .map(|h| hex(&h))
        .map_err(|_| sto(7))
}
