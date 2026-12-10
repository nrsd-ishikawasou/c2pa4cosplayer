// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 「この端末の記録を消す」（第9章 2.3。段1設計 9）。

use std::path::PathBuf;
use std::sync::Arc;

use core_case::cases::Cases;
use core_common::error::Event;
use core_common::text::Lang;
use core_identity::osauth::{AuthOutcome, OsAuth};
use serde::{Deserialize, Serialize};

use crate::{inp, App};

/// 消す前に示す物（第9章 2.3 の2）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct WipeNotice {
    pub last_backup_at: Option<String>,
    /// 最後の控えの後に記録が増えた、または控えが無い（先に「控えを作る」）。
    pub backup_recommended: bool,
    /// 申立て済みの事件の請求の期間の文言の鍵（core-case と同じ鍵）。
    pub retention_keys: Vec<String>,
    pub filed_cases: u32,
    pub confirm_word: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct WipeReport {
    pub announced_to: Vec<String>,
    pub keys_wiped: bool,
    pub removed: Vec<PathBuf>,
    pub failed: Vec<(PathBuf, String)>,
}

/// 確認の語（画面の言語。第9章 2.3 の3）。
pub fn confirm_word(lang: Lang) -> &'static str {
    match lang {
        Lang::Ja => "消す",
        Lang::ZhHans => "删除",
        Lang::En => "Delete",
    }
}

pub struct Wipe;

impl Wipe {
    pub fn retention_notice(app: &Arc<App>) -> WipeNotice {
        let last = app
            .settings
            .get(core_backup::keys::LAST_BACKUP_AT)
            .and_then(|v| v.as_str().map(|s| s.to_string()));
        let changed_since = match &last {
            None => true,
            Some(t) => crate::commands::home::records_changed_since(app, t),
        };
        let env = app.case_env();
        let mut keys = Vec::new();
        let mut filed = 0u32;
        for d in Cases::new(&env).list(false) {
            for c in d.cases {
                if matches!(
                    c.latest_kind,
                    core_case::model::StatusKind::Filed
                        | core_case::model::StatusKind::Response
                        | core_case::model::StatusKind::Removed
                        | core_case::model::StatusKind::Reposted
                ) {
                    filed += 1;
                }
            }
        }
        if filed > 0 {
            keys.push("case.retention.jp_cn".to_string());
            keys.push("case.retention.us".to_string());
            keys.push("case.retention.export".to_string());
        }
        WipeNotice {
            last_backup_at: last,
            backup_recommended: changed_since,
            retention_keys: keys,
            filed_cases: filed,
            confirm_word: confirm_word(app.lang()).to_string(),
        }
    }

    /// 第9章 2.3 の4の順。終了は呼ぶ側（次の起動は初回）。
    pub fn wipe_device(app: &Arc<App>, confirm: &str) -> Result<WipeReport, Event> {
        if confirm.trim() != confirm_word(app.lang()) {
            return Err(inp(21));
        }
        let os_auth = app
            .settings
            .get("device.identity.os_auth")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        match OsAuth::os_user_verify(os_auth, "wipe")? {
            AuthOutcome::Denied => return Err(Event::new(core_common::error::Category::AUT, 3)),
            AuthOutcome::Verified | AuthOutcome::NotSupported => {}
            AuthOutcome::NeedsPassword => {
                return Err(Event::new(core_common::error::Category::AUT, 3))
            }
        }
        let mut report = WipeReport::default();
        // 1. リンクした端末へ「この端末を外した」
        if let Some(node) = app.sync_node() {
            if let Ok(me) = app.keystore.device_id() {
                report.announced_to = core_sync::link::Link::new(&node)
                    .announce_removed(me)
                    .into_iter()
                    .map(|d| d.display())
                    .collect();
            }
            node.shutdown();
        }
        *app.sync.lock().unwrap() = None;
        // 2. 鍵
        match app.keystore.wipe_keys() {
            Ok(()) => report.keys_wiped = true,
            Err(e) => report
                .failed
                .push((PathBuf::from("keystore"), e.number_text())),
        }
        // 3〜5. データ・キャッシュ・ログ（Windows は EBWebView もデータの下）
        let mut targets = vec![
            app.paths.data_dir().to_path_buf(),
            app.paths.cache_dir().to_path_buf(),
            app.paths.log_dir().to_path_buf(),
        ];
        // 6. macOS の WebKit のデータ
        if cfg!(target_os = "macos") {
            if let Some(home) = std::env::var_os("HOME") {
                targets.push(
                    PathBuf::from(home)
                        .join("Library")
                        .join("WebKit")
                        // 窓の識別子（引き継ぎの窓は別。core-backup の段2設計 12）
                        .join(&app.identifier),
                );
            }
        }
        for t in targets {
            if !t.exists() {
                continue;
            }
            match std::fs::remove_dir_all(&t) {
                Ok(()) => report.removed.push(t),
                Err(e) => report.failed.push((t, e.to_string())),
            }
        }
        Ok(report)
    }
}
