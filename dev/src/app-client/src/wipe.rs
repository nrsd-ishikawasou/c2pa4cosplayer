// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 「この端末の記録を消す」（第9章 2.3。段1設計 9）。

use std::path::PathBuf;
use std::sync::Arc;

use core_case::cases::Cases;
use core_common::error::Event;
use core_common::text::Lang;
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
        // OS の本人の確かめ（第2章 7.4）。OS の橋を通す（試験で差し替え、polkit の無い時はパスワードの道。決め35）
        crate::osbridge::os_verify(app, "wipe")?;
        // ここから消す。閉じる時の保存・裏の仕事・見回り・命令が消した場所に書き戻さないよう、終えるまで印を立てる（決め127）
        app.wiped.store(true, std::sync::atomic::Ordering::SeqCst);
        let mut report = WipeReport::default();
        // 1. リンクした端末へ「この端末を外した」。届かなかった端末は一覧に出す（その端末で手で外す。決め127）
        if let Some(node) = app.sync_node() {
            if let Ok(me) = app.keystore.device_id() {
                let (reached, undelivered) =
                    split_announced(core_sync::link::Link::new(&node).announce_removed_report(me));
                report.announced_to = reached;
                report.failed.extend(undelivered);
            }
            node.shutdown();
        }
        *app.sync.lock().unwrap() = None;
        // 2. 鍵：設定を消す前に、有料の TSA の資格（OS の鍵保管の `tsa-<番号>`）を一覧から引いて消す（第9章 2.3 の4。
        //    core-identity の段2設計 U3。段1設計 決め43）
        for a in crate::commands::settings::tsa_accounts(app) {
            if let Err(e) = app.keystore.delete_secret(&format!("tsa-{}", a.id)) {
                report.failed.push((
                    PathBuf::from(format!("keystore/tsa-{}", a.id)),
                    e.number_text(),
                ));
            }
        }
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
        // 6. macOS の WebKit のデータ（段1設計 決め147。キャッシュは 4 の cache_dir の下で消える）
        if cfg!(target_os = "macos") {
            if let Some(home) = std::env::var_os("HOME") {
                if let Some(d) = macos_webkit_dir(
                    std::path::Path::new(&home),
                    &app.identifier,
                    app.successor.is_some(),
                ) {
                    targets.push(d);
                }
            }
        }
        for t in targets {
            if !t.exists() {
                continue;
            }
            // 途中の誤りで止めず、消せる物は全部消して、消せなかった物を1つずつ返す（決め127）
            crate::remove::remove_best_effort(&t, &mut report.failed);
            if !t.exists() {
                report.removed.push(t);
            }
        }
        Ok(report)
    }
}

/// macOS で消す WebKit のデータの置き場（段1設計 決め147）。WebKit（既定のデータの置き場）は .app の bundle の id の
/// `~/Library/WebKit/<id>` に置き、bundle の id は本人のアプリの構成の identifier と同じ。引き継ぎの窓は同じ .app を別の工程で
/// 起こすので同じ置き場を使い、本人のアプリが動いている事があるので消さない（`None`）。
pub(crate) fn macos_webkit_dir(
    home: &std::path::Path,
    identifier: &str,
    successor: bool,
) -> Option<PathBuf> {
    (!successor).then(|| home.join("Library").join("WebKit").join(identifier))
}

/// 「この端末を外した」の端末ごとの結果を、届いた端末の名と、届かなかった端末の行（`device/<名>` と誤りの番号）に
/// 分ける（段1設計 決め127）。
pub(crate) fn split_announced(
    results: Vec<(core_common::ids::DeviceId, Result<(), Event>)>,
) -> (Vec<String>, Vec<(PathBuf, String)>) {
    let mut reached = Vec::new();
    let mut undelivered = Vec::new();
    for (id, r) in results {
        match r {
            Ok(()) => reached.push(id.display()),
            Err(e) => undelivered.push((
                PathBuf::from(format!("device/{}", id.display())),
                e.number_text(),
            )),
        }
    }
    (reached, undelivered)
}
