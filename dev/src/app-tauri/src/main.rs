// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! app-tauri：Tauri の殻（app-client の決め1）。plugin の登録、`#[tauri::command]` の薄い包み、`OsBridge`・`EventSink` の実装。
//! 起動の順（第1章 7、S-01a）：単一起動（plugin は最初に登録）→ CPU（setup の先頭。窓の前）→ `--crash-handler` の子 → `App::build` → `Startup::run` → 画面 → 裏の待ち行列。
//! この crate は webkit2gtk-4.1・gtk3 のある機械で組む（組めない機械では未確認として残す。隠さない）。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bridge;
mod close;
mod commands;

use std::path::PathBuf;
use std::sync::Arc;

use app_client::jobs::BackgroundJobs;
use app_client::startup::Startup;
use app_client::{App, AppConfig, KeystoreKind};
use core_store::paths::Paths;
use tauri::Manager;

/// 更新の電子署名の公開鍵（minisign。`nrsd-operator keygen` が印字する tauri の形の1行。第9章 4.1 の段3「アプリに埋め込んだ
/// 公開鍵」）。源に字で置くので、第三者の再現の組み立ても同じ値になる。NRSD が置くまでは未記入の印の字で、更新の検証は
/// 通らない（UPD-003）。repo-check の `shell_has_no_unfilled_markers` が赤（P-9 の段1設計 決め31。手順書 02）。
/// tauri.conf.json の `plugins.updater.pubkey` は入れ替えに使わない（plugin の `download` を通らない。P-9 の決め30）。
const UPDATE_PUBKEY: &str =
    "【未記入】NRSD の更新の電子署名の公開鍵（nrsd-operator keygen の印字の1行）";
/// 取得先の並び（第1章 4.2：公開ページ、次に香港のミラー）。ミラーの根の下の置き方は `tools/mirror_sync.sh` と同じ
/// （`update/`・`reference/`・`tuf/`）。URL に読めない行（未記入の印）は外れる。ミラーの根は NRSD が置く（手順書 03）。
const SOURCES: &[&str] = &[
    "https://c2pa4cosplayer.nrsd.jp/",
    "https://nrsd-ishikawasou.github.io/c2pa4cosplayer/",
    "【未記入】香港のミラーの根（https://<bucket>.<endpoint>/）",
];

fn platform() -> String {
    // 更新の案内の鍵（macOS は `darwin`。app-client の段1設計 決め141）
    app_client::platform_key(std::env::consts::OS, std::env::consts::ARCH)
}

fn main() {
    // --crash-handler：minidumper の server（第1章 10.3）
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--crash-handler") {
        let socket = args.get(i + 1).cloned().unwrap_or_default();
        let dir = args.get(i + 2).map(PathBuf::from).unwrap_or_default();
        core_common::crash::CrashReport::serve(&socket, &dir);
    }
    // 引き継ぎの窓（第1章 13。core-backup の段1設計 決め31）：識別子を変えてから組むと、置き場・単一起動の鍵・
    // 鍵保管の service が本人のアプリと分かれ、並んで動く。名は `[a-z0-9-]` の1〜32字で、違えば起動しない
    let successor: Option<String> = match args.iter().position(|a| a == "--successor") {
        Some(i) => match args.get(i + 1) {
            Some(n) if app_client::commands::backup::valid_successor_name(n) => Some(n.clone()),
            _ => {
                eprintln!("--successor <name>: name must be 1-32 of [a-z0-9-]");
                std::process::exit(2);
            }
        },
        None => None,
    };
    let mut context = tauri::generate_context!();
    if let Some(n) = &successor {
        context.config_mut().identifier = app_client::commands::backup::successor_identifier(n);
    }
    let identifier = context.config().identifier.clone();
    // 受け渡し（deep link）は本人のアプリだけが受ける（引き継ぎの窓は受けない）
    let takes_links = successor.is_none();
    // 閉じる時の流れの状態（段1設計 決め172 (A)・決め173）
    let close_state = Arc::new(close::CloseState::default());
    let app = tauri::Builder::default()
        // 単一起動（最初に登録。9.3）。2つ目の起動の引数は1つ目へ。Linux・Windows の deep link もここに届く
        // （部品の feature `deep-link` は付けない。P-14 の段1設計 決め18）
        .plugin(tauri_plugin_single_instance::init(
            move |app, argv, _cwd| {
                if let Some(state) = app.try_state::<Arc<App>>() {
                    let state: Arc<App> = state.inner().clone();
                    Startup::second_instance(&state, &argv[1..]);
                    if takes_links {
                        for u in Startup::deep_links_in(&argv[1..]) {
                            open_link_in_background(&state, u);
                        }
                    }
                }
            },
        ))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .setup(move |app| {
            // 窓を作るまでの所要時間（第1章 10.4。app-client の段1設計 決め133）
            let begun = std::time::Instant::now();
            // CPU の確かめ（第11章 3.1、第1章 7。単一起動の登録の直後、窓を作る前。F-22）
            if !Startup::cpu_supported() {
                use tauri_plugin_dialog::DialogExt;
                // 対応する機械の条件を OS の言語で（第10章 3.7。文言の置き場は 153行の App の組み立てと同じ。取れなければ
                // 空の道で3言語の1行。app-client の段1設計 決め114）
                let messages = app
                    .path()
                    .resource_dir()
                    .map(|d| d.join("i18n"))
                    .unwrap_or_default();
                app.dialog()
                    .message(Startup::cpu_message(
                        &messages,
                        Startup::os_ui_lang().as_deref(),
                    ))
                    .blocking_show();
                std::process::exit(1);
            }
            let handle = app.handle().clone();
            // アプリの版は配布物と同じ Tauri の版（tauri.conf.json の version。preview は --config の上書き）。
            // Cargo の版は上げないので使わない（app-client の段1設計 決め135）
            let app_version = app.package_info().version.to_string();
            let resolver = app.path();
            let data = resolver.app_local_data_dir()?;
            let cache = resolver.app_cache_dir()?;
            let log = resolver.app_log_dir()?;
            let assets = resolver.resource_dir()?.join("assets");
            let paths = Paths::new(&data, &cache, &log);
            paths.ensure_layout()?;
            // 画面が asset の方式で読めるのは中心のキャッシュの下のプレビュー・格子・縮小の画像だけ（全体実装設計書 5.5、
            // 第1章 6.2。原本と書き出した先は入れない。app-client の段2設計 項3・DC3）
            {
                let scope = app.asset_protocol_scope();
                for sub in ["previews", "grid", "thumbs"] {
                    let d = paths.cache_dir().join(sub);
                    std::fs::create_dir_all(&d)?;
                    scope.allow_directory(&d, true)?;
                }
            }
            // 落ちた時の報告の子プロセス（第1章 10.3）。ソケットの道は実行時の置き場を先に使い、上限に収まる道が無ければ
            // 子を起こさない（core-common の段1設計 決め41）
            let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
            let flatpak = std::env::var("FLATPAK_ID").ok();
            if let Some(socket) = core_common::crash::socket_path(
                &cache,
                &identifier,
                runtime.as_deref(),
                flatpak.as_deref(),
            ) {
                let crashes = log.join("crashes");
                if let Some(parent) = socket.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                if let Ok(child) = std::process::Command::new(std::env::current_exe()?)
                    .arg("--crash-handler")
                    .arg(&socket)
                    .arg(&crashes)
                    .spawn()
                {
                    core_common::crash::CrashReport::init(
                        child,
                        &socket.to_string_lossy(),
                        &crashes,
                        &app_version,
                    );
                }
            }
            // 鍵のある所に従う（第2章 7.5「Linux の保管の選び」。app-client の段1設計 決め106 (a)）。Flatpak の版は
            // Secret の portal の秘密で鍵のファイルを守る（core-identity の段1設計 決め43）
            let linux = cfg!(target_os = "linux");
            let portal_passphrase = portal_keystore_passphrase(paths.data_dir());
            let keystore = KeystoreKind::choose(
                paths.data_dir(),
                linux,
                linux && core_identity_os_available(),
                portal_passphrase.is_some(),
            );
            let cfg = AppConfig {
                paths,
                assets_dir: assets.clone(),
                // 文言（tauri.conf.json の resources の `i18n`。app-client の段1設計 決め35）
                messages_dir: resolver.resource_dir()?.join("i18n"),
                app_version: app_version.clone(),
                platform: platform(),
                keystore,
                portal_passphrase,
                online: true,
                with_models: true,
                sources: SOURCES.iter().filter_map(|s| s.parse().ok()).collect(),
                bundled_reference: Some(assets.join("reference")),
                trusted_root: std::fs::read(assets.join("tuf").join("root.json"))
                    .unwrap_or_default(),
                update_pubkey: UPDATE_PUBKEY.into(),
                device_name: hostname(),
                events: Arc::new(bridge::TauriSink(handle.clone())),
                os: Arc::new(bridge::TauriBridge(handle.clone())),
                lookup: Arc::new(core_sync::lookup::PkarrLookup::new()?),
                directory: Arc::new(core_sync::codephrase::PkarrDirectory::new()?),
                sync_in_memory: false,
                // Flatpak の砂箱では FLATPAK_ID が置かれる。更新は Flathub に任せる（第9章 2.1）。引き継ぎの窓は更新しない
                self_update: std::env::var_os("FLATPAK_ID").is_none() && successor.is_none(),
                // macOS の読むだけの場所（ディスクイメージの中等）からの起動は更新を入れ替えられない（第9章 2.1。
                // app-client の段1設計 決め144）
                install_read_only: std::env::current_exe()
                    .is_ok_and(|e| app_client::updater::read_only_install(&e)),
                tsa_override: None,
                identifier: identifier.clone(),
                successor: successor.clone(),
                // 識別番号は OS の乱数（種は L1 の試験だけ。app-client の段1設計 決め132）
                work_id_seed: None,
            };
            let app_state = App::build(cfg)?;
            let report = Startup::run(&app_state)?;
            app.manage(app_state.clone());
            // deep-link（B-340）。引き継ぎの窓は受け取らない（本人のアプリが受ける）
            if successor.is_none() {
                use tauri_plugin_deep_link::DeepLinkExt;
                let a = app_state.clone();
                // macOS は事象の輪（主スレッド）から届くので、取り込みは裏で（第1章 10.5。P-14 の段1設計 決め17）
                app.deep_link().on_open_url(move |event| {
                    for u in event.urls() {
                        open_link_in_background(&a, u.to_string());
                    }
                });
                // 起動の引数の deep link（Linux・Windows）。部品は受けを付ける前に事象を出すので、受けの後に自分で読む（決め18）
                let args: Vec<String> = std::env::args().skip(1).collect();
                for u in Startup::deep_links_in(&args) {
                    open_link_in_background(&app_state, u);
                }
                // AppImage はスキームを OS に登録する（第6章 2.2.2。Flatpak は desktop の項で登録済み、開発の起動では
                // 呼ばない。決め18）
                #[cfg(target_os = "linux")]
                if std::env::var_os("APPIMAGE").is_some() {
                    if let Err(e) = app.deep_link().register_all() {
                        eprintln!("deep-link register_all: {e}");
                    }
                }
            }
            // Unix の信号（systemd の止め・端末の Ctrl+C・端末を閉じる）は工程の終わりの道へ（`exit(0)` から `RunEvent::Exit`
            // の OS の終了の流れ。段1設計 決め173 (F)）
            #[cfg(unix)]
            for kind in [
                tokio::signal::unix::SignalKind::terminate(),
                tokio::signal::unix::SignalKind::interrupt(),
                tokio::signal::unix::SignalKind::hangup(),
            ] {
                let h = handle.clone();
                tauri::async_runtime::spawn(async move {
                    if let Ok(mut s) = tokio::signal::unix::signal(kind) {
                        if s.recv().await.is_some() {
                            h.exit(0);
                        }
                    }
                });
            }
            // 画面を出した後の裏（S-01b）と、監視のフォルダー（5秒ごと）
            let a = app_state.clone();
            let last_clean = report.last_exit_was_clean;
            tauri::async_runtime::spawn(async move {
                BackgroundJobs::schedule_all(&a, last_clean);
                loop {
                    let _ = app_client::osbridge::OsBridgeOps::scan_watch_folder(&a);
                    app_client::commands::grants::drain_inbound(&a);
                    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                }
            });
            // 次の起動の入れ替え（OS の終了で置いた印。画面を出す前。第9章 4.1。段1設計 決め48）。印は入れ替えの後に消し、
            // 失敗したら知らせて古い版のまま起動する（閉じる時の入れ替えは控えのまま残る）
            if report.applied_pending_update {
                let done =
                    tauri::async_runtime::block_on(bridge::install_staged(&handle, &app_state));
                app_client::updater::Updater::new(&app_state).clear_pending_marker();
                if done {
                    handle.restart();
                }
                app_state
                    .events()
                    .notice("notice.update_install_failed", None, vec![]);
            }
            // 窓は起動の直列と状態の登録の後に作る（第1章 7。tauri は設定の窓を setup の前に作るので、設定の窓は
            // `create: false`。tauri 2.12.3 の app.rs 2691〜2698行。段1設計 AT19）
            let mut win = app
                .config()
                .app
                .windows
                .first()
                .cloned()
                .ok_or("no window in tauri.conf.json")?;
            // WebView2 は殻が API で引数を渡すと環境変数の引数を足さないので、殻が足して渡す（決め134。欄を使うのは
            // Windows だけ：tauri-runtime-wry の Windows の枝）
            win.additional_browser_args = Startup::webview2_browser_args(
                win.additional_browser_args.as_deref(),
                std::env::var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS")
                    .ok()
                    .as_deref(),
            );
            // 作る前と後を記録に書く（前だけが残れば、作る途中で止まったか誤りで終わった。決め133）
            Startup::log_main_window(begun, false);
            // 画面の読み終わりも所要時間つきで記録に（app-client の段1設計 決め146）
            tauri::WebviewWindowBuilder::from_config(app.handle(), &win)?
                .on_page_load(move |_, p| {
                    if p.event() == tauri::webview::PageLoadEvent::Finished {
                        Startup::log_page_loaded(begun);
                    }
                })
                .build()?;
            Startup::log_main_window(begun, true);
            Ok(())
        })
        .invoke_handler(commands::handler())
        .build(context)
        .expect("tauri");
    // 窓の閉じると工程の終わりは輪の受けで扱う（道を1つに。L2 の試験が同じ受けを通る。段1設計 決め173 の段2設計）
    app.run(move |handle, event| match event {
        // 閉じる時（S-01d）：利用者の長い処理の途中は画面が確かめる。止めて待ってから作業の保存、閉じる時の控え、印。
        // 更新の準備ができていれば入れ替えが終わるまで工程を終えない（決め172 (A)・決め173 (D)。「今すぐ再起動して更新」も
        // 窓を閉じるのでここを通る）
        tauri::RunEvent::WindowEvent {
            label,
            event: tauri::WindowEvent::CloseRequested { api, .. },
            ..
        } => {
            let (Some(state), Some(ww)) = (
                handle.try_state::<Arc<App>>(),
                handle.get_webview_window(&label),
            ) else {
                return;
            };
            let webview: &tauri::Webview = ww.as_ref();
            let app = state.inner().clone();
            let (for_close, for_install) = (app.clone(), app.clone());
            close::on_close_requested(
                &webview.window(),
                &api,
                &close_state,
                || Startup::close_requested(&app),
                move || matches!(Startup::on_close(&for_close), Ok(true)),
                move |h| async move { bridge::install_staged(&h, &for_install).await },
            );
        }
        // 工程の終わり（macOS のメニューの終了・ログアウト、Windows の電源断、信号、記録を消した後の終了）：閉じる時の
        // 流れが済んでいなければ OS の終了の流れ（第9章 4.1。決め173 (F)）
        tauri::RunEvent::Exit => {
            if let Some(state) = handle.try_state::<Arc<App>>() {
                close::on_exit(&close_state, || {
                    let _ = Startup::on_os_exit(&state);
                });
            }
        }
        _ => {}
    });
}

/// 受け渡し（deep link）の取り込みは裏のスレッドで（ZIP の確かめと時刻証明の網の呼びで主スレッドを止めない。第1章 10.5。
/// P-14 の段1設計 決め17）。結果は中心が知らせにする（決め16）。
fn open_link_in_background(app: &Arc<App>, url: String) {
    let a = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _ = app_client::osbridge::OsBridgeOps::deep_link(&a, &url);
    });
}

fn hostname() -> String {
    std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .unwrap_or_else(|_| "この端末".into())
}

fn core_identity_os_available() -> bool {
    core_identity_keystore_probe()
}

/// Flatpak の中で Secret の portal からアプリの秘密を取り、鍵のファイルの合言葉の代わりの字を導く（core-identity の
/// 段1設計 決め43）。portal が返した token は次の起動のために置く。Flatpak の外・取れない時は無し（今の道）。
#[cfg(target_os = "linux")]
fn portal_keystore_passphrase(data_dir: &std::path::Path) -> Option<zeroize::Zeroizing<String>> {
    use core_identity::keystore::{portal_passphrase, portal_token_file};
    if !core_common::sandbox::in_flatpak(std::path::Path::new("/")) {
        return None;
    }
    let conn = zbus::blocking::Connection::session().ok()?;
    let token_file = portal_token_file(data_dir);
    let token = std::fs::read_to_string(&token_file).ok();
    // 鍵束が閉じている系では portal が利用者に鍵束の合言葉を尋ねるので、打つ間を待つ（2分。尋ねない時はすぐ返る）
    match core_identity::portal_secret::retrieve(
        &conn,
        token.as_deref().map(str::trim),
        std::time::Duration::from_secs(120),
    ) {
        Ok((secret, new_token)) => {
            if let Some(t) = new_token {
                let written = token_file
                    .parent()
                    .map(std::fs::create_dir_all)
                    .transpose()
                    .and_then(|_| std::fs::write(&token_file, t));
                if let Err(e) = written {
                    tracing::warn!(error = %e, "could not keep the secret portal token");
                }
            }
            Some(portal_passphrase(&secret))
        }
        Err(e) => {
            tracing::warn!(error_number = %e.number_text(), "secret portal");
            None
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn portal_keystore_passphrase(_data_dir: &std::path::Path) -> Option<zeroize::Zeroizing<String>> {
    None
}

fn core_identity_keystore_probe() -> bool {
    // Secret Service の有無（第2章 7.5）：core-identity の OsStore::available（段2設計 2026-10-11）
    core_identity::keystore::OsStore::available()
}
