// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! `#[tauri::command]` の薄い包み（B-280〜B-295）。本体は app-client の `commands::*`。状態の門を通してから呼ぶ。

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use app_client::commands::{self as c, guarded};
use app_client::App;
use serde_json::Value;
use tauri::State;
use uuid::Uuid;

use app_client::commands::AppError;

/// 失敗の線上の形は `{number, args}`（第1章 10.3、第17稿 5.3）。
type R<T> = Result<T, AppError>;

fn e(ev: core_common::error::Event) -> AppError {
    AppError::from(ev)
}

/// OS の本人の確かめ（polkit・LocalAuthentication・Windows Hello の窓、PAM）を待つ命令は主スレッドで走らせない
/// （tauri の同期の命令は主スレッドで走り、待つ間は窓が固まる。app-client の段1設計 決め35）。
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> R<T> + Send + 'static) -> R<T> {
    tauri::async_runtime::spawn_blocking(f).await.unwrap_or_else(|_| {
        Err(e(core_common::error::Event::new(
            core_common::error::Category::INP,
            0,
        )))
    })
}

fn v<T: serde::Serialize>(r: Result<T, core_common::error::Event>) -> R<Value> {
    r.map_err(e).and_then(|t| {
        serde_json::to_value(t).map_err(|_| AppError {
            number: "INP-000".into(),
            args: Vec::new(),
        })
    })
}

// B-295
#[tauri::command]
fn webview_info(app: State<Arc<App>>, user_agent: String, accept_language: String, lang: String) {
    c::startup::webview_info(&app, user_agent, accept_language, lang);
}

// B-280
#[tauri::command]
fn get_startup_state(app: State<Arc<App>>) -> R<Value> {
    v(guarded(&app, "get_startup_state", || Ok(c::startup::get_startup_state(&app))))
}
#[tauri::command]
fn set_language(app: State<Arc<App>>, code: String) -> R<()> {
    guarded(&app, "set_language", || c::startup::set_language(&app, &code)).map_err(e)
}
#[tauri::command]
fn get_terms(app: State<Arc<App>>) -> R<Value> {
    v(guarded(&app, "get_terms", || Ok(c::startup::get_terms(&app))))
}
#[tauri::command]
fn record_consent(app: State<Arc<App>>, version: String, accepted: bool) -> R<Value> {
    v(guarded(&app, "record_consent", || c::startup::record_consent(&app, &version, accepted)))
}
#[tauri::command]
fn verify_only(app: State<Arc<App>>) -> R<Value> {
    v(guarded(&app, "verify_only", || c::startup::verify_only(&app)))
}

// B-281
#[tauri::command]
fn validate_identity_input(app: State<Arc<App>>, input: core_identity::validator::IdentityInput) -> R<Value> {
    v(guarded(&app, "validate_identity_input", || Ok(c::identity::validate_identity_input(&app, &input))))
}
#[tauri::command]
fn identity_draft_save(app: State<Arc<App>>, input: core_identity::validator::IdentityInput) -> R<()> {
    guarded(&app, "identity_draft_save", || c::identity::identity_draft_save(&app, &input)).map_err(e)
}
#[tauri::command]
fn identity_draft_load(app: State<Arc<App>>) -> R<Value> {
    v(guarded(&app, "identity_draft_load", || Ok(c::identity::identity_draft_load(&app))))
}
#[tauri::command]
fn create_identity(app: State<Arc<App>>, input: core_identity::validator::IdentityInput) -> R<Value> {
    v(guarded(&app, "create_identity", || c::identity::create_identity(&app, &input)))
}
#[tauri::command]
fn keystore_status(app: State<Arc<App>>) -> R<core_identity::keystore::KeystoreStatus> {
    // 生成した型をそのまま返す（Debug の字句にしない。app-client の段1設計 決め74）
    guarded(&app, "keystore_status", || Ok(c::identity::keystore_status(&app))).map_err(e)
}
#[tauri::command]
fn set_keystore_passphrase(app: State<Arc<App>>, passphrase: String) -> R<Value> {
    v(guarded(&app, "set_keystore_passphrase", || c::identity::set_keystore_passphrase(&app, &passphrase)))
}
#[tauri::command]
fn unlock_keystore(app: State<Arc<App>>, passphrase: String) -> R<()> {
    guarded(&app, "unlock_keystore", || c::identity::unlock_keystore(&app, &passphrase)).map_err(e)
}
#[tauri::command]
fn keystore_can_use_file(app: State<Arc<App>>) -> R<bool> {
    // 鍵保管に書けない Linux の初回の選び（app-client の段1設計 決め106 (b)）
    guarded(&app, "keystore_can_use_file", || Ok(c::identity::keystore_can_use_file(&app))).map_err(e)
}
#[tauri::command]
fn use_passphrase_keystore(app: State<Arc<App>>) -> R<core_identity::keystore::KeystoreStatus> {
    // 生成した型をそのまま返す（Debug の字句にしない。app-client の段1設計 決め74）
    guarded(&app, "use_passphrase_keystore", || c::identity::use_passphrase_keystore(&app)).map_err(e)
}
#[tauri::command]
fn notice_code(app: State<Arc<App>>) -> R<String> {
    guarded(&app, "notice_code", || c::identity::notice_code(&app)).map_err(e)
}
#[tauri::command]
fn notice_texts(app: State<Arc<App>>, level: core_rights::NoticeLevel, lang: String, platform: Option<String>, registration: Option<String>) -> R<Value> {
    v(guarded(&app, "notice_texts", || c::identity::notice_texts(&app, level, &lang, platform.as_deref(), registration.as_deref())))
}

// B-282
#[tauri::command]
fn backup_destinations(app: State<Arc<App>>) -> R<Value> {
    v(guarded(&app, "backup_destinations", || Ok(c::backup::backup_destinations(&app))))
}
#[tauri::command]
fn add_destination(app: State<Arc<App>>, kind: core_backup::destinations::DestKind, path: Option<PathBuf>) -> R<Value> {
    v(guarded(&app, "add_destination", || c::backup::add_destination(&app, kind, path.as_deref())))
}
#[tauri::command]
fn remove_destination(app: State<Arc<App>>, id: String) -> R<()> {
    guarded(&app, "remove_destination", || c::backup::remove_destination(&app, &id)).map_err(e)
}
#[tauri::command]
fn check_passphrase(app: State<Arc<App>>, passphrase: String) -> R<Value> {
    v(guarded(&app, "check_passphrase", || Ok(c::backup::check_passphrase(&app, &passphrase))))
}
#[tauri::command]
async fn backup_originals_estimate(app: State<'_, Arc<App>>) -> R<Value> {
    // 作品が多いと集合を作るのに時間がかかるので主スレッドの外で（第1章 10.5。app-client の段1設計 決め93）
    let app = app.inner().clone();
    blocking(move || v(guarded(&app, "backup_originals_estimate", || Ok(c::backup::backup_originals_estimate(&app))))).await
}
#[tauri::command]
fn set_backup_options(app: State<Arc<App>>, include_originals: bool) -> R<()> {
    guarded(&app, "set_backup_options", || c::backup::set_backup_options(&app, include_originals)).map_err(e)
}
// 控えの作成・取り込み・引き継ぎの開きは長い処理：主スレッドを止めないよう別のスレッドで走らせ、進みは知らせで
// 写す（第1章 10.5、全体実装設計書 2.2。core-backup の段1設計 決め43）
#[tauri::command]
async fn create_backup(app: State<'_, Arc<App>>, dest_id: String, passphrase: Option<String>) -> R<Value> {
    let app = app.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        // 生成した型（app-client）をそのまま返す。手で JSON を組むと形がずれる（L4 の G-16 で露見。2026-10-12）
        v(guarded(&app, "create_backup", || c::backup::create_backup(&app, &dest_id, passphrase.as_deref())))
    })
    .await
    .unwrap_or_else(|_| Err(e(core_common::error::Event::new(core_common::error::Category::INP, 0))))
}
#[tauri::command]
fn cancel_backup(app: State<Arc<App>>) -> R<()> {
    guarded(&app, "cancel_backup", || {
        c::backup::cancel_backup(&app);
        Ok(())
    })
    .map_err(e)
}
#[tauri::command]
fn set_backup_schedule(app: State<Arc<App>>, on: bool) -> R<bool> {
    guarded(&app, "set_backup_schedule", || Ok(c::backup::set_backup_schedule(&app, on))).map_err(e)
}
#[tauri::command]
fn emergency_kit(app: State<Arc<App>>) -> R<PathBuf> {
    guarded(&app, "emergency_kit", || c::backup::emergency_kit(&app)).map_err(e)
}
#[tauri::command]
async fn restore_backup(app: State<'_, Arc<App>>, path: PathBuf, secret: c::backup::SecretInput, merge: Option<core_backup::reader::MergePolicy>, stop_at_gap: bool) -> R<Value> {
    let app = app.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        v(guarded(&app, "restore_backup", || c::backup::restore_backup(&app, &path, &secret, merge, stop_at_gap)))
    })
    .await
    .unwrap_or_else(|_| Err(e(core_common::error::Event::new(core_common::error::Category::INP, 0))))
}
#[tauri::command]
fn decode_recovery_qr(app: State<Arc<App>>, image: PathBuf) -> R<String> {
    guarded(&app, "decode_recovery_qr", || c::backup::decode_recovery_qr(&app, &image)).map_err(e)
}
#[tauri::command]
async fn open_as_successor(app: State<'_, Arc<App>>, path: PathBuf, recovery_key: String) -> R<Value> {
    let app = app.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        v(guarded(&app, "open_as_successor", || c::backup::open_as_successor(&app, &path, &recovery_key)))
    })
    .await
    .unwrap_or_else(|_| Err(e(core_common::error::Event::new(core_common::error::Category::INP, 0))))
}
#[tauri::command]
async fn open_successor_window(app: State<'_, Arc<App>>, name: Option<String>) -> R<String> {
    let app = app.inner().clone();
    blocking(move || guarded(&app, "open_successor_window", || c::backup::open_successor_window(&app, name)).map_err(e)).await
}
#[tauri::command]
fn list_successors(app: State<Arc<App>>) -> R<Value> {
    v(guarded(&app, "list_successors", || Ok(c::backup::list_successors(&app))))
}
#[tauri::command]
fn remove_successor(app: State<Arc<App>>, name: String) -> R<()> {
    guarded(&app, "remove_successor", || c::backup::remove_successor(&app, &name)).map_err(e)
}
#[tauri::command]
fn unlock_backup_key(app: State<Arc<App>>, passphrase: String) -> R<()> {
    guarded(&app, "unlock_backup_key", || c::backup::unlock_backup_key(&app, &passphrase)).map_err(e)
}
#[tauri::command]
fn recreate_recovery_key(app: State<Arc<App>>, passphrase: String) -> R<String> {
    guarded(&app, "recreate_recovery_key", || c::backup::recreate_recovery_key(&app, &passphrase)).map_err(e)
}

// B-283
#[tauri::command]
fn home_summary(app: State<Arc<App>>) -> R<Value> {
    // 生成した型（app-client）をそのまま返す。手で JSON を組むと形がずれる（L4 の G-16 で露見。2026-10-12）
    v(guarded(&app, "home_summary", || Ok(c::home::home_summary(&app))))
}
#[tauri::command]
fn recover_after_crash(app: State<Arc<App>>) -> R<Value> {
    v(guarded(&app, "recover_after_crash", || Ok(c::home::recover_after_crash(&app))))
}
#[tauri::command]
fn template_drafts(app: State<Arc<App>>) -> R<Value> {
    v(guarded(&app, "template_drafts", || Ok(c::home::template_drafts(&app))))
}
#[tauri::command]
fn pending_timestamps(app: State<Arc<App>>) -> R<u32> {
    guarded(&app, "pending_timestamps", || Ok(c::home::pending_timestamps(&app))).map_err(e)
}
#[tauri::command]
fn session_rename(app: State<Arc<App>>, id: Uuid, name: String) -> R<()> {
    guarded(&app, "session_rename", || c::home::session_rename(&app, &id, &name)).map_err(e)
}
#[tauri::command]
fn session_delete(app: State<Arc<App>>, id: Uuid) -> R<()> {
    guarded(&app, "session_delete", || c::home::session_delete(&app, &id)).map_err(e)
}

// B-284
#[tauri::command]
fn probe_photos(app: State<Arc<App>>, paths: Vec<PathBuf>) -> R<Value> {
    v(guarded(&app, "probe_photos", || Ok(c::exporting::probe_photos(&app, &paths))))
}
#[tauri::command]
fn create_session(app: State<Arc<App>>, input: c::exporting::CreateSessionInput) -> R<Value> {
    v(guarded(&app, "create_session", || c::exporting::create_session(&app, &input)))
}
#[tauri::command]
fn open_session(app: State<Arc<App>>, id: Uuid) -> R<Value> {
    v(guarded(&app, "open_session", || c::exporting::open_session(&app, &id)))
}
#[tauri::command]
fn list_presets(app: State<Arc<App>>) -> R<Value> {
    v(guarded(&app, "list_presets", || Ok(c::exporting::list_presets(&app))))
}
#[tauri::command]
fn session_grid(app: State<Arc<App>>, id: Uuid) -> R<Value> {
    v(guarded(&app, "session_grid", || Ok(c::exporting::session_grid(&app, &id))))
}
#[tauri::command]
async fn auto_place_all(app: State<'_, Arc<App>>, id: Uuid) -> R<()> {
    // 長い処理は主スレッドの外で（Tauri の同期の命令は主スレッドで走り、画面が止まる。第1章 10.5。段1設計 決め38）
    let app = app.inner().clone();
    blocking(move || guarded(&app, "auto_place_all", || c::exporting::auto_place_all(&app, &id)).map_err(e)).await
}
#[tauri::command]
async fn place_pending(app: State<'_, Arc<App>>, id: Uuid) -> R<u32> {
    // 最初の自動配置も長い処理なので主スレッドの外で（第1章 10.5。段1設計 決め86）
    let app = app.inner().clone();
    blocking(move || guarded(&app, "place_pending", || c::exporting::place_pending(&app, &id)).map_err(e)).await
}
#[tauri::command]
fn cancel_auto_place(app: State<Arc<App>>) -> R<()> {
    guarded(&app, "cancel_auto_place", || {
        c::exporting::cancel_auto_place(&app);
        Ok(())
    })
    .map_err(e)
}
#[tauri::command]
async fn relink_photo(app: State<'_, Arc<App>>, id: Uuid, index: u32, file: PathBuf) -> R<()> {
    let app = app.inner().clone();
    blocking(move || guarded(&app, "relink_photo", || c::exporting::relink_photo(&app, &id, index, &file)).map_err(e)).await
}
#[tauri::command]
async fn relink_folder(app: State<'_, Arc<App>>, id: Uuid, folder: PathBuf) -> R<Vec<u32>> {
    let app = app.inner().clone();
    blocking(move || guarded(&app, "relink_folder", || c::exporting::relink_folder(&app, &id, &folder)).map_err(e)).await
}
#[tauri::command]
fn remove_photo(app: State<Arc<App>>, id: Uuid, index: u32) -> R<()> {
    guarded(&app, "remove_photo", || c::exporting::remove_photo(&app, &id, index)).map_err(e)
}
#[tauri::command]
fn photo_extensions(app: State<Arc<App>>) -> R<Vec<String>> {
    guarded(&app, "photo_extensions", || Ok(c::exporting::photo_extensions())).map_err(e)
}
#[tauri::command]
fn adopt_template_version(app: State<Arc<App>>, id: Uuid) -> R<Value> {
    v(guarded(&app, "adopt_template_version", || c::exporting::adopt_template_version(&app, &id)))
}
#[tauri::command]
fn get_scope_options(app: State<Arc<App>>) -> R<Value> {
    v(guarded(&app, "get_scope_options", || c::exporting::get_scope_options(&app)))
}
#[tauri::command]
fn available_countries(app: State<Arc<App>>) -> R<Vec<String>> {
    guarded(&app, "available_countries", || Ok(c::exporting::available_countries(&app))).map_err(e)
}
#[tauri::command]
fn set_scope(app: State<Arc<App>>, id: Uuid, scope: String, countries: Vec<String>) -> R<Value> {
    v(guarded(&app, "set_scope", || c::exporting::set_scope(&app, &id, &scope, &countries)))
}
#[tauri::command]
fn preview_enclosure(app: State<Arc<App>>, id: Uuid) -> R<Value> {
    v(guarded(&app, "preview_enclosure", || c::exporting::preview_enclosure(&app, &id)))
}
#[tauri::command]
fn precheck(app: State<Arc<App>>, id: Uuid, out_dir: Option<PathBuf>) -> R<Value> {
    v(guarded(&app, "precheck", || c::exporting::precheck(&app, &id, out_dir.as_deref())))
}
#[tauri::command]
async fn start_export(app: State<'_, Arc<App>>, id: Uuid, out_dir: PathBuf) -> R<()> {
    let app = app.inner().clone();
    blocking(move || guarded(&app, "start_export", || c::exporting::start_export(&app, &id, &out_dir)).map_err(e)).await
}
#[tauri::command]
fn cancel_export(app: State<Arc<App>>) -> R<()> {
    guarded(&app, "cancel_export", || {
        c::exporting::cancel_export(&app);
        Ok(())
    })
    .map_err(e)
}
#[tauri::command]
fn export_result(app: State<Arc<App>>, id: Uuid) -> R<Value> {
    v(guarded(&app, "export_result", || c::exporting::export_result(&app, &id)))
}
#[tauri::command]
fn platform_residual(app: State<Arc<App>>, preset: core_work::presets::PresetId) -> R<Option<bool>> {
    guarded(&app, "platform_residual", || Ok(c::exporting::platform_residual(&app, &preset))).map_err(e)
}
#[tauri::command]
fn open_output_folder(app: State<Arc<App>>, dir: PathBuf) -> R<()> {
    guarded(&app, "open_output_folder", || c::exporting::open_output_folder(&app, &dir)).map_err(e)
}

// B-285
#[tauri::command]
fn list_works(app: State<Arc<App>>, q: core_sign::works::Query) -> R<Value> {
    v(guarded(&app, "list_works", || Ok(c::works::list_works(&app, &q))))
}
#[tauri::command]
fn work_detail(app: State<Arc<App>>, id: String) -> R<Value> {
    v(guarded(&app, "work_detail", || Ok(c::works::work_detail(&app, &id))))
}
#[tauri::command]
fn check_work_id(app: State<Arc<App>>, text: String) -> R<Value> {
    v(guarded(&app, "check_work_id", || c::works::check_work_id(&app, &text)))
}
#[tauri::command]
fn regenerate_enclosure(app: State<Arc<App>>, id: String, dest: PathBuf) -> R<Value> {
    v(guarded(&app, "regenerate_enclosure", || c::works::regenerate_enclosure(&app, &id, &dest)))
}
#[tauri::command]
fn corrections_pending(app: State<Arc<App>>) -> R<Value> {
    v(guarded(&app, "corrections_pending", || Ok(c::works::corrections_pending(&app))))
}
#[tauri::command]
fn original_issues(app: State<Arc<App>>) -> R<Value> {
    v(guarded(&app, "original_issues", || Ok(c::works::original_issues(&app))))
}
#[tauri::command]
async fn find_originals(app: State<'_, Arc<App>>, dir: PathBuf) -> R<Value> {
    // 長い処理は主スレッドの外で（第1章 10.5。段1設計 決め83）
    let app = app.inner().clone();
    blocking(move || v(guarded(&app, "find_originals", || c::works::find_originals(&app, &dir)))).await
}
#[tauri::command]
fn cancel_find_originals(app: State<Arc<App>>) -> R<()> {
    guarded(&app, "cancel_find_originals", || {
        c::works::cancel_find_originals(&app);
        Ok(())
    })
    .map_err(e)
}
#[tauri::command]
async fn errata(app: State<'_, Arc<App>>, id: String, dest: Option<PathBuf>) -> R<Value> {
    let app = app.inner().clone();
    blocking(move || v(guarded(&app, "errata", || c::works::errata(&app, &id, dest.as_deref())))).await
}
#[tauri::command]
fn correct_work(app: State<Arc<App>>, id: String, changed: Vec<core_sign::model::Changed>) -> R<()> {
    guarded(&app, "correct_work", || c::works::correct_work(&app, &id, changed)).map_err(e)
}
#[tauri::command]
fn record_published(app: State<Arc<App>>, id: String, published: core_sign::model::Published) -> R<()> {
    guarded(&app, "record_published", || c::works::record_published(&app, &id, published)).map_err(e)
}
#[tauri::command]
fn link_original(app: State<Arc<App>>, id: String, path: PathBuf) -> R<()> {
    guarded(&app, "link_original", || c::works::link_original(&app, &id, &path)).map_err(e)
}
#[tauri::command]
fn search_urls(app: State<Arc<App>>) -> R<Vec<String>> {
    guarded(&app, "search_urls", || Ok(c::works::search_urls(&app))).map_err(e)
}
#[tauri::command]
fn inspect_image(app: State<Arc<App>>, path: PathBuf) -> R<Value> {
    // 生成した型（app-client）をそのまま返す。手で JSON を組むと形がずれる（L4 の G-16 で露見。2026-10-12）
    v(guarded(&app, "inspect_image", || c::works::inspect_image(&app, &path)))
}
#[tauri::command]
fn match_image(app: State<Arc<App>>, path: PathBuf) -> R<Value> {
    v(guarded(&app, "match_image", || c::cases::match_image(&app, &path)))
}
#[tauri::command]
fn verify_enclosure_folder(app: State<Arc<App>>, folder: PathBuf) -> R<Value> {
    v(guarded(&app, "verify_enclosure_folder", || c::works::verify_enclosure_folder(&app, &folder)))
}
#[tauri::command]
fn clues(app: State<Arc<App>>, path: PathBuf) -> R<Value> {
    v(guarded(&app, "clues", || c::works::clues(&app, &path)))
}
#[tauri::command]
fn export_clues(app: State<Arc<App>>, path: PathBuf, dest: PathBuf) -> R<Value> {
    v(guarded(&app, "export_clues", || c::works::export_clues(&app, &path, &dest)))
}

// B-286
#[tauri::command]
fn normalize_url(app: State<Arc<App>>, url: String) -> R<Value> {
    v(guarded(&app, "normalize_url", || c::cases::normalize_url(&app, &url)))
}
#[tauri::command]
fn import_capture(app: State<Arc<App>>, path: PathBuf) -> R<Value> {
    v(guarded(&app, "import_capture", || c::cases::import_capture(&app, &path)))
}
#[tauri::command]
async fn register_case(app: State<'_, Arc<App>>, input: core_case::model::CaseInput) -> R<Value> {
    // 生成した型（app-client）をそのまま返す。手で JSON を組むと形がずれる（L4 の G-16 で露見。2026-10-12）。
    // 長い処理は主スレッドの外で（第1章 10.5。段1設計 決め38）
    let app = app.inner().clone();
    blocking(move || v(guarded(&app, "register_case", || c::cases::register_case(&app, &input)))).await
}
#[tauri::command]
fn cancel_register(app: State<Arc<App>>) -> R<()> {
    guarded(&app, "cancel_register", || {
        c::cases::cancel_register(&app);
        Ok(())
    })
    .map_err(e)
}
#[tauri::command]
fn tsa_accounts(app: State<Arc<App>>) -> R<Value> {
    v(guarded(&app, "tsa_accounts", || Ok(c::cases::tsa_accounts(&app))))
}
#[tauri::command]
fn list_cases(app: State<Arc<App>>, include_withdrawn: bool) -> R<Value> {
    // 生成した型（app-client）をそのまま返す。手で JSON を組むと形がずれる（L4 の G-16 で露見。2026-10-12）
    v(guarded(&app, "list_cases", || Ok(c::cases::list_cases(&app, include_withdrawn))))
}
#[tauri::command]
fn case_detail(app: State<Arc<App>>, id: String) -> R<Value> {
    // 生成した型（app-client）をそのまま返す。手で JSON を組むと形がずれる（L4 の G-16 で露見。2026-10-12）
    v(guarded(&app, "case_detail", || c::cases::case_detail(&app, &id)))
}
#[tauri::command]
fn check_now(app: State<Arc<App>>, id: String) -> R<Value> {
    v(guarded(&app, "check_now", || c::cases::check_now(&app, &id)))
}
#[tauri::command]
fn record_status(app: State<Arc<App>>, id: String, input: c::cases::StatusInput) -> R<Value> {
    v(guarded(&app, "record_status", || c::cases::record_status(&app, &id, &input)))
}
#[tauri::command]
fn export_bundle(app: State<Arc<App>>, id: String, dest: PathBuf, user_fields: BTreeMap<String, String>, include_clues: bool) -> R<PathBuf> {
    guarded(&app, "export_bundle", || c::cases::export_bundle(&app, &id, &dest, &user_fields, include_clues)).map_err(e)
}
#[tauri::command]
fn withdraw_case(app: State<Arc<App>>, id: String, reason: core_case::model::WithdrawReason) -> R<Value> {
    // 生成した型（app-client）をそのまま返す。手で JSON を組むと形がずれる（L4 の G-16 で露見。2026-10-12）
    v(guarded(&app, "withdraw_case", || c::cases::withdraw_case(&app, &id, reason)))
}
#[tauri::command]
fn case_deadlines(app: State<Arc<App>>, id: String) -> R<Value> {
    v(guarded(&app, "case_deadlines", || Ok(c::cases::case_deadlines(&app, &id))))
}
#[tauri::command]
fn export_ics(app: State<Arc<App>>, id: String, dest: PathBuf) -> R<PathBuf> {
    guarded(&app, "export_ics", || c::cases::export_ics(&app, &id, &dest)).map_err(e)
}

// B-287
#[tauri::command]
fn guidance_options(
    app: State<Arc<App>>,
    case_id: Option<String>,
    standing: Option<core_case::model::Standing>,
) -> R<Value> {
    // 生成した型（app-client）をそのまま返す。手で JSON を組むと形がずれる（L4 の G-16 で露見。2026-10-12）
    v(guarded(&app, "guidance_options", || {
        c::guidance::guidance_options(&app, case_id.as_deref(), standing)
    }))
}
#[tauri::command]
fn guidance_draft(app: State<Arc<App>>, req: c::guidance::DraftRequest) -> R<Value> {
    // 生成した型（app-client）をそのまま返す。手で JSON を組むと形がずれる（L4 の G-16 で露見。2026-10-12）
    v(guarded(&app, "guidance_draft", || c::guidance::guidance_draft(&app, &req)))
}
#[tauri::command]
fn record_filing(app: State<Arc<App>>, input: c::guidance::FilingInput) -> R<Value> {
    v(guarded(&app, "record_filing", || c::guidance::record_filing(&app, &input)))
}
#[tauri::command]
fn references(app: State<Arc<App>>, country: Option<String>) -> R<Value> {
    // 生成した型（app-client）をそのまま返す。手で JSON を組むと形がずれる（L4 の G-16 で露見。2026-10-12）
    v(guarded(&app, "references", || c::guidance::references(&app, country.as_deref())))
}
#[tauri::command]
fn operator_steps(app: State<Arc<App>>, case_id: String) -> R<Vec<String>> {
    guarded(&app, "operator_steps", || Ok(c::guidance::operator_steps(&app, &case_id)?.iter().map(|s| format!("{s:?}")).collect())).map_err(e)
}

// B-288
#[tauri::command]
fn list_grants(app: State<Arc<App>>) -> R<Value> {
    v(guarded(&app, "list_grants", || Ok(c::grants::list_grants(&app))))
}
#[tauri::command]
async fn create_grant(app: State<'_, Arc<App>>, input: c::grants::GrantInput, out_dir: Option<PathBuf>) -> R<Value> {
    let app = app.inner().clone();
    blocking(move || v(guarded(&app, "create_grant", || c::grants::create_grant(&app, &input, out_dir.as_deref())))).await
}
#[tauri::command]
async fn create_revoke(app: State<'_, Arc<App>>, target_id: String, reason: String, out_dir: Option<PathBuf>) -> R<Value> {
    let app = app.inner().clone();
    blocking(move || v(guarded(&app, "create_revoke", || c::grants::create_revoke(&app, &target_id, &reason, out_dir.as_deref())))).await
}
#[tauri::command]
async fn co_rights_draft(app: State<'_, Arc<App>>, other: core_identity::grants::GrantParty, scope: core_identity::grants::Scope, term: Option<core_identity::grants::Term>, text: String, out_dir: Option<PathBuf>) -> R<Value> {
    let app = app.inner().clone();
    blocking(move || v(guarded(&app, "co_rights_draft", || c::grants::co_rights_draft(&app, &other, scope, term, &text, out_dir.as_deref())))).await
}
#[tauri::command]
async fn co_rights_countersign(app: State<'_, Arc<App>>, doc: core_identity::grants::Document, out_dir: Option<PathBuf>) -> R<Value> {
    let app = app.inner().clone();
    blocking(move || v(guarded(&app, "co_rights_countersign", || c::grants::co_rights_countersign(&app, &doc, out_dir.as_deref())))).await
}
#[tauri::command]
fn import_grant(app: State<Arc<App>>, path: PathBuf) -> R<Value> {
    // 生成した型（app-client）をそのまま返す。手で JSON を組むと形がずれる（L4 の G-16 で露見。2026-10-12）
    v(guarded(&app, "import_grant", || c::grants::import_grant(&app, &path)))
}
#[tauri::command]
fn renewals_due(app: State<Arc<App>>) -> R<Value> {
    v(guarded(&app, "renewals_due", || Ok(c::grants::renewals_due(&app))))
}
#[tauri::command]
async fn renew_grant(app: State<'_, Arc<App>>, id: String, out_dir: Option<PathBuf>) -> R<Value> {
    // OS の本人の確かめの窓を出すので主スレッドの外で（create_grant と同じ。第2章 7.4）
    let app = app.inner().clone();
    blocking(move || v(guarded(&app, "renew_grant", || c::grants::renew_grant(&app, &id, out_dir.as_deref())))).await
}
#[tauri::command]
fn usable_grants(app: State<Arc<App>>, shoot: Option<String>, taken_at: Vec<Option<String>>) -> R<Value> {
    v(guarded(&app, "usable_grants", || Ok(c::grants::usable_grants(&app, shoot, taken_at))))
}
#[tauri::command]
fn send_document(app: State<Arc<App>>, peer: Uuid, doc: core_identity::grants::Document) -> R<Value> {
    v(guarded(&app, "send_document", || c::grants::send_document(&app, &peer, &doc)))
}
#[tauri::command]
fn contact_qr(app: State<Arc<App>>) -> R<Value> {
    v(guarded(&app, "contact_qr", || c::grants::contact_qr(&app)))
}
#[tauri::command]
fn contact_passphrase(app: State<Arc<App>>) -> R<String> {
    guarded(&app, "contact_passphrase", || c::grants::contact_passphrase(&app)).map_err(e)
}
#[tauri::command]
fn add_contact(app: State<Arc<App>>, source: String) -> R<Value> {
    // 生成した型（app-client）をそのまま返す。手で JSON を組むと形がずれる（L4 の G-16 で露見。2026-10-12）
    v(guarded(&app, "add_contact", || c::grants::add_contact(&app, &source)))
}
#[tauri::command]
fn safety_number(app: State<Arc<App>>, peer: Uuid) -> R<String> {
    guarded(&app, "safety_number", || c::grants::safety_number(&app, &peer)).map_err(e)
}
#[tauri::command]
async fn confirm_contact(app: State<'_, Arc<App>>, peer: Uuid) -> R<()> {
    let app = app.inner().clone();
    blocking(move || guarded(&app, "confirm_contact", || c::grants::confirm_contact(&app, &peer)).map_err(e)).await
}
#[tauri::command]
fn remove_contact(app: State<Arc<App>>, peer: Uuid) -> R<()> {
    guarded(&app, "remove_contact", || c::grants::remove_contact(&app, &peer)).map_err(e)
}
#[tauri::command]
fn send_template(app: State<Arc<App>>, peer: Uuid, template_id: Uuid, include_fonts: bool) -> R<Value> {
    v(guarded(&app, "send_template", || c::grants::send_template(&app, &peer, &template_id, include_fonts)))
}

// B-289
// B-288
#[tauri::command]
fn peers(app: State<Arc<App>>) -> R<Value> {
    v(guarded(&app, "peers", || Ok(c::grants::peers(&app))))
}

#[tauri::command]
fn identity_status(app: State<Arc<App>>) -> R<Value> {
    v(guarded(&app, "identity_status", || c::identity_status::identity_status(&app)))
}
#[tauri::command]
fn update_identity(app: State<Arc<App>>, input: core_identity::validator::IdentityInput) -> R<Value> {
    v(guarded(&app, "update_identity", || c::identity_status::update_identity(&app, &input)))
}
#[tauri::command]
fn rotate_root(app: State<Arc<App>>, reason: core_identity::identity::RotateReason) -> R<Value> {
    v(guarded(&app, "rotate_root", || c::identity_status::rotate_root(&app, reason)))
}
#[tauri::command]
fn identity_history(app: State<Arc<App>>) -> R<Value> {
    v(guarded(&app, "identity_history", || c::identity_status::identity_history(&app)))
}
#[tauri::command]
fn add_past_root_from_image(app: State<Arc<App>>, path: PathBuf) -> R<Value> {
    v(guarded(&app, "add_past_root_from_image", || c::identity_status::add_past_root_from_image(&app, &path)))
}

// B-290
#[tauri::command]
fn get_settings(app: State<Arc<App>>) -> R<Value> {
    v(guarded(&app, "get_settings", || Ok(c::settings::get_settings(&app))))
}
#[tauri::command]
async fn set_setting(app: State<'_, Arc<App>>, key: String, value: Value) -> R<()> {
    let app = app.inner().clone();
    blocking(move || guarded(&app, "set_setting", || c::settings::set_setting(&app, &key, c::settings::JsonValue(value))).map_err(e)).await
}
#[tauri::command]
fn open_data_dir(app: State<Arc<App>>) -> R<()> {
    guarded(&app, "open_data_dir", || c::settings::open_data_dir(&app)).map_err(e)
}
#[tauri::command]
fn open_log_dir(app: State<Arc<App>>) -> R<()> {
    guarded(&app, "open_log_dir", || c::settings::open_log_dir(&app)).map_err(e)
}
#[tauri::command]
fn device_link_qr(app: State<Arc<App>>) -> R<Value> {
    // 生成した型（app-client）をそのまま返す。手で JSON を組むと形がずれる（L4 の G-16 で露見。2026-10-12）
    v(guarded(&app, "device_link_qr", || c::settings::device_link_qr(&app)))
}
#[tauri::command]
async fn link_device(app: State<'_, Arc<App>>, source: String) -> R<Value> {
    let app = app.inner().clone();
    blocking(move || v(guarded(&app, "link_device", || c::settings::link_device(&app, &source)))).await
}
#[tauri::command]
async fn verify_os_password(app: State<'_, Arc<App>>, password: String) -> R<()> {
    let app = app.inner().clone();
    blocking(move || guarded(&app, "verify_os_password", || c::settings::verify_os_password(&app, &password)).map_err(e)).await
}
#[tauri::command]
fn devices(app: State<Arc<App>>) -> R<Value> {
    v(guarded(&app, "devices", || Ok(c::settings::devices(&app))))
}
#[tauri::command]
fn remove_device(app: State<Arc<App>>, id: String) -> R<bool> {
    guarded(&app, "remove_device", || c::settings::remove_device(&app, &id)).map_err(e)
}
#[tauri::command]
fn portable_kit(app: State<Arc<App>>, dest: PathBuf) -> R<Value> {
    v(guarded(&app, "portable_kit", || c::settings::portable_kit(&app, &dest)))
}
#[tauri::command]
fn import_update_file(app: State<Arc<App>>, path: PathBuf) -> R<Value> {
    v(guarded(&app, "import_update_file", || c::settings::import_update_file(&app, &path)))
}
#[tauri::command]
fn import_reference_file(app: State<Arc<App>>, path: PathBuf) -> R<u32> {
    guarded(&app, "import_reference_file", || c::settings::import_reference_file(&app, &path)).map_err(e)
}
#[tauri::command]
fn set_tsa_account(app: State<Arc<App>>, id: String, name: String, url: String, user: String, passphrase: String) -> R<()> {
    guarded(&app, "set_tsa_account", || c::settings::set_tsa_account(&app, &id, &name, &url, &user, &passphrase)).map_err(e)
}
#[tauri::command]
fn remove_tsa_account(app: State<Arc<App>>, id: String) -> R<()> {
    guarded(&app, "remove_tsa_account", || c::settings::remove_tsa_account(&app, &id)).map_err(e)
}
#[tauri::command]
fn retention_notice(app: State<Arc<App>>) -> R<Value> {
    v(guarded(&app, "retention_notice", || Ok(c::settings::retention_notice(&app))))
}
#[tauri::command]
async fn wipe_device(
    app: State<'_, Arc<App>>,
    handle: tauri::AppHandle,
    confirm_word: String,
) -> R<app_client::wipe::WipeReport> {
    let app = app.inner().clone();
    let r = blocking(move || guarded(&app, "wipe_device", || c::settings::wipe_device(&app, &confirm_word)).map_err(e))
        .await?;
    // 消せなかった物が無ければ終える。あれば答えを返し、画面が一覧を示して「終了する」（exit_app）で終える（第9章 2.3 の4・5。
    // app-client の段1設計 決め120）
    if r.failed.is_empty() {
        handle.exit(0);
    }
    Ok(r)
}
#[tauri::command]
fn exit_app(app: State<Arc<App>>) -> R<()> {
    guarded(&app, "exit_app", || {
        c::settings::exit_app(&app);
        Ok(())
    })
    .map_err(e)
}
#[tauri::command]
fn confirm_close(app: State<Arc<App>>) -> R<()> {
    guarded(&app, "confirm_close", || {
        c::settings::confirm_close(&app);
        Ok(())
    })
    .map_err(e)
}
#[tauri::command]
fn consent(app: State<Arc<App>>, accept: bool) -> R<Value> {
    v(guarded(&app, "consent", || c::settings::consent(&app, accept)))
}

// B-291
#[tauri::command]
fn notices(app: State<Arc<App>>) -> R<Value> {
    v(guarded(&app, "notices", || Ok(c::notices::notices(&app))))
}
#[tauri::command]
fn mark_read(app: State<Arc<App>>, id: String) -> R<()> {
    guarded(&app, "mark_read", || c::notices::mark_read(&app, &id)).map_err(e)
}
#[tauri::command]
fn help(screen: String) -> String {
    c::notices::help(&screen)
}
#[tauri::command]
fn compose_feedback(app: State<Arc<App>>, kind: String, body: String, attach_info: bool) -> R<Value> {
    v(guarded(&app, "compose_feedback", || Ok(c::notices::compose_feedback(&app, &kind, &body, attach_info))))
}
#[tauri::command]
fn open_mailto(app: State<Arc<App>>, to: String, subject: String, body: String) -> R<()> {
    guarded(&app, "open_mailto", || c::notices::open_mailto(&app, &to, &subject, &body)).map_err(e)
}
#[tauri::command]
fn crash_reports(app: State<Arc<App>>) -> R<Value> {
    v(guarded(&app, "crash_reports", || Ok(c::notices::crash_reports())))
}
#[tauri::command]
fn send_crash_report(app: State<Arc<App>>, id: String, send: bool) -> R<Value> {
    v(guarded(&app, "send_crash_report", || c::notices::send_crash_report(&app, &id, send)))
}
#[tauri::command]
fn about(app: State<Arc<App>>) -> R<Value> {
    v(guarded(&app, "about", || Ok(c::notices::about(&app))))
}
#[tauri::command]
fn licenses(app: State<Arc<App>>) -> R<String> {
    guarded(&app, "licenses", || Ok(c::notices::licenses(&app))).map_err(e)
}
#[tauri::command]
fn terms_full(app: State<Arc<App>>) -> R<Option<String>> {
    guarded(&app, "terms_full", || Ok(c::notices::terms_full(&app))).map_err(e)
}

// B-292
#[tauri::command]
fn templates_list(app: State<Arc<App>>) -> R<Value> {
    v(guarded(&app, "templates_list", || Ok(c::editor::templates_list(&app))))
}
#[tauri::command]
fn templates_create(app: State<Arc<App>>) -> R<Value> {
    v(guarded(&app, "templates_create", || c::editor::templates_create(&app)))
}
#[tauri::command]
fn templates_duplicate(app: State<Arc<App>>, id: Uuid) -> R<Value> {
    v(guarded(&app, "templates_duplicate", || c::editor::templates_duplicate(&app, &id)))
}
#[tauri::command]
fn templates_rename(app: State<Arc<App>>, id: Uuid, name: String) -> R<()> {
    guarded(&app, "templates_rename", || c::editor::templates_rename(&app, &id, &name)).map_err(e)
}
#[tauri::command]
fn templates_delete(app: State<Arc<App>>, id: Uuid) -> R<()> {
    guarded(&app, "templates_delete", || c::editor::templates_delete(&app, &id)).map_err(e)
}
#[tauri::command]
fn templates_reorder(app: State<Arc<App>>, ids: Vec<Uuid>) -> R<()> {
    guarded(&app, "templates_reorder", || c::editor::templates_reorder(&app, &ids)).map_err(e)
}
#[tauri::command]
fn templates_export(app: State<Arc<App>>, id: Uuid, out_dir: PathBuf, include_fonts: bool) -> R<PathBuf> {
    guarded(&app, "templates_export", || c::editor::templates_export(&app, &id, &out_dir, include_fonts)).map_err(e)
}
#[tauri::command]
fn templates_import(app: State<Arc<App>>, path: PathBuf) -> R<core_work::templates::ImportTplResult> {
    guarded(&app, "templates_import", || Ok(c::editor::templates_import(&app, &path))).map_err(e)
}
#[tauri::command]
fn open_edit(app: State<Arc<App>>, target: c::editor::EditTarget) -> R<()> {
    guarded(&app, "open_edit", || c::editor::open_edit(&app, &target)).map_err(e)
}
#[tauri::command]
fn preview(app: State<Arc<App>>, target: c::editor::EditTarget, viewport: core_work::Viewport, sample_kind: Option<String>) -> R<Value> {
    v(guarded(&app, "preview", || c::editor::preview(&app, &target, &viewport, sample_kind.as_deref())))
}
#[tauri::command]
async fn display_changed(app: State<'_, Arc<App>>) -> R<Value> {
    // 画面の ICC を2秒ごとに比べる（第4章 9.4）：D-Bus・Wayland・X11 に問うので主スレッドの外で（app-client の段1設計 決め117）
    let app = app.inner().clone();
    blocking(move || v(guarded(&app, "display_changed", || Ok(c::editor::display_changed(&app))))).await
}
#[tauri::command]
fn apply_edit(app: State<Arc<App>>, target: c::editor::EditTarget, op: core_work::EditOp) -> R<()> {
    guarded(&app, "apply_edit", || c::editor::apply_edit(&app, &target, &op)).map_err(e)
}
#[tauri::command]
fn apply_edits(app: State<Arc<App>>, target: c::editor::EditTarget, ops: Vec<core_work::EditOp>) -> R<()> {
    guarded(&app, "apply_edits", || c::editor::apply_edits(&app, &target, ops)).map_err(e)
}
#[tauri::command]
async fn grid_thumbnail(app: State<'_, Arc<App>>, id: Uuid, index: u32) -> R<c::editor::GridThumb> {
    let app = app.inner().clone();
    blocking(move || guarded(&app, "grid_thumbnail", || c::editor::grid_thumbnail(&app, &id, index)).map_err(e)).await
}
#[tauri::command]
fn save_from_session(app: State<Arc<App>>, id: Uuid) -> R<Value> {
    v(guarded(&app, "save_from_session", || c::editor::save_from_session(&app, &id)))
}
#[tauri::command]
fn bulk_edit(app: State<Arc<App>>, id: Uuid, photos: Vec<u32>, op: core_work::BulkOp) -> R<()> {
    guarded(&app, "bulk_edit", || c::exporting::bulk_edit(&app, &id, &photos, &op)).map_err(e)
}
#[tauri::command]
fn undo(app: State<Arc<App>>, target: c::editor::EditTarget) -> R<Value> {
    v(guarded(&app, "undo", || c::editor::undo(&app, &target)))
}
#[tauri::command]
fn redo(app: State<Arc<App>>, target: c::editor::EditTarget) -> R<Value> {
    v(guarded(&app, "redo", || c::editor::redo(&app, &target)))
}
#[tauri::command]
fn history(app: State<Arc<App>>, target: c::editor::EditTarget) -> R<Value> {
    v(guarded(&app, "history", || Ok(c::editor::history(&app, &target))))
}
#[tauri::command]
fn goto(app: State<Arc<App>>, target: c::editor::EditTarget, seq: u64) -> R<bool> {
    guarded(&app, "goto", || c::editor::goto(&app, &target, core_common::num::U64(seq))).map_err(e)
}
#[tauri::command]
fn import_layer_image(app: State<Arc<App>>, path: PathBuf) -> R<String> {
    guarded(&app, "import_layer_image", || c::editor::import_layer_image(&app, &path)).map_err(e)
}
#[tauri::command]
fn import_font(app: State<Arc<App>>, path: PathBuf) -> R<String> {
    guarded(&app, "import_font", || c::editor::import_font(&app, &path)).map_err(e)
}
#[tauri::command]
fn missing_glyphs(app: State<Arc<App>>, text: String, fonts: Vec<core_render::style::FontRefSpec>, vertical: bool) -> R<Vec<char>> {
    guarded(&app, "missing_glyphs", || Ok(c::editor::missing_glyphs(&app, &text, fonts, vertical))).map_err(e)
}
#[tauri::command]
fn set_sample_photo(app: State<Arc<App>>, id: Uuid, kind: String, path: PathBuf) -> R<()> {
    guarded(&app, "set_sample_photo", || c::editor::set_sample_photo(&app, &id, &kind, &path)).map_err(e)
}
#[tauri::command]
fn save_template(app: State<Arc<App>>, id: Uuid) -> R<Value> {
    v(guarded(&app, "save_template", || c::editor::save_template(&app, &id)))
}
#[tauri::command]
fn save_template_as(app: State<Arc<App>>, id: Uuid, name: String) -> R<Value> {
    v(guarded(&app, "save_template_as", || c::editor::save_template_as(&app, &id, &name)))
}
#[tauri::command]
fn edit_document(app: State<Arc<App>>, target: c::editor::EditTarget) -> R<Value> {
    v(guarded(&app, "edit_document", || c::editor::edit_document(&app, &target)))
}
#[tauri::command]
fn fonts_list(app: State<Arc<App>>) -> R<Value> {
    v(guarded(&app, "fonts_list", || Ok(c::editor::fonts_list(&app))))
}
#[tauri::command]
async fn pick_color(
    app: State<'_, Arc<App>>,
    target: c::editor::EditTarget,
    viewport: core_work::editor::Viewport,
    sample_kind: Option<String>,
    x: f32,
    y: f32,
) -> R<String> {
    let app = app.inner().clone();
    blocking(move || {
        guarded(&app, "pick_color", || {
            c::editor::pick_color(&app, &target, &viewport, sample_kind.as_deref(), x, y)
        })
        .map_err(e)
    })
    .await
}
#[tauri::command]
fn configure_session(app: State<Arc<App>>, id: Uuid, input: c::exporting::CreateSessionInput) -> R<Value> {
    v(guarded(&app, "configure_session", || c::exporting::configure_session(&app, &id, &input)))
}
#[tauri::command]
fn default_template_id(app: State<Arc<App>>) -> R<Option<Uuid>> {
    guarded(&app, "default_template_id", || Ok(c::exporting::default_template_id(&app))).map_err(e)
}
#[tauri::command]
fn save_custom_preset(app: State<Arc<App>>, preset: core_work::presets::ExportPreset) -> R<Value> {
    v(guarded(&app, "save_custom_preset", || c::exporting::save_custom_preset(&app, &preset)))
}
#[tauri::command]
async fn work_thumbnail(app: State<'_, Arc<App>>, id: String) -> R<Option<PathBuf>> {
    let app = app.inner().clone();
    blocking(move || guarded(&app, "work_thumbnail", || Ok(c::works::work_thumbnail(&app, &id))).map_err(e)).await
}
#[tauri::command]
async fn session_of_work(app: State<'_, Arc<App>>, work_id: String) -> R<Option<Uuid>> {
    let app = app.inner().clone();
    blocking(move || {
        guarded(&app, "session_of_work", || Ok(c::works::session_of_work(&app, &work_id))).map_err(e)
    })
    .await
}
#[tauri::command]
async fn decode_qr_image(app: State<'_, Arc<App>>, image: PathBuf) -> R<String> {
    let app = app.inner().clone();
    blocking(move || guarded(&app, "decode_qr_image", || c::os::decode_qr_image(&app, &image)).map_err(e)).await
}
#[tauri::command]
fn vex_report(app: State<Arc<App>>) -> R<Value> {
    v(guarded(&app, "vex_report", || Ok(c::notices::vex_report(&app))))
}

// B-293
#[tauri::command]
fn open_url(app: State<Arc<App>>, url: String) -> R<()> {
    guarded(&app, "open_url", || c::os::open_url(&app, &url)).map_err(e)
}
// OS のファイル選択は async の命令で別のスレッドに逃がす：同期の命令は主スレッドで走り、
// tauri-plugin-dialog の blocking_* は主スレッドでは固まる（plugin の注記。L4 の流れ3で露見。2026-10-12）
#[tauri::command]
async fn pick_files(app: State<'_, Arc<App>>, filter: Vec<String>) -> R<Vec<PathBuf>> {
    let app = app.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let f: Vec<&str> = filter.iter().map(|s| s.as_str()).collect();
        guarded(&app, "pick_files", || Ok(c::os::pick_files(&app, &f))).map_err(e)
    })
    .await
    .unwrap_or_else(|_| Err(e(core_common::error::Event::new(core_common::error::Category::INP, 0))))
}
#[tauri::command]
async fn pick_folder_from(app: State<'_, Arc<App>>, start: PathBuf) -> R<Option<PathBuf>> {
    let app = app.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        guarded(&app, "pick_folder_from", || Ok(c::os::pick_folder_from(&app, &start))).map_err(e)
    })
    .await
    .unwrap_or_else(|_| Err(e(core_common::error::Event::new(core_common::error::Category::INP, 0))))
}
#[tauri::command]
async fn pick_folder(app: State<'_, Arc<App>>) -> R<Option<PathBuf>> {
    let app = app.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        guarded(&app, "pick_folder", || Ok(c::os::pick_folder(&app))).map_err(e)
    })
    .await
    .unwrap_or_else(|_| Err(e(core_common::error::Event::new(core_common::error::Category::INP, 0))))
}
#[tauri::command]
fn dropped(app: State<Arc<App>>, paths: Vec<PathBuf>, screen: Option<String>) {
    c::os::dropped(&app, paths, screen);
}

pub fn handler() -> impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        webview_info,
        get_startup_state,
        set_language,
        get_terms,
        record_consent,
        verify_only,
        validate_identity_input,
        identity_draft_save,
        identity_draft_load,
        create_identity,
        keystore_status,
        set_keystore_passphrase,
        unlock_keystore,
        keystore_can_use_file,
        use_passphrase_keystore,
        notice_code,
        notice_texts,
        backup_destinations,
        add_destination,
        remove_destination,
        check_passphrase,
        backup_originals_estimate,
        set_backup_options,
        create_backup,
        set_backup_schedule,
        emergency_kit,
        restore_backup,
        decode_recovery_qr,
        open_as_successor,
        cancel_backup,
        open_successor_window,
        list_successors,
        remove_successor,
        unlock_backup_key,
        recreate_recovery_key,
        home_summary,
        recover_after_crash,
        template_drafts,
        pending_timestamps,
        session_rename,
        session_delete,
        probe_photos,
        create_session,
        open_session,
        list_presets,
        session_grid,
        auto_place_all,
        place_pending,
        cancel_auto_place,
        relink_photo,
        relink_folder,
        remove_photo,
        photo_extensions,
        bulk_edit,
        adopt_template_version,
        get_scope_options,
        available_countries,
        set_scope,
        preview_enclosure,
        precheck,
        start_export,
        cancel_export,
        export_result,
        platform_residual,
        open_output_folder,
        list_works,
        work_detail,
        check_work_id,
        regenerate_enclosure,
        corrections_pending,
        original_issues,
        find_originals,
        cancel_find_originals,
        errata,
        correct_work,
        record_published,
        link_original,
        search_urls,
        inspect_image,
        match_image,
        verify_enclosure_folder,
        clues,
        export_clues,
        normalize_url,
        import_capture,
        register_case,
        cancel_register,
        tsa_accounts,
        list_cases,
        case_detail,
        check_now,
        record_status,
        export_bundle,
        withdraw_case,
        case_deadlines,
        export_ics,
        guidance_options,
        guidance_draft,
        record_filing,
        references,
        operator_steps,
        list_grants,
        create_grant,
        create_revoke,
        co_rights_draft,
        co_rights_countersign,
        import_grant,
        renewals_due,
        renew_grant,
        usable_grants,
        send_document,
        contact_qr,
        contact_passphrase,
        add_contact,
        safety_number,
        confirm_contact,
        remove_contact,
        send_template,
        peers,
        identity_status,
        update_identity,
        rotate_root,
        identity_history,
        add_past_root_from_image,
        get_settings,
        set_setting,
        open_log_dir,
        open_data_dir,
        device_link_qr,
        link_device,
        devices,
        remove_device,
        portable_kit,
        import_update_file,
        import_reference_file,
        set_tsa_account,
        remove_tsa_account,
        retention_notice,
        wipe_device,
        exit_app,
        confirm_close,
        consent,
        verify_os_password,
        notices,
        mark_read,
        help,
        compose_feedback,
        open_mailto,
        crash_reports,
        send_crash_report,
        about,
        licenses,
        terms_full,
        templates_list,
        templates_create,
        templates_duplicate,
        templates_rename,
        templates_delete,
        templates_reorder,
        templates_export,
        templates_import,
        open_edit,
        preview,
        display_changed,
        apply_edit,
        apply_edits,
        grid_thumbnail,
        save_from_session,
        undo,
        redo,
        history,
        goto,
        import_layer_image,
        import_font,
        missing_glyphs,
        set_sample_photo,
        save_template,
        save_template_as,
        edit_document,
        fonts_list,
        pick_color,
        configure_session,
        default_template_id,
        save_custom_preset,
        work_thumbnail,
        session_of_work,
        decode_qr_image,
        vex_report,
        open_url,
        pick_files,
        pick_folder,
        pick_folder_from,
        dropped,
    ]
}
