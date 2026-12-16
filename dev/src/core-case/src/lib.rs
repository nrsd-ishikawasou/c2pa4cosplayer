// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! core-case（業務）。dev/docs/jp/ブロック/core-case.md の外側。決めは claude_plan/loop/core-case/段1設計.md。
//! 下は core-common・core-store・core-net・core-hash・core-image・core-identity・core-mark・core-render・core-rights・core-sign。

pub mod bundle;
pub mod capture;
pub mod cases;
pub mod html;
pub mod matcher;
pub mod model;
pub mod registrar;
pub mod status;
pub mod wacz;
pub mod warc;
pub mod whois;

#[cfg(any(test, feature = "test-support"))]
pub mod testing;
#[cfg(test)]
mod tests;

use std::sync::Arc;

use core_common::error::{Category, Event};
use core_common::text::Lang;
use core_identity::identity::IdentityStore;
use core_identity::keystore::Keystore;
use core_mark::Watermark;
use core_net::dns::Dns;
use core_net::http::Http;
use core_sign::timestamps::Timestamps;
use core_store::chain::Chain;
use core_store::paths::Paths;

pub(crate) fn cas(n: u16) -> Event {
    Event::new(Category::CAS, n)
}
pub(crate) fn sto(n: u16) -> Event {
    Event::new(Category::STO, n)
}

pub const APP_NAME: &str = "c2pa4cosplayer";
pub const SCHEMA_CASE: &str = "nrsd.case/1";
pub const SCHEMA_STATUS: &str = "nrsd.status/1";
pub const SCHEMA_PROGRESS: &str = "nrsd.case_progress/1";
/// 1件の証拠の合計の上限（第6章 2.4。初期値）。
pub const EVIDENCE_LIMIT: u64 = 1024 * 1024 * 1024;
/// 転載ページと画像の1つの上限（第1章 4.2）。
pub const PAGE_LIMIT: u64 = 50 * 1024 * 1024;
/// 取得する画像の数（第6章 2.2）。
pub const IMAGE_PICK: usize = 5;
/// 拡張の `.wacz` の上限（第6章 2.2.2）。
pub const WACZ_MAX_ENTRIES: u32 = 200;
pub const WACZ_MAX_BYTES: u64 = 400 * 1024 * 1024;
/// 画面の画像の日時と登録の日時の差の目安（第6章 2.2.2。初期値）。
pub const SCREENSHOT_DATE_GAP_SECS: i64 = 24 * 3600;
/// 拡張とアプリの互換の表（第6章 2.2.2）。
pub const COMPAT_YAML: &str = include_str!("../../../compat.yaml");
pub const WARC_TOOL: &str = "warc/0.4.0";

pub(crate) fn now() -> time::OffsetDateTime {
    core_common::clock::now()
}
pub(crate) fn rfc3339(t: time::OffsetDateTime) -> String {
    t.replace_nanosecond(0)
        .unwrap_or(t)
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}
pub(crate) fn now_rfc3339() -> String {
    rfc3339(now())
}
pub(crate) fn parse_rfc3339(s: &str) -> Option<time::OffsetDateTime> {
    time::OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339).ok()
}

/// OS のごみ箱へ移す口（取り下げた事件の証拠のフォルダー。第6章 7）。本番は `OsTrash`、app-client は `OsBridge` を通し、
/// 試験は試験の場所の中へ移す（利用者の本物のごみ箱に触らない。段1設計 決め54）。
pub trait TrashBin: Send + Sync {
    fn trash(&self, path: &std::path::Path) -> Result<(), String>;
}

/// OS のごみ箱（trash の crate。Linux は freedesktop の Trash の仕様）。macOS は Finder に AppleScript で頼む既定の方式
/// （利用者に追加の許しを求めることがある）でなく、許しの要らない NSFileManager の `trashItemAtURL` で移す（段1設計
/// 決め58）。Flatpak の版は砂箱の `XDG_DATA_HOME` の下のごみ箱でなく、portal で机のごみ箱へ移す（決め59）。
pub struct OsTrash;

impl TrashBin for OsTrash {
    fn trash(&self, path: &std::path::Path) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        {
            use trash::macos::{DeleteMethod, TrashContextExtMacos};
            let mut ctx = trash::TrashContext::default();
            ctx.set_delete_method(DeleteMethod::NsFileManager);
            ctx.delete(path).map_err(|e| e.to_string())
        }
        #[cfg(target_os = "linux")]
        {
            if core_common::sandbox::in_flatpak(std::path::Path::new("/")) {
                let conn = zbus::blocking::Connection::session().map_err(|e| e.to_string())?;
                return portal_trash(&conn, path);
            }
            trash::delete(path).map_err(|e| e.to_string())
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        {
            trash::delete(path).map_err(|e| e.to_string())
        }
    }
}

/// xdg-desktop-portal の `org.freedesktop.portal.Trash.TrashFile(h) → u`（1 は移した、0 は移せなかった。版1）に、
/// O_PATH で開いたフォルダーを渡す。portal は O_PATH の fd を書けるかで受け（普通の fd ではフォルダーを書ける形で
/// 開けない）、O_NOFOLLOW の付いた O_PATH は断る（flatpak/xdg-desktop-portal の desktop-portal/trash.c・
/// shared/xdp-app-info.c。段1設計 決め59）。
#[cfg(target_os = "linux")]
pub(crate) fn portal_trash(
    conn: &zbus::blocking::Connection,
    path: &std::path::Path,
) -> Result<(), String> {
    use std::os::unix::fs::OpenOptionsExt;
    let f = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_PATH)
        .open(path)
        .map_err(|e| e.to_string())?;
    let reply = conn
        .call_method(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            Some("org.freedesktop.portal.Trash"),
            "TrashFile",
            &(zbus::zvariant::Fd::from(&f),),
        )
        .map_err(|e| e.to_string())?;
    match reply.body().deserialize::<u32>() {
        Ok(1) => Ok(()),
        Ok(n) => Err(format!("the trash portal answered {n}")),
        Err(e) => Err(e.to_string()),
    }
}

/// 本ブロックが呼ぶ下の部品（呼ぶ側 app-client が組む）。
pub struct CaseEnv {
    pub paths: Paths,
    pub chain: Arc<Chain>,
    pub identity: Arc<IdentityStore>,
    pub keystore: Arc<Keystore>,
    /// 無ければオフライン（取得は `Unreachable`、時刻証明は保留）。
    pub http: Option<Arc<Http>>,
    pub dns: Option<Arc<Dns>>,
    pub watermark: Option<Arc<dyn Watermark>>,
    pub timestamps: Arc<Timestamps>,
    pub app_version: String,
    /// 転載ページの要求の見出し（WebView の値。第1章 4.2）。
    pub page_user_agent: String,
    pub page_accept_language: String,
    pub lang: Lang,
    /// 承認書・共同の権利の書面の発行者の個人のルート（SHA-256）。
    pub known_roots: Vec<String>,
    /// 1件の証拠の合計の上限（`EVIDENCE_LIMIT`。試験で小さくする）。
    pub evidence_limit: u64,
    /// 取り下げた事件の証拠を移すごみ箱（段1設計 決め54）。
    pub trash: Arc<dyn TrashBin>,
}

impl CaseEnv {
    pub(crate) fn cases_dir(&self) -> std::path::PathBuf {
        self.paths.data_dir().join("cases")
    }
    pub(crate) fn case_dir(&self, id: &str) -> std::path::PathBuf {
        self.cases_dir().join(id)
    }
    pub fn software(&self) -> String {
        format!("{APP_NAME}/{}", self.app_version)
    }
}
