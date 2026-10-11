// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! OS との接点（第10章 8、第1章 10.10、第6章 2.2.2。段1設計 8）：deep-link、監視のフォルダー、drop、通知、開く、選ぶ。実体は app-tauri の plugin。

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use core_common::error::Event;
use core_common::url::AppUrl;

use crate::events::Event as Ev;
use crate::guard::Guard;
use crate::{inp, App};

/// 実体（app-tauri が plugin で実装。試験は記憶）。
pub trait OsBridge: Send + Sync {
    /// OS の通知（完了と期限だけ）。
    fn notify(&self, kind: &str, text: &str);
    fn open_url(&self, url: &str) -> Result<(), Event>;
    fn open_mailto(&self, to: &str, subject: &str, body: &str) -> Result<(), Event>;
    fn pick_files(&self, filter: &[&str]) -> Vec<PathBuf>;
    fn pick_folder(&self) -> Option<PathBuf>;
    fn restart(&self);
    fn exit(&self);
}

#[derive(Default)]
pub struct RecordingBridge {
    pub calls: Mutex<Vec<String>>,
    pub pick_files_result: Mutex<Vec<PathBuf>>,
    pub pick_folder_result: Mutex<Option<PathBuf>>,
}

impl RecordingBridge {
    pub fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.calls.lock().unwrap())
    }
}

impl OsBridge for RecordingBridge {
    fn notify(&self, kind: &str, text: &str) {
        self.calls
            .lock()
            .unwrap()
            .push(format!("notify:{kind}:{text}"));
    }
    fn open_url(&self, url: &str) -> Result<(), Event> {
        self.calls.lock().unwrap().push(format!("open_url:{url}"));
        Ok(())
    }
    fn open_mailto(&self, to: &str, subject: &str, _body: &str) -> Result<(), Event> {
        self.calls
            .lock()
            .unwrap()
            .push(format!("open_mailto:{to}:{subject}"));
        Ok(())
    }
    fn pick_files(&self, _filter: &[&str]) -> Vec<PathBuf> {
        self.pick_files_result.lock().unwrap().clone()
    }
    fn pick_folder(&self) -> Option<PathBuf> {
        self.pick_folder_result.lock().unwrap().clone()
    }
    fn restart(&self) {
        self.calls.lock().unwrap().push("restart".into());
    }
    fn exit(&self) {
        self.calls.lock().unwrap().push("exit".into());
    }
}

/// mailto の URL の上限（第10章 9）。
pub const MAILTO_MAX: usize = 2000;

/// 利用者の Downloads（第6章 2.2.2 の受け取りの場所）。
pub fn downloads_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)?;
    #[cfg(target_os = "linux")]
    {
        let conf = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".config"))
            .join("user-dirs.dirs");
        if let Ok(text) = std::fs::read_to_string(conf) {
            for line in text.lines() {
                if let Some(v) = line.trim().strip_prefix("XDG_DOWNLOAD_DIR=") {
                    let v = v
                        .trim_matches('"')
                        .replace("$HOME", &home.to_string_lossy());
                    return Some(PathBuf::from(v));
                }
            }
        }
    }
    Some(home.join("Downloads"))
}

/// 監視のフォルダー（拡張の `.wacz` の受け口。利用者が選ぶ。設定 `device.registration.watch_folder`）。
pub const WATCH_FOLDER_KEY: &str = "device.registration.watch_folder";
pub const IMPORTED_WACZ_KEY: &str = "device.registration.imported_wacz";

pub struct OsBridgeOps;

impl OsBridgeOps {
    /// deep-link の確かめ：`import` の path が Downloads か監視のフォルダーの下で、`..` を含まない。
    pub fn check_import_path(app: &App, path: &Path) -> Result<PathBuf, Event> {
        if path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err(inp(20));
        }
        let p = std::path::absolute(path).map_err(|_| inp(20))?;
        let mut roots: Vec<PathBuf> = Vec::new();
        if let Some(d) = downloads_dir() {
            roots.push(d);
        }
        if let Some(w) = app
            .settings
            .get(WATCH_FOLDER_KEY)
            .and_then(|v| v.as_str().map(PathBuf::from))
        {
            roots.push(w);
        }
        if roots.iter().any(|r| p.starts_with(r)) && p.is_file() {
            Ok(p)
        } else {
            Err(inp(20))
        }
    }

    /// B-340：`c2pa4cosplayer://import?path=…`。通れば取り込み（core-case）。外れれば INP-020（画面は `pick_files` を促す）。
    pub fn deep_link(
        app: &Arc<App>,
        url: &str,
    ) -> Result<crate::commands::cases::CaptureView, Event> {
        let AppUrl::Import { path } = AppUrl::parse(url)? else {
            return Err(inp(7));
        };
        let p = Self::check_import_path(app, &path)?;
        Guard::allow(app, std::slice::from_ref(&p));
        crate::commands::cases::import_capture(app, &p)
    }

    /// 窓への drop（第10章 8）：画面ごとの受け先は画面が決める。
    pub fn drop(app: &App, paths: &[PathBuf], screen: Option<&str>) {
        Guard::allow(app, paths);
        app.events().emit(Ev::DroppedFiles {
            paths: paths.to_vec(),
            screen: screen.map(|s| s.to_string()),
        });
    }

    /// 監視のフォルダーの新しい `.wacz`（起動時と5秒ごと。見た物の名前は設定 `device.registration.imported_wacz` に残す）。
    pub fn scan_watch_folder(app: &Arc<App>) -> Vec<PathBuf> {
        let Some(dir) = app
            .settings
            .get(WATCH_FOLDER_KEY)
            .and_then(|v| v.as_str().map(PathBuf::from))
        else {
            return Vec::new();
        };
        let mut seen: Vec<String> = app
            .settings
            .get(IMPORTED_WACZ_KEY)
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default();
        let mut imported = Vec::new();
        let Ok(rd) = std::fs::read_dir(&dir) else {
            return imported;
        };
        for e in rd.flatten() {
            let p = e.path();
            let name = crate::file_name(&p);
            if !name.ends_with(".wacz") || seen.contains(&name) {
                continue;
            }
            Guard::allow(app, std::slice::from_ref(&p));
            if crate::commands::cases::import_capture(app, &p).is_ok() {
                imported.push(p);
            }
            seen.push(name);
        }
        let _ = app.settings.set(
            IMPORTED_WACZ_KEY,
            serde_json::to_value(&seen).unwrap_or_default(),
        );
        imported
    }

    /// mailto の文面（2,000 文字まで。超えれば「写す」だけ）。
    pub fn mailto_url(to: &str, subject: &str, body: &str) -> Option<String> {
        let enc = |s: &str| {
            url::form_urlencoded::byte_serialize(s.as_bytes())
                .collect::<String>()
                .replace('+', "%20")
        };
        let u = format!("mailto:{to}?subject={}&body={}", enc(subject), enc(body));
        (u.chars().count() <= MAILTO_MAX).then_some(u)
    }
}
