// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! core-backup：控えの作成・戻し・置き場・自動の控え・緊急キット（第8章 5。段1設計・段2設計）。

pub mod container;
pub mod destinations;
pub mod job;
pub mod kit;
pub mod manifest;
pub mod passphrase;
pub mod reader;
pub mod recovery;
#[cfg(any(windows, target_os = "macos"))]
mod removable;
pub mod scheduler;
pub mod writer;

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
use core_store::work_index::WorkIndex;
use serde_json::Value;

pub(crate) fn bak(n: u16) -> Event {
    Event::new(Category::BAK, n)
}
pub(crate) fn sto(n: u16) -> Event {
    Event::new(Category::STO, n)
}

pub const SCHEMA_MANIFEST: &str = "nrsd.backup/1";
pub const SCHEMA_PROGRESS: &str = "nrsd.backup_progress/1";
pub const SCHEMA_DEST_STATE: &str = "nrsd.backup_dest_state/1";
pub const EXT: &str = "nrsdbak";
pub const SCRYPT_LOG_N: u8 = 18;
pub const SCRYPT_MAX_LOG_N: u8 = 22;
pub const INTERVAL_SECS: i64 = 3600;
/// 控えが最新になってからこの日数で知らせる（第8章 5.5。段1設計 決め30）。
pub const STALE_NOTICE_DAYS: i64 = 7;
pub const MONTHLY_DAYS: i64 = 30;
/// 中の ZIP の件数の上限（段2設計 4）。
pub const MAX_ENTRIES: u32 = 2_000_000;
/// 展開の一時の場所に残す余裕（段2設計 6 の4）。
pub const STAGE_MARGIN: u64 = 1 << 30;

pub mod keys {
    /// 端末に依らない（第10章 10 の保存の規則）。
    pub const RECOVERY_PUBLIC: &str = "backup.recovery_public_key";
    pub const INCLUDE_ORIGINALS: &str = "backup.include_originals";
    /// 合言葉で包んだ回復の鍵の秘密鍵（base64。どの端末の控えにも同じ物を添える。段1設計 決め33）。
    pub const RECOVERY_WRAPPED: &str = "backup.recovery_wrapped";
    /// 緊急キットを印刷したか（合言葉の下限の8字。第8章 5.2 の1。段1設計 決め36）。
    pub const HAS_KIT: &str = "backup.has_kit";
    /// 端末ごと。
    pub const DESTINATIONS: &str = "device.backup.destinations";
    /// 控えが最新になった日時（書いた、または変わった物が無いと確かめた。段1設計 決め29）。
    pub const LAST_BACKUP_AT: &str = "device.backup.last_backup_at";
    /// 最後の失敗（`{number, at}`。段1設計 決め30）。
    pub const LAST_ERROR: &str = "device.backup.last_error";
    pub const LAST_VERIFIED: &str = "device.backup.last_verified";
    pub const LAST_CONSOLIDATED: &str = "device.backup.last_consolidated_at";
    pub const TSA_ACCOUNTS: &str = "device.registration.tsa_accounts";
    /// 控えの帳簿（設定の中の控え自身の記録）。変わったかの判定から除く（段2設計 1）。
    pub const BOOKKEEPING_PREFIX: &str = "device.backup.";
    /// 鍵保管の項目の名前（回復の鍵の秘密鍵）。
    pub const KEYSTORE_RECOVERY: &str = "backup-recovery-key";
    /// 前の名（`migrate_settings` で移す。段1設計 決め33、段2設計の監査 BM10）。
    pub const OLD_NAMES: &[(&str, &str)] = &[
        ("device.backup.recovery_wrapped", RECOVERY_WRAPPED),
        ("device.backup.has_kit", HAS_KIT),
        ("device.backup.include_originals", INCLUDE_ORIGINALS),
    ];
    /// 使わなくなった名（消すだけ）。
    pub const DROPPED: &[&str] = &["device.backup.last_reachable_at", "backup.recovery_pubkey"];
}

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
    /// 月1の確かめの一時の場所（記憶に載せない展開。鍵は書かない）。
    pub fn work_dir(&self) -> PathBuf {
        self.paths.cache_dir().join("backup-work")
    }
    pub fn state_dir_for(&self, dest_id: &str) -> PathBuf {
        self.paths.state_dir().join("backup").join(dest_id)
    }
    pub fn progress_path(&self) -> PathBuf {
        self.paths.state_dir().join("backup-progress.json")
    }
    /// 控えの時点の写し（記録と同じファイルシステム。段1設計 決め20）。
    pub fn snap_root(&self) -> PathBuf {
        self.paths.state_dir().join("backup-snap")
    }
    /// 取り込みの展開（段1設計 決め21）。
    pub fn stage_root(&self) -> PathBuf {
        self.paths.state_dir().join("restore-stage")
    }
    /// 置き換えで今の記録を移す所（`replaced-<作業>`）。
    pub fn aside_dir(&self, work: &str) -> PathBuf {
        self.paths.state_dir().join(format!("replaced-{work}"))
    }
}

fn has_entry(env: &BackupEnv, key: &str) -> bool {
    env.settings
        .all()
        .get(key)
        .is_some_and(|e| !e.value.is_null())
}

/// 前の名の設定を新しい名に移し、使わなくなった名を消す（段1設計 決め33。起動で1度、設定を開いた後）。
pub fn migrate_settings(env: &BackupEnv) -> Result<(), Event> {
    for (old, new) in keys::OLD_NAMES {
        if has_entry(env, old) {
            if !has_entry(env, new) {
                if let Some(v) = env.settings.get(old) {
                    env.settings.set(new, v)?;
                }
            }
            env.settings.set(old, Value::Null)?;
        }
    }
    for k in keys::DROPPED {
        if has_entry(env, k) {
            env.settings.set(k, Value::Null)?;
        }
    }
    Ok(())
}

pub(crate) fn now() -> time::OffsetDateTime {
    core_common::clock::now()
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
/// SHA-256 の16進（core-common の B-003）。
pub(crate) fn sha256_hex(b: &[u8]) -> String {
    core_common::hash::hex(&core_common::hash::sha256(b))
}
