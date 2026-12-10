// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! `EventSink`・`OsBridge` の Tauri の実装（B-294、B-336、B-339、B-331）。

use std::path::PathBuf;
use std::sync::Arc;

use app_client::events::{Event, EventSink};
use app_client::osbridge::OsBridge;
use app_client::App;
use core_common::error::{Category, Event as Ev};
use tauri::{AppHandle, Emitter};

pub struct TauriSink(pub AppHandle);

impl EventSink for TauriSink {
    fn emit(&self, e: Event) {
        let name = e.name();
        let _ = self.0.emit(name, e);
    }
}

pub struct TauriBridge(pub AppHandle);

impl OsBridge for TauriBridge {
    fn notify(&self, _kind: &str, title: &str, body: &str) {
        use tauri_plugin_notification::NotificationExt;
        // 題と本文は利用者の言語の文（app-client の `notify_text`。段1設計 決め40 (d)）
        let _ = self
            .0
            .notification()
            .builder()
            .title(title)
            .body(body)
            .show();
    }
    fn open_url(&self, url: &str) -> Result<(), Ev> {
        use tauri_plugin_opener::OpenerExt;
        self.0
            .opener()
            .open_url(url, None::<&str>)
            .map_err(|_| Ev::new(Category::INP, 7))
    }
    fn open_mailto(&self, to: &str, subject: &str, body: &str) -> Result<(), Ev> {
        let u = app_client::osbridge::OsBridgeOps::mailto_url(to, subject, body)
            .ok_or_else(|| Ev::new(Category::INP, 24))?;
        self.open_url(&u)
    }
    fn pick_files(&self, filter: &[&str]) -> Vec<PathBuf> {
        use tauri_plugin_dialog::DialogExt;
        let mut d = self.0.dialog().file();
        if !filter.is_empty() {
            d = d.add_filter("files", filter);
        }
        d.blocking_pick_files()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|f| f.into_path().ok())
            .collect()
    }
    fn pick_folder(&self) -> Option<PathBuf> {
        use tauri_plugin_dialog::DialogExt;
        self.0
            .dialog()
            .file()
            .blocking_pick_folder()
            .and_then(|f| f.into_path().ok())
    }
    fn pick_folder_from(&self, start: &std::path::Path) -> Option<PathBuf> {
        use tauri_plugin_dialog::DialogExt;
        let mut d = self.0.dialog().file();
        if start.is_dir() {
            d = d.set_directory(start);
        }
        d.blocking_pick_folder().and_then(|f| f.into_path().ok())
    }
    fn restart(&self) {
        self.0.restart();
    }
    fn exit(&self) {
        self.0.exit(0);
    }
}

/// 控えた配布物で入れ替える（tauri-plugin-updater の `install`。第9章 4.1 の5）。入れ替えたら真（呼ぶ側が再起動する）。
/// plugin に検証済みの配布物の場所を渡す形は plugin の版で異なる（要実測）。ここでは案内を再び引いて plugin に取得と検証を任せる。
pub async fn install_staged(handle: &AppHandle, app: &Arc<App>) -> bool {
    use tauri_plugin_updater::UpdaterExt;
    let Some(staged) = app_client::updater::Updater::new(app).staged() else {
        return false;
    };
    let Ok(updater) = handle.updater() else {
        return false;
    };
    let Ok(Some(update)) = updater.check().await else {
        return false;
    };
    if update.version != staged.version
        || update.download_and_install(|_, _| {}, || {}).await.is_err()
    {
        return false;
    }
    let _ = app_client::updater::Updater::new(app).clear_staged();
    true
}

/// 閉じる時の入れ替え（裏で走らせ、入れ替えたら再起動）。
pub fn install_staged_update(handle: &AppHandle, app: &Arc<App>) {
    let h = handle.clone();
    let a = app.clone();
    tauri::async_runtime::spawn(async move {
        if install_staged(&h, &a).await {
            h.restart();
        }
    });
}
