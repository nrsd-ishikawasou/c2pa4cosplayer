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
    fn notify(&self, kind: &str, title: &str, body: &str) {
        use tauri_plugin_notification::NotificationExt;
        // Flatpak の版は通知の portal へ（plugin の Linux の道は砂箱の許しの外。app-client の段1設計 決め142）。id は
        // 種類の名と通し番号（同じ id は前の知らせを置き換えるので重ねない）
        #[cfg(target_os = "linux")]
        if core_common::sandbox::in_flatpak(std::path::Path::new("/")) {
            static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let sent = zbus::blocking::Connection::session()
                .map_err(|e| e.to_string())
                .and_then(|conn| {
                    app_client::osbridge::OsBridgeOps::portal_notify(
                        &conn,
                        &format!("{kind}-{n}"),
                        title,
                        body,
                    )
                });
            if let Err(e) = sent {
                tracing::warn!(error = %e, "notification portal");
            }
            return;
        }
        #[cfg(not(target_os = "linux"))]
        let _ = kind;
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
    /// 窓を表示している画面の接続口の名（第4章 14.3。app-client の段1設計 決め117）。Linux だけ。
    fn display_output(&self) -> Option<String> {
        #[cfg(target_os = "linux")]
        {
            linux_display_output(&self.0)
        }
        #[cfg(not(target_os = "linux"))]
        {
            None
        }
    }
}

/// 主の窓（設定の最初の窓。main.rs の setup で作る）が載る画面の接続口の名。GTK の `gdk_screen_get_monitor_plug_name`
/// （Wayland でも X11 でも `DP-1` 等。gtk-rs 0.18 は包まないので gdk-sys で呼ぶ。colord-gtk の cd-window.c の GTK3 の道と
/// 同じ）。GTK は主スレッドだけで呼べるので、主スレッドでなければ主スレッドへ渡して1秒まで待つ（主スレッドが長い同期の
/// 命令を走らせている間は名が取れず、core-image は名を使わない道で取る）。
#[cfg(target_os = "linux")]
fn linux_display_output(handle: &AppHandle) -> Option<String> {
    use tauri::Manager;
    let label = handle.config().app.windows.first()?.label.clone();
    let win = handle.get_webview_window(&label)?;
    let look = move || -> Option<String> {
        use gtk::glib::translate::{from_glib_full, ToGlibPtr};
        use gtk::prelude::*;
        let gdk_win = win.gtk_window().ok()?.window()?;
        let display = gdk_win.display();
        let monitor = display.monitor_at_window(&gdk_win)?;
        let n =
            (0..display.n_monitors()).find(|i| display.monitor(*i).as_ref() == Some(&monitor))?;
        let screen = gdk_win.screen();
        // SAFETY: `screen` は生きた GdkScreen。戻りは新しく確保された字（transfer full）か NULL で、`from_glib_full` が
        // 受け持って解く
        let name: Option<gtk::glib::GString> = unsafe {
            from_glib_full(gdk_sys::gdk_screen_get_monitor_plug_name(
                screen.to_glib_none().0,
                n,
            ))
        };
        name.map(|s| s.to_string())
    };
    if gtk::is_initialized_main_thread() {
        return look();
    }
    let (tx, rx) = std::sync::mpsc::channel();
    handle
        .run_on_main_thread(move || {
            let _ = tx.send(look());
        })
        .ok()?;
    rx.recv_timeout(std::time::Duration::from_secs(1))
        .ok()
        .flatten()
}

/// 置いた物で入れ替える（第9章 4.1 の5・4.3。app-client の段1設計 決め137）。確かめて置いた物のバイトを、SHA-256 を照らし
/// 直して plugin の `install` に渡す。tauri-plugin-updater 2.13.3 の `Update` は案内の取得の答えからしか作れないので、版と
/// 電子署名だけの案内を 127.0.0.1 で1度だけ渡す（plugin は網に出ない。ネットの無い次の起動・持ち出しキットでも入る）。
/// 入れ替えたら真（呼ぶ側が再起動する。Windows は `install` の中で工程が終わる）。
pub async fn install_staged(handle: &AppHandle, app: &Arc<App>) -> bool {
    use tauri_plugin_updater::UpdaterExt;
    let up = app_client::updater::Updater::new(app);
    let Some(staged) = up.staged() else {
        return false;
    };
    let Ok(bytes) = up.read_staged(&staged) else {
        return false;
    };
    let Ok(manifest) = app_client::updater::serve_install_manifest(&staged) else {
        return false;
    };
    let Ok(builder) = handle.updater_builder().endpoints(vec![manifest.url]) else {
        return false;
    };
    let Ok(updater) = builder
        .no_proxy()
        .timeout(std::time::Duration::from_secs(10))
        .build()
    else {
        return false;
    };
    let update = match updater.check().await {
        Ok(Some(u)) if u.version == staged.version => u,
        _ => return false,
    };
    if update.install(&bytes).is_err() {
        return false;
    }
    let _ = up.clear_staged();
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
