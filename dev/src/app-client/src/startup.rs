// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 起動の直列（第1章 7、S-01a。段1設計 3）と2つ目の起動（9.3、S-01c）。

use std::path::PathBuf;
use std::sync::Arc;

use core_backup::reader::Reader;
use core_common::error::Event;
use core_identity::identity::ExpiryStatus;
use core_identity::keystore::KeystoreStatus;
use core_store::run_marker::RunMarker;

use crate::events::{Event as Ev, StartupPromptKind};
use crate::updater::Updater;
use crate::{keys, App, AppState};

/// 起動の直列の結果（画面を出す前に分かること）。
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct StartupReport {
    pub state: AppState,
    pub last_exit_was_clean: bool,
    /// 規約が変わった（再同意が要る）。
    pub terms_changed: bool,
    /// 鍵保管の解除を待っている（合言葉の窓）。
    pub keystore_locked: bool,
    pub migrated_files: u32,
    pub applied_pending_update: bool,
}

pub struct Startup;

impl Startup {
    /// x86_64 は x86-64-v3 の機能（第11章 3.1）。他は通す。
    pub fn cpu_supported() -> bool {
        #[cfg(target_arch = "x86_64")]
        {
            std::arch::is_x86_feature_detected!("avx")
                && std::arch::is_x86_feature_detected!("avx2")
                && std::arch::is_x86_feature_detected!("bmi1")
                && std::arch::is_x86_feature_detected!("bmi2")
                && std::arch::is_x86_feature_detected!("f16c")
                && std::arch::is_x86_feature_detected!("fma")
                && std::arch::is_x86_feature_detected!("lzcnt")
                && std::arch::is_x86_feature_detected!("movbe")
                && std::arch::is_x86_feature_detected!("popcnt")
                && std::arch::is_x86_feature_detected!("sse4.2")
                && std::arch::is_x86_feature_detected!("xsave")
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            true
        }
    }

    /// 画面を出すまでの直列（CPU・単一起動・子プロセスは app-tauri が先に済ませる）。
    pub fn run(app: &Arc<App>) -> Result<StartupReport, Event> {
        let paths = &app.paths;
        // update-pending があれば、検証済みの配布物で入れ替える（第9章 4.1）
        let applied = Updater::new(app).apply_pending()?;
        core_common::logging::init_logging(paths.log_dir(), &app.app_version);
        // 時計は App::build が1つ開いた物（検証の受け口は core-store の Schema。B-018）。新しい版の clock.json を
        // 画面へ出して更新を促すのと、連鎖の最大で raise_floor するのは app-client の通しで（今は記録に残すだけ）。
        if app.clock.report().newer_clock_file {
            tracing::warn!(op = "clock_file", "state/clock.json が知らない新しい版");
        }
        let marker = RunMarker::new(paths);
        let last_clean = marker.last_exit_was_clean();
        marker.start().map_err(|_| crate::sto(6))?;
        // 初回は第4章 8.4 の既定のテンプレートを置く（無ければ）
        app.templates().ensure_defaults(app.lang())?;
        // 控えの設定の前の名を移す（core-backup の段1設計 決め33、段2設計の監査 BM10）
        if let Err(e) = core_backup::migrate_settings(&app.backup_env()) {
            tracing::warn!(error_number = %e.number_text(), "backup settings migration");
        }
        // 設定・同意・規約の変更（第12章 4.3）
        let consent = app.consent.consent_state();
        let terms_changed = consent
            .version
            .as_deref()
            .and_then(|v| app.consent.terms_changed_since(v, &app.ref_store))
            .is_some();
        // 記録の形式の移行（第9章 4.4）
        let mut state = None;
        let migrated = match app.schema.migrate_all(paths, &app.app_version) {
            Ok(r) => r.files,
            Err(e) => {
                tracing::warn!(error_number = %e.number_text(), "migration failed");
                state = Some(AppState::MigrationFailed);
                0
            }
        };
        // 最低限の版（第9章 4.2）
        if state.is_none() {
            let release_min = app.fetcher.read().unwrap().release_minimum_version();
            if let Some(min) = app.ref_store.minimum_version(release_min) {
                if let Ok(me) = semver::Version::parse(&app.app_version) {
                    if me < min {
                        state = Some(AppState::BelowMinimumVersion);
                    }
                }
            }
        }
        let mut keystore_locked = false;
        // 合言葉のファイルが有って解除が要る時は合言葉を求める。初回の前でも、作りかけの鍵がファイルにあれば解除しないと
        // 作れない（core-identity の段2設計 V5）。引き継ぎと確かめるだけの状態は署名しないので求めない。
        let mut ask_passphrase = || {
            if app.keystore.status() == KeystoreStatus::FileLocked {
                keystore_locked = true;
                app.events().emit(Ev::StartupPrompt {
                    prompt: StartupPromptKind::Passphrase,
                });
            }
        };
        if state.is_none() {
            state = Some(if Reader::is_successor(&app.backup_env()) {
                AppState::Successor
            } else if app.identity.current().is_none() {
                if app
                    .settings
                    .get(keys::VERIFY_ONLY)
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false)
                {
                    AppState::VerifyOnly
                } else {
                    ask_passphrase();
                    AppState::BeforeFirstRun
                }
            } else {
                ask_passphrase();
                match app.identity.expiry_status() {
                    ExpiryStatus::Stop20 => AppState::Over20Years,
                    _ if !app.consent.is_consented(&app.ref_store) => AppState::NoConsent,
                    _ => AppState::Normal,
                }
            });
        }
        let state = state.unwrap_or(AppState::Normal);
        app.set_state(state);
        let report = StartupReport {
            state,
            last_exit_was_clean: last_clean,
            terms_changed,
            keystore_locked,
            migrated_files: migrated,
            applied_pending_update: applied,
        };
        *app.startup_report.lock().unwrap() = Some(report.clone());
        Ok(report)
    }

    /// 2つ目の起動から受けた写真・フォルダー（9.3）。画面に落とされた物と同じ扱い。
    pub fn second_instance(app: &App, args: &[String]) -> Vec<PathBuf> {
        let paths: Vec<PathBuf> = args
            .iter()
            .filter(|a| !a.starts_with('-'))
            .map(PathBuf::from)
            .filter(|p| p.exists())
            .collect();
        if !paths.is_empty() {
            crate::guard::Guard::allow(app, &paths);
            app.events().emit(Ev::DroppedFiles {
                paths: paths.clone(),
                screen: None,
            });
        }
        paths
    }

    /// 閉じる時（S-01d）：作業の保存、閉じる時の控え、印を消す。更新の準備ができていれば入れ替え（呼ぶ側）。
    pub fn on_close(app: &Arc<App>) -> Result<bool, Event> {
        Self::save_all_open(app);
        // 閉じる時は間隔を見ずに、変わった物があれば作る（第8章 5.5。core-backup の段2設計の監査 BM14）
        if app.successor.is_none() {
            let _ = core_backup::scheduler::Scheduler::new(&app.backup_env()).run_all();
        }
        app.run_marker.clean_exit().map_err(|_| crate::sto(6))?;
        Ok(Updater::new(app).staged().is_some())
    }

    /// OS の終了（第9章 4.1）：作業の保存と `update-pending` の印だけ。入れ替えは次の起動。
    pub fn on_os_exit(app: &Arc<App>) -> Result<(), Event> {
        Self::save_all_open(app);
        if Updater::new(app).staged().is_some() {
            Updater::new(app).mark_pending()?;
        }
        app.run_marker.clean_exit().map_err(|_| crate::sto(6))
    }

    fn save_all_open(app: &App) {
        let sessions = app.sessions();
        for s in app.open_sessions.lock().unwrap().values_mut() {
            let _ = sessions.autosave(s, &[]);
        }
        let templates = app.templates();
        for t in app.open_templates.lock().unwrap().values() {
            let _ = templates.draft_autosave(t);
        }
    }
}
