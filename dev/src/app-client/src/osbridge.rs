// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! OS との接点（第10章 8、第1章 10.10、第6章 2.2.2。段1設計 8）：deep-link、監視のフォルダー、drop、通知、開く、選ぶ。実体は app-tauri の plugin。

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use core_common::error::{Arg, Event};
use core_common::url::AppUrl;
use core_identity::osauth::{AuthOutcome, OsAuth};

use crate::events::Event as Ev;
use crate::guard::Guard;
use crate::{inp, App};

/// OS の知らせ（題と本文は文言 `core.client.notify.<名>.title`・`.body`。第10章 5 の鍵の形。段1設計 決め40 (d)）。
pub fn notify_text(app: &App, name: &str) {
    let lang = app.lang();
    let t = |part: &str| {
        core_common::text::text(
            &format!("core.client.notify.{name}.{part}"),
            &Default::default(),
            lang,
        )
    };
    app.os.notify(name, &t("title"), &t("body"));
}

/// 実体（app-tauri が plugin で実装。試験は記憶）。
pub trait OsBridge: Send + Sync {
    /// OS の通知（完了と期限だけ）。`kind` は種類の名（記録と試験）、`title`・`body` は利用者の言語の文（段1設計 決め40）。
    fn notify(&self, kind: &str, title: &str, body: &str);
    fn open_url(&self, url: &str) -> Result<(), Event>;
    fn open_mailto(&self, to: &str, subject: &str, body: &str) -> Result<(), Event>;
    fn pick_files(&self, filter: &[&str]) -> Vec<PathBuf>;
    fn pick_folder(&self) -> Option<PathBuf>;
    /// 始めの場所を決めてフォルダーを選ぶ（訂正版の置き場所の既定。第5章 2.4。段1設計 決め51）。実体の無い所は始めの
    /// 場所を使わない。
    fn pick_folder_from(&self, start: &Path) -> Option<PathBuf> {
        let _ = start;
        self.pick_folder()
    }
    fn restart(&self);
    fn exit(&self);
    /// OS の本人の確かめ（第2章 7.4）。`reason` は名（記録と試験）、`text` は窓に示す利用者の言語の文（段1設計 決め35）。
    /// 実体は core-identity の `OsAuth`（試験は決めた答え）。
    fn user_verify(&self, enabled: bool, reason: &str, text: &str) -> Result<AuthOutcome, Event> {
        let _ = reason;
        OsAuth::os_user_verify(enabled, text)
    }
    /// polkit の無い Linux の OS の利用者のパスワード（PAM のサービス `login`。第2章 7.4）。
    fn verify_password(&self, password: &str) -> Result<AuthOutcome, Event> {
        OsAuth::verify_with_password(password)
    }
    /// OS のごみ箱へ移す（取り下げた事件の証拠。第6章 7。段1設計 決め116）。既定は trash の crate。試験の橋は試験の場所の
    /// 中へ移す（利用者の本物のごみ箱に触らない）。
    fn trash(&self, path: &Path) -> Result<(), String> {
        core_case::TrashBin::trash(&core_case::OsTrash, path)
    }
    /// 窓を表示している画面の接続口の名（第4章 14.3。例 `DP-1`）。殻の Linux だけが GTK から取る（段1設計 決め117）。
    fn display_output(&self) -> Option<String> {
        None
    }
    /// その画面の ICC（第4章 14.3。B-071）。試験の橋は試験が置いた ICC を返し、本物の画面を読まない。
    fn display_icc(&self, output: Option<&str>) -> Option<Vec<u8>> {
        core_image::display_icc::display_icc(output)
    }
}

/// `CaseEnv` のごみ箱の口を `OsBridge` へ委ねる（段1設計 決め116）。
pub struct BridgeTrash(pub Arc<dyn OsBridge>);

impl core_case::TrashBin for BridgeTrash {
    fn trash(&self, path: &Path) -> Result<(), String> {
        self.0.trash(path)
    }
}

/// 本人の確かめの印の長さ（`verify_os_password` で通した後、次の1つの確かめを通す。段1設計 決め35）。
const OS_PASSWORD_GRACE: std::time::Duration = std::time::Duration::from_secs(60);

/// OS の本人の確かめ（第2章 7.4。G-20 の設定で切れる）：C2PA署名（一括の書き出しの開始）、書類の作成、控えの取り込み、
/// 端末のリンク、相手を確認済みにする、この端末の記録を消す、確かめを切る設定の直前に呼ぶ。`reason` は名で、窓の文は
/// 文言 `core.client.osauth.<名>`（第10章 5 の中心の文の鍵）。polkit の無い Linux（`NeedsPassword`）は、直前に `verify_os_password` で通した印（60秒、
/// 1回）があれば通し、無ければ AUT-016（画面がパスワードを求めて同じ命令をやり直す。段1設計 決め35）。
pub fn os_verify(app: &crate::App, reason: &str) -> Result<(), Event> {
    let enabled = app
        .settings
        .get("device.identity.os_auth")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let text = core_common::text::text(
        &format!("core.client.osauth.{reason}"),
        &Default::default(),
        app.lang(),
    );
    match app.os.user_verify(enabled, reason, &text)? {
        AuthOutcome::Verified | AuthOutcome::NotSupported => Ok(()),
        AuthOutcome::Denied => Err(Event::new(core_common::error::Category::AUT, 3)),
        AuthOutcome::NeedsPassword => match app.os_verified_until.lock().unwrap().take() {
            Some(until) if until > std::time::Instant::now() => Ok(()),
            _ => Err(Event::new(core_common::error::Category::AUT, 16)),
        },
    }
}

/// OS の利用者のパスワードで本人を確かめ、通れば次の1つの確かめを60秒の間通す（`os_verify`。段1設計 決め35）。PAM が
/// 動かない（対応しない）時も通す（core-identity の段1設計 決め29：仕組みの誤りで閉じ込めない）。
pub fn verify_os_password(app: &crate::App, password: &str) -> Result<(), Event> {
    match app.os.verify_password(password)? {
        AuthOutcome::Verified | AuthOutcome::NotSupported => {
            *app.os_verified_until.lock().unwrap() =
                Some(std::time::Instant::now() + OS_PASSWORD_GRACE);
            Ok(())
        }
        _ => Err(Event::new(core_common::error::Category::AUT, 3)),
    }
}

#[derive(Default)]
pub struct RecordingBridge {
    pub calls: Mutex<Vec<String>>,
    pub pick_files_result: Mutex<Vec<PathBuf>>,
    pub pick_folder_result: Mutex<Option<PathBuf>>,
    /// OS の本人の確かめの答え（無ければ通る）。
    pub verify_result: Mutex<Option<AuthOutcome>>,
    /// ごみ箱の代わりのフォルダー（試験の場所の中。無ければ移さずに誤りを返す。利用者のごみ箱に触らない）。
    pub trash_dir: Mutex<Option<PathBuf>>,
    /// 窓の画面の名と ICC（既定は両方 None＝sRGB。L1 の結果を機械の画面に依らせない。段1設計 決め117）。
    pub display: Mutex<(Option<String>, Option<Vec<u8>>)>,
}

impl RecordingBridge {
    pub fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.calls.lock().unwrap())
    }
}

impl OsBridge for RecordingBridge {
    fn notify(&self, kind: &str, _title: &str, body: &str) {
        self.calls
            .lock()
            .unwrap()
            .push(format!("notify:{kind}:{body}"));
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
    fn user_verify(&self, enabled: bool, reason: &str, _text: &str) -> Result<AuthOutcome, Event> {
        if !enabled {
            return Ok(AuthOutcome::Verified);
        }
        self.calls
            .lock()
            .unwrap()
            .push(format!("user_verify:{reason}"));
        Ok(self
            .verify_result
            .lock()
            .unwrap()
            .unwrap_or(AuthOutcome::Verified))
    }
    /// 試験：パスワードが `correct` なら通る。
    fn verify_password(&self, password: &str) -> Result<AuthOutcome, Event> {
        self.calls.lock().unwrap().push("verify_password".into());
        Ok(if password == "correct" {
            AuthOutcome::Verified
        } else {
            AuthOutcome::Denied
        })
    }
    /// 試験：`trash_dir`（試験の場所の中）へ移す。`calls` には記録しない（既にある試験の完全一致の言明を崩さない）。
    fn trash(&self, path: &Path) -> Result<(), String> {
        let dir = self
            .trash_dir
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| "no trash dir in tests".to_string())?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "trashed".into());
        let mut dest = dir.join(&name);
        let mut n = 1;
        while dest.exists() {
            dest = dir.join(format!("{name}.{n}"));
            n += 1;
        }
        std::fs::rename(path, &dest).map_err(|e| e.to_string())
    }
    /// 試験：置いた名と ICC を返す（渡された名は見ない。`calls` には記録しない）。
    fn display_output(&self) -> Option<String> {
        self.display.lock().unwrap().0.clone()
    }
    fn display_icc(&self, _output: Option<&str>) -> Option<Vec<u8>> {
        self.display.lock().unwrap().1.clone()
    }
}

/// 引き継ぎの窓の OS との接点：OS の知らせだけ出さない（tauri-plugin-notification 2.6.0 は構成の識別子を Windows の
/// AUMID と macOS の `set_application` に使い（desktop.rs 123・496・501〜505行）、引き継ぎの窓の識別子は OS に登録されて
/// いない。core-backup の段2設計 12・実装の敵対的監査 BM21）。ほかは元の実体へ渡す。
pub struct QuietNotify(pub Arc<dyn OsBridge>);

impl OsBridge for QuietNotify {
    fn notify(&self, _kind: &str, _title: &str, _body: &str) {}
    fn open_url(&self, url: &str) -> Result<(), Event> {
        self.0.open_url(url)
    }
    fn open_mailto(&self, to: &str, subject: &str, body: &str) -> Result<(), Event> {
        self.0.open_mailto(to, subject, body)
    }
    fn pick_files(&self, filter: &[&str]) -> Vec<PathBuf> {
        self.0.pick_files(filter)
    }
    fn pick_folder(&self) -> Option<PathBuf> {
        self.0.pick_folder()
    }
    fn restart(&self) {
        self.0.restart()
    }
    fn exit(&self) {
        self.0.exit()
    }
    fn user_verify(&self, enabled: bool, reason: &str, text: &str) -> Result<AuthOutcome, Event> {
        self.0.user_verify(enabled, reason, text)
    }
    fn verify_password(&self, password: &str) -> Result<AuthOutcome, Event> {
        self.0.verify_password(password)
    }
    fn trash(&self, path: &Path) -> Result<(), String> {
        self.0.trash(path)
    }
    fn display_output(&self) -> Option<String> {
        self.0.display_output()
    }
    fn display_icc(&self, output: Option<&str>) -> Option<Vec<u8>> {
        self.0.display_icc(output)
    }
}

/// mailto の URL の上限（第10章 9）。
pub const MAILTO_MAX: usize = 2000;

/// 利用者の Downloads（第6章 2.2.2 の受け取りの場所）。Windows は Known Folder（移した場所も。P-14 の段1設計 決め15）、
/// Linux は `user-dirs.dirs` の `XDG_DOWNLOAD_DIR`、macOS と求められない時は `~/Downloads`。
pub fn downloads_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    if let Some(d) = crate::known_folder::downloads() {
        return Some(d);
    }
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)?;
    #[cfg(target_os = "linux")]
    {
        let conf = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".config"))
            .join("user-dirs.dirs");
        if let Some(d) = std::fs::read_to_string(conf)
            .ok()
            .and_then(|text| user_dirs_download(&home, &text))
        {
            return Some(d);
        }
    }
    Some(home.join("Downloads"))
}

/// `user-dirs.dirs` の `XDG_DOWNLOAD_DIR`（引用符を外し `$HOME` を置き換える）。xdg-user-dirs の書く `$HOME/…` の形も、
/// Flatpak が砂箱に書く絶対の道の形（P-14 の段1設計 決め22）も読む。
#[cfg(any(target_os = "linux", test))]
pub(crate) fn user_dirs_download(home: &Path, text: &str) -> Option<PathBuf> {
    text.lines().find_map(|line| {
        line.trim().strip_prefix("XDG_DOWNLOAD_DIR=").map(|v| {
            PathBuf::from(
                v.trim_matches('"')
                    .replace("$HOME", &home.to_string_lossy()),
            )
        })
    })
}

/// 監視のフォルダー（拡張の `.wacz` の受け口。利用者が G-20 で選ぶ。設定 `device.registration.watch_folder`）。
pub const WATCH_FOLDER_KEY: &str = "device.registration.watch_folder";
pub const IMPORTED_WACZ_KEY: &str = "device.registration.imported_wacz";
/// 拡張の置き場の名（拡張は `<ダウンロードの場所>/c2pa4cosplayer/` に置く。P-14 の段1設計 決め3）。
pub const CAPTURE_DIR: &str = "c2pa4cosplayer";
/// 届いた拡張の記録（G-21 の知らせの行。端末ごと。P-14 の段1設計 決め16）。
pub const ARRIVED_KEY: &str = "device.registration.arrived";

/// 監視する場所（P-14 の段1設計 決め14）：選んだ所とその下の `c2pa4cosplayer/`。選んでいない時は Downloads の下の
/// `c2pa4cosplayer/`。
pub fn watch_dirs(setting: Option<PathBuf>, downloads: Option<PathBuf>) -> Vec<PathBuf> {
    match setting {
        Some(d) => vec![d.clone(), d.join(CAPTURE_DIR)],
        None => downloads
            .map(|d| vec![d.join(CAPTURE_DIR)])
            .unwrap_or_default(),
    }
}

/// 届いた拡張の記録の行（設定 `device.registration.arrived`。G-21 の知らせの項目と G-14 の入力の元。P-14 の段1設計
/// 決め16）。鍵は元のファイルの SHA-256（取り込みの写しのハッシュは時刻証明で毎回変わる。P-14 の段2設計 RY6）。
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Arrival {
    pub path: PathBuf,
    pub sha256: String,
    #[serde(default)]
    pub page_url: Option<String>,
    #[serde(default)]
    pub host: Option<String>,
    pub at: String,
}

impl Arrival {
    /// 知らせの文言の `{host}`（頁のホスト。無ければファイルの名。文言を空の括弧にしない）。
    pub fn label(&self) -> String {
        self.host
            .clone()
            .unwrap_or_else(|| crate::file_name(&self.path))
    }
}

pub fn arrivals(app: &App) -> Vec<Arrival> {
    app.settings
        .get(ARRIVED_KEY)
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}

/// 合う行を消す（既読・その記録での登録の後）。
pub fn forget_arrivals(app: &App, pred: impl Fn(&Arrival) -> bool) {
    let rows = arrivals(app);
    let kept: Vec<Arrival> = rows.iter().filter(|a| !pred(a)).cloned().collect();
    if kept.len() != rows.len() {
        let _ = app
            .settings
            .set(ARRIVED_KEY, serde_json::to_value(&kept).unwrap_or_default());
    }
}

/// 取り込めた記録を行にし（同じ SHA-256 は置き換え）、知らせる。
fn arrive(app: &App, v: &crate::commands::cases::CaptureView, sha256: String) {
    let host = v
        .page_url
        .as_deref()
        .and_then(|u| url::Url::parse(u).ok())
        .and_then(|u| u.host_str().map(str::to_string));
    let a = Arrival {
        path: v.path.clone(),
        sha256,
        page_url: v.page_url.clone(),
        host,
        at: crate::rfc3339(crate::now()),
    };
    let mut rows = arrivals(app);
    rows.retain(|r| r.sha256 != a.sha256);
    rows.push(a.clone());
    let _ = app
        .settings
        .set(ARRIVED_KEY, serde_json::to_value(&rows).unwrap_or_default());
    notify_arrived(app, &a);
}

/// 帯の知らせ（差し込みの `path`・`url` は画面が G-14 を開くのに使う。P-14 の段2設計 項6）。
fn notify_arrived(app: &App, a: &Arrival) {
    app.events().notice(
        "notice.capture_arrived",
        None,
        vec![
            ("host", Arg::Text(a.label())),
            ("path", Arg::Text(a.path.to_string_lossy().into_owned())),
            ("url", Arg::Text(a.page_url.clone().unwrap_or_default())),
        ],
    );
}

fn seen_names(app: &App) -> Vec<String> {
    app.settings
        .get(IMPORTED_WACZ_KEY)
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}

/// 受け渡しで取り込んだ物を監視の見た名前に足す（同じ物を監視がもう一度取り込まない）。
fn mark_seen(app: &App, p: &Path) {
    let mut seen = seen_names(app);
    let name = crate::file_name(p);
    if !seen.contains(&name) {
        seen.push(name);
        let _ = app.settings.set(
            IMPORTED_WACZ_KEY,
            serde_json::to_value(&seen).unwrap_or_default(),
        );
    }
}

fn file_sha256(p: &Path) -> Result<String, Event> {
    core_common::hash::sha256_file(p)
        .map(|h| core_common::hash::hex(&h))
        .map_err(|_| crate::sto(7))
}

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

    /// B-340：`c2pa4cosplayer://import?path=…`。通れば取り込み（core-case）、届いた記録の行と知らせ
    /// `notice.capture_arrived` にする。同じ記録（元のファイルの SHA-256）が既に届いていれば取り込み直さず知らせだけ
    /// （P-14 の段2設計 RY6）。外れた時・確かめに失敗した時は番号つきの知らせ `notice.capture_failed`（画面は G-14 で
    /// ファイルを選ばせる。第6章 2.2.2。P-14 の段1設計 決め16）。殻は裏のスレッドで呼ぶ（決め17）。
    pub fn deep_link(app: &Arc<App>, url: &str) -> Result<(), Event> {
        // 記録を消した後は取り込まない（鍵保管が消せずに鍵が残ると、取り込み・届いた記録の行・設定が消した場所に
        // 書き戻す。段1設計 決め127 の WX18）
        if app.is_wiped() {
            return Err(inp(19));
        }
        let AppUrl::Import { path } = AppUrl::parse(url)? else {
            return Err(inp(7));
        };
        let r: Result<(), Event> = (|| {
            let p = Self::check_import_path(app, &path)?;
            Guard::allow(app, std::slice::from_ref(&p));
            let sha = file_sha256(&p)?;
            if let Some(a) = arrivals(app).into_iter().find(|a| a.sha256 == sha) {
                notify_arrived(app, &a);
                return Ok(());
            }
            let v = crate::commands::cases::import_capture(app, &p)?;
            mark_seen(app, &p);
            arrive(app, &v, sha);
            Ok(())
        })();
        if let Err(e) = &r {
            app.events().notice(
                "notice.capture_failed",
                Some(&e.number_text()),
                vec![("path", Arg::Text(path.to_string_lossy().into_owned()))],
            );
        }
        r
    }

    /// 窓への drop（第10章 8）：画面ごとの受け先は画面が決める。
    pub fn drop(app: &App, paths: &[PathBuf], screen: Option<&str>) {
        Guard::allow(app, paths);
        app.events().emit(Ev::DroppedFiles {
            paths: paths.to_vec(),
            screen: screen.map(|s| s.to_string()),
        });
    }

    /// 監視の場所（`watch_dirs`）の新しい `.wacz`（起動時と5秒ごと。見た物の名前は設定
    /// `device.registration.imported_wacz` に残す）。取り込めた物は届いた記録の行と知らせにする（P-14 の段1設計 決め14・16）。
    pub fn scan_watch_folder(app: &Arc<App>) -> Vec<PathBuf> {
        // 記録を消した後は見回らない（拾う物が無くても見た物の名を設定に書き、消した場所を作り直す。段1設計 決め127）
        if app.is_wiped() {
            return Vec::new();
        }
        let setting = app
            .settings
            .get(WATCH_FOLDER_KEY)
            .and_then(|v| v.as_str().map(PathBuf::from));
        let mut seen = seen_names(app);
        let mut imported = Vec::new();
        for dir in watch_dirs(setting, downloads_dir()) {
            let Ok(rd) = std::fs::read_dir(&dir) else {
                continue;
            };
            let mut paths: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
            paths.sort();
            for p in paths {
                let name = crate::file_name(&p);
                if !name.ends_with(".wacz") || !p.is_file() || seen.contains(&name) {
                    continue;
                }
                Guard::allow(app, std::slice::from_ref(&p));
                if let (Ok(v), Ok(sha)) = (
                    crate::commands::cases::import_capture(app, &p),
                    file_sha256(&p),
                ) {
                    arrive(app, &v, sha);
                    imported.push(p);
                }
                seen.push(name);
            }
        }
        let _ = app.settings.set(
            IMPORTED_WACZ_KEY,
            serde_json::to_value(&seen).unwrap_or_default(),
        );
        imported
    }

    /// Flatpak の版の通知（殻の `notify` が砂箱の中で呼ぶ）。tauri-plugin-notification の Linux の道（notify-rust）は
    /// `org.freedesktop.Notifications` に直に話し、砂箱の既定の許し（自分の名・バス・`org.freedesktop.portal.*`）の外なので、
    /// 通知の portal の `AddNotification(s id, a{sv})` に題と本文を渡す（同じ id は前の知らせを置き換える。段1設計
    /// 決め142）。
    #[cfg(target_os = "linux")]
    pub fn portal_notify(
        conn: &zbus::blocking::Connection,
        id: &str,
        title: &str,
        body: &str,
    ) -> Result<(), String> {
        use zbus::zvariant::Value;
        let notification: std::collections::HashMap<&str, Value<'_>> =
            [("title", Value::from(title)), ("body", Value::from(body))]
                .into_iter()
                .collect();
        conn.call_method(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            Some("org.freedesktop.portal.Notification"),
            "AddNotification",
            &(id, notification),
        )
        .map(|_| ())
        .map_err(|e| e.to_string())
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
