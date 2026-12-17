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
    /// 入れ替えを待つ控えがある（殻が画面を出す前に入れ替える。第9章 4.1。段1設計 決め48）。
    pub applied_pending_update: bool,
    /// `state/clock.json` が知らない新しい版（読むだけにして更新を促す。第1章 8.3。段1設計 決め36）。
    pub clock_newer: bool,
    /// 同梱の ONNX ランタイム・モデルの照合の失敗の番号（SIG-003。書き出しは同じ番号で断る。段1設計 決め41）。
    pub model_fault: Option<String>,
}

/// wry 0.57.0 が殻の WebView2 に渡す既定のブラウザの引数（autoplay と proxy を使わない時。webview2/mod.rs 303行。
/// 段1設計 決め134）。窓の設定に引数を置くと wry はこれを使わないので、足す時は前に置く。
/// 新しい版の初回の起動で書く前の版（`state/` の下。G-21 の変更点の行が読む。段1設計 決め140）。
pub(crate) const UPDATED_FROM: &str = "updated-from";

pub const WEBVIEW2_DEFAULT_ARGS: &str =
    "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection";

pub struct Startup;

impl Startup {
    /// 殻が WebView2 に API で渡すブラウザの引数（段1設計 決め134）。WebView2 は、殻が API で引数を渡すと環境変数
    /// `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` の引数を足さないので、殻がその中身（`extra`）を窓の設定の引数（無ければ
    /// wry の既定）の後ろに足す。`extra` が無いか空白だけなら窓の設定のまま。
    pub fn webview2_browser_args(configured: Option<&str>, extra: Option<&str>) -> Option<String> {
        match extra.map(str::trim).filter(|e| !e.is_empty()) {
            None => configured.map(str::to_string),
            Some(e) => Some(format!(
                "{} {e}",
                configured.unwrap_or(WEBVIEW2_DEFAULT_ARGS)
            )),
        }
    }

    /// x86_64 は x86-64-v2 の機能（第11章 3.1。本体は core-mark の `cpu::supported`。段1設計 決め145）。他は通す。
    pub fn cpu_supported() -> bool {
        core_mark::cpu::supported()
    }

    /// 対応外の CPU の窓の文（第10章 3.7「対応外の CPU」：対応する機械の条件（第11章 3.1）を示して終了する）。言語は OS の
    /// 言語（第10章 5 の既定と同じ選び）。窓は App の組み立ての前に出るので、文言の置き場を受けて読む（工程全体の文言は
    /// 触らない。core-common の決め47）。文言のファイルが無ければ3言語の1行。段1設計 決め114。
    pub fn cpu_message(messages_dir: &std::path::Path, os_lang: Option<&str>) -> String {
        const FALLBACK: &str = "この PC の CPU には対応していません / 此电脑的 CPU 不受支持 / The CPU of this PC is not supported (x86-64-v2)";
        core_common::text::text_in(
            messages_dir,
            "core.client.cpu_unsupported",
            &std::collections::BTreeMap::new(),
            crate::lang_of(os_lang.unwrap_or("")),
        )
        .unwrap_or_else(|| FALLBACK.to_string())
    }

    /// OS の表示の言語（`os_lang.rs`。窓の前の文の言語の選びに使う）。
    pub fn os_ui_lang() -> Option<String> {
        crate::os_lang::os_ui_lang()
    }

    /// 画面を出すまでの直列（CPU・単一起動・子プロセスは app-tauri が先に済ませる）。
    pub fn run(app: &Arc<App>) -> Result<StartupReport, Event> {
        // 所要時間（第1章 10.4 の処理の種類と所要時間。段1設計 決め133）
        let begun = std::time::Instant::now();
        let paths = &app.paths;
        // 今の版より新しくない置いた物（Windows の入れ替えの後に残る記録と配布物）を片付ける（段1設計 決め137 (6)）
        Updater::new(app).drop_stale_staged();
        // update-pending の印と控えがあれば、殻が画面を出す前に入れ替える（第9章 4.1。印は入れ替えの後に消す。決め48）
        let pending = Updater::new(app).pending();
        core_common::logging::init_logging(paths.log_dir(), &app.app_version);
        // 時計は App::build が1つ開いた物（検証の受け口は core-store の Schema。B-018）。新しい版の clock.json は読むだけ
        // にして更新を促す（第1章 8.3。段1設計 決め36・AT1）
        let clock_newer = app.clock.report().newer_clock_file;
        if clock_newer {
            tracing::warn!(
                op = "clock_file",
                "state/clock.json is a newer unknown version"
            );
            app.events().notice("notice.clock_newer", None, vec![]);
        }
        // 更新を入れ替えられない場所から起動した：移すよう示す（第9章 2.1、第10章 3.7。段1設計 決め144 (b)）
        if app.install_read_only {
            tracing::warn!(
                op = "install_location",
                "the app runs from a read-only location; updates are off"
            );
            app.events().notice("notice.update_location", None, vec![]);
        }
        let marker = RunMarker::new(paths);
        let last_clean = marker.last_exit_was_clean();
        marker.start().map_err(|_| crate::sto(6))?;
        // 設定・同意・規約の変更（読むだけ。第12章 4.3）
        let consent = app.consent.consent_state();
        let terms_changed = consent
            .version
            .as_deref()
            .and_then(|v| app.consent.terms_changed_since(v, &app.ref_store))
            .is_some();
        // 記録の形式の移行（第9章 4.4）。前に起動した版は移行が今の版に書き直す前に読む（決め140）
        let previous = core_store::schema::Schema::read_last_version(paths);
        let mut state = None;
        let migrated = match app.schema.migrate_all(paths, &app.app_version) {
            Ok(r) => r.files,
            Err(e) => {
                tracing::warn!(error_number = %e.number_text(), "migration failed");
                state = Some(AppState::MigrationFailed);
                0
            }
        };
        // 新しい版の初回の起動：G-21 の変更点の行のため前の版を残す（第9章 4.1 の段6。段1設計 決め140）
        if let (Some(prev), Ok(me)) = (
            previous.as_deref(),
            semver::Version::parse(&app.app_version),
        ) {
            if semver::Version::parse(prev).is_ok_and(|p| p < me) {
                if let Err(e) = core_common::atomic::replace_file(
                    &paths.state_dir().join(UPDATED_FROM),
                    prev.as_bytes(),
                ) {
                    tracing::warn!(error = %e, "cannot write state/updated-from");
                }
            }
        }
        if state.is_none() {
            // 連鎖の自分の最後の行の時計で床を上げる（どの行を書くより前。core-store の段1設計 決め21）
            if let Ok(device) = app.keystore.device_id() {
                if let Ok(Some(tip)) = app.chain.own_tip(&device) {
                    app.clock.raise_floor(tip.mono, Some(tip.wall));
                }
            }
            // 書く処理は移行の後（第1章 7。読むだけの状態では書かない。段2設計 DA1）：初回は第4章 8.4 の既定の
            // テンプレートを置き、控えの設定の前の名を移す（core-backup の段1設計 決め33、段2設計の監査 BM10）
            app.templates().ensure_defaults(app.lang())?;
            if let Err(e) = core_backup::migrate_settings(&app.backup_env()) {
                tracing::warn!(error_number = %e.number_text(), "backup settings migration");
            }
        }
        // 最低限の版（第9章 4.2 のプレビュー版の比べ。core-ref の `update::below_minimum`。段1設計 決め36）
        if state.is_none() {
            let release_min = app.fetcher.read().unwrap().release_minimum_version();
            if let Some(min) = app.ref_store.minimum_version(release_min) {
                if let Ok(me) = semver::Version::parse(&app.app_version) {
                    if core_ref::update::below_minimum(&me, &min) {
                        state = Some(AppState::BelowMinimumVersion);
                    }
                }
            }
        }
        // 同梱の ONNX ランタイムとモデルの照合（第3章 5）。失敗は番号を報告と知らせに残す（段1設計 決め41）
        let model_fault = app
            .onnx
            .as_ref()
            .and_then(|o| o.verify_runtime().err())
            .map(|f| Event::new(f.category, f.number).number_text());
        if let Some(n) = &model_fault {
            app.events().notice("notice.model_fault", Some(n), vec![]);
        }
        // 範囲：起動の時に設定から読む利用者の選んだ場所（書き出し先、監視のフォルダー。第1章 6.2。段1設計 決め37）
        for key in [
            crate::commands::exporting::OUTPUT_DIR_KEY,
            crate::osbridge::WATCH_FOLDER_KEY,
        ] {
            if let Some(p) = app
                .settings
                .get(key)
                .and_then(|v| v.as_str().map(PathBuf::from))
            {
                crate::guard::Guard::allow(app, std::slice::from_ref(&p));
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
            applied_pending_update: pending,
            clock_newer,
            model_fault,
        };
        *app.startup_report.lock().unwrap() = Some(report.clone());
        tracing::info!(
            elapsed_ms = begun.elapsed().as_millis() as u64,
            state = ?state,
            "startup finished"
        );
        Ok(report)
    }

    /// 殻が主の窓を作る前（`created` が偽）と後（真）に呼ぶ。`begun` は殻の setup の始め（第1章 10.4 の処理の種類と
    /// 所要時間。段1設計 決め133）。前の行だけが残れば、作る途中で止まったか誤りで終わった。
    pub fn log_main_window(begun: std::time::Instant, created: bool) {
        let elapsed_ms = begun.elapsed().as_millis() as u64;
        if created {
            tracing::info!(elapsed_ms, "main window created");
        } else {
            tracing::info!(elapsed_ms, "creating main window");
        }
    }

    /// 主の窓の画面の読み終わり（殻の `on_page_load` の Finished）を、setup の始めからの所要時間つきで記録に書く（第1章
    /// 14.1 の起動の目安の測り。24.04 の runner の T-L5-03 が待つ印。段1設計 決め146）。
    pub fn log_page_loaded(begun: std::time::Instant) {
        let elapsed_ms = begun.elapsed().as_millis() as u64;
        tracing::info!(elapsed_ms, "main page loaded");
    }

    /// 2つ目の起動から受けた写真・フォルダー（9.3）。画面に落とされた物と同じ扱い。
    /// 引数の並びから deep link（`c2pa4cosplayer:` の URL。スキームは大文字と小文字を区別しない。RFC 3986 の 3.1）を拾う。
    /// Linux・Windows は起動の引数と2つ目の起動の引数で届く（P-14 の段1設計 決め18）。
    pub fn deep_links_in(args: &[String]) -> Vec<String> {
        args.iter()
            .filter(|a| a.to_ascii_lowercase().starts_with("c2pa4cosplayer:"))
            .cloned()
            .collect()
    }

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
        // 記録を消した後は何も書かない（作業の保存・閉じる時の控え・起動の印・更新の入れ替え。段1設計 決め127）
        if app.is_wiped() {
            return Ok(false);
        }
        // 長い処理に取り消しを頼み、区切りで止まるまで待つ（書き出し先に書きかけを残さない。第1章 10.5。段1設計
        // 決め173 (D)。殻は窓を隠してから裏で呼ぶ）。上限で切れたら残りは工程の終わりで止まる
        Self::stop_long_processes(app);
        Self::wait_quiet(app, std::time::Duration::from_secs(30));
        Self::close_after_wait(app)
    }

    /// 閉じる時の流れの待ちの後：作業の保存、閉じる時の控え、正しく終わった印、入れ替えの決め（待ちが切れて長い処理が
    /// 残っていても通る。試験はこの口で待ちの切れた形を見る）。
    pub(crate) fn close_after_wait(app: &Arc<App>) -> Result<bool, Event> {
        Self::save_all_open(app);
        // 閉じる時は間隔を見ずに、変わった物があれば作る（第8章 5.5。core-backup の段2設計の監査 BM14）。書き出し・
        // 登録・利用者の控えの途中は作らない（第8章 5.2 の表の2。待ちが切れた時。決め173 (E)）
        if app.successor.is_none() && !crate::jobs::backup_must_wait(app) {
            let _ = core_backup::scheduler::Scheduler::new(&app.backup_env()).run_all();
        }
        app.run_marker.clean_exit().map_err(|_| crate::sto(6))?;
        // 長い処理（書き出し・自動配置・登録・控え）の途中は入れ替えない（第9章 DD-9-5。段1設計 決め172 (B)）。入れ替える
        // 時は先に次の起動の印を書く（殻の入れ替えが途中で止まっても次の起動で入れ替える。決め172 (A) の GA1）。読むだけの
        // 場所は `apply_on` が渡さない（決め144 (c)）
        if Self::long_running(app) {
            return Ok(false);
        }
        let u = Updater::new(app);
        if u.apply_on(crate::updater::ApplyTrigger::Close)?.is_none() {
            return Ok(false);
        }
        u.mark_pending()?;
        Ok(true)
    }

    /// 窓の閉じるの受け（殻）：利用者の長い処理の途中で、利用者がまだ「止めて閉じる」を選んでいなければ、画面に確かめを
    /// 頼み（`close_blocked`）真を返す（殻は閉じるを止める。第1章 10.5。段1設計 決め173 (D)）。
    pub fn close_requested(app: &App) -> bool {
        use std::sync::atomic::Ordering::SeqCst;
        if app.closing_confirmed.load(SeqCst) || !Self::user_busy(app) {
            return false;
        }
        app.events().emit(crate::events::Event::CloseBlocked {});
        true
    }

    /// 利用者が始めて進みか取り消しを画面に持つ長い処理（書き出し・自動配置・登録・利用者の控え・原本を探す）。
    pub(crate) fn user_busy(app: &App) -> bool {
        use std::sync::atomic::Ordering::SeqCst;
        [
            &app.export_running,
            &app.auto_place_running,
            &app.registering,
            &app.backup_user_active,
            &app.finding_originals,
        ]
        .iter()
        .any(|f| f.load(SeqCst))
    }

    /// 長い処理の全部（裏の控えと原本を探すを含む）に取り消しを頼む（協調の取り消し。第1章 10.5）。
    pub fn stop_long_processes(app: &App) {
        for c in [
            &app.cancel,
            &app.auto_place_cancel,
            &app.register_cancel,
            &app.backup_cancel,
            &app.backup_bg_cancel,
            &app.find_cancel,
        ] {
            c.lock().unwrap().request();
        }
    }

    /// 長い処理の印が全部下りるまで待つ（上限まで。下りれば真）。
    pub fn wait_quiet(app: &App, limit: std::time::Duration) -> bool {
        use std::sync::atomic::Ordering::SeqCst;
        let start = std::time::Instant::now();
        loop {
            if !Self::long_running(app) && !app.finding_originals.load(SeqCst) {
                return true;
            }
            if start.elapsed() >= limit {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    /// 中心の長い処理の印のどれかが立つ（画面の `store.busy` の5つ（書き出し・控え・戻し・自動配置・登録）と裏の控え。
    /// 段1設計 決め172 (B) の GA4）。
    pub(crate) fn long_running(app: &App) -> bool {
        use std::sync::atomic::Ordering::SeqCst;
        [
            &app.export_running,
            &app.auto_place_running,
            &app.registering,
            &app.backup_user_active,
            &app.backup_bg_running,
        ]
        .iter()
        .any(|f| f.load(SeqCst))
    }

    /// OS の終了（第9章 4.1）：作業の保存と `update-pending` の印だけ。入れ替えは次の起動。
    pub fn on_os_exit(app: &Arc<App>) -> Result<(), Event> {
        if app.is_wiped() {
            return Ok(());
        }
        // 確かめずに取り消しを頼み、短く待つ（OS の終了の待ちに収める。段1設計 決め173 (F) の GC2）
        Self::stop_long_processes(app);
        Self::wait_quiet(app, std::time::Duration::from_secs(5));
        Self::save_all_open(app);
        if Updater::new(app).staged().is_some() {
            Updater::new(app).mark_pending()?;
        }
        app.run_marker.clean_exit().map_err(|_| crate::sto(6))
    }

    fn save_all_open(app: &App) {
        let sessions = app.sessions();
        // 書き出しが動いている作業は書かない（表の写しには書き出しが区切りで記録に書いた済みの印が無い。第4章 11.7。
        // 段1設計 決め172 (C)）。表の錠の前に集める（`with_session` と同じ順）
        let exporting: Vec<uuid::Uuid> = app
            .session_ops
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, op)| **op == crate::LongOp::Export)
            .map(|(id, _)| *id)
            .collect();
        for s in app.open_sessions.lock().unwrap().values_mut() {
            if exporting.contains(&s.id) {
                continue;
            }
            let _ = sessions.autosave(s, &[]);
        }
        let templates = app.templates();
        for t in app.open_templates.lock().unwrap().values() {
            let _ = templates.draft_autosave(t);
        }
    }
}
