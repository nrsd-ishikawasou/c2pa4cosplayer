// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! app-client（殻の中心の論理）。dev/docs/jp/ブロック/app-client.md の外側。決めは claude_plan/loop/app-client/段1設計.md。
//! Tauri の殻（plugin の登録と `#[tauri::command]` の包み）は dev/src/app-tauri（決め1）。

#[cfg(feature = "bindings")]
pub mod bindings;
pub mod changelog;
/// B-341：OS のコード署名の確かめ（段1設計 決め124）。
pub mod codesign;
pub mod commands;
pub mod events;
pub mod guard;
mod install_location;
pub mod jobs;
pub mod kit;
#[cfg(windows)]
mod known_folder;
pub use core_store::minisign;
pub mod notices;
pub mod os_lang;
pub mod osbridge;
mod remove;
pub mod startup;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
pub mod updater;
pub mod wipe;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

use core_backup::BackupEnv;
use core_case::CaseEnv;
use core_common::clock::Clock;
use core_common::error::{Category, Event};
use core_common::ids::WorkId;
use core_common::progress::Cancel;
use core_common::text::Lang;
use core_identity::identity::IdentityStore;
use core_identity::keystore::{FileStore, Keystore, KeystoreStatus};
use core_mark::onnx::Onnx;
use core_mark::watermark::Watermark;
use core_net::dns::Dns;
use core_net::http::Http;
use core_net::reach::Reachability;
use core_net::scheduler::Scheduler;
use core_net::sources::Sources;
use core_ref::consent::Consent;
use core_ref::fetch::Fetcher;
use core_ref::store::Store;
use core_ref::tuf::Tough;
use core_render::fonts::Fonts;
use core_sign::queue::ExportQueue;
use core_sign::timestamps::Timestamps;
use core_sign::works::Works;
use core_store::chain::{Chain, ClockSource};
use core_store::paths::Paths;
use core_store::run_marker::RunMarker;
use core_store::schema::Schema;
use core_store::settings::Settings;
use core_store::work_index::WorkIndex;
use core_sync::node::Node;
use core_sync::SyncEnv;
use core_work::history::History;
use core_work::model::{Session, Template};
use core_work::sessions::Sessions;
use core_work::templates::Templates;
use serde::{Deserialize, Serialize};
use url::Url;
use uuid::Uuid;

use crate::events::EventSink;
use crate::osbridge::OsBridge;

pub(crate) fn upd(n: u16) -> Event {
    Event::new(Category::UPD, n)
}
pub(crate) fn inp(n: u16) -> Event {
    Event::new(Category::INP, n)
}
pub(crate) fn sto(n: u16) -> Event {
    Event::new(Category::STO, n)
}

/// 処理の間だけ立てる印。抜ける時（誤りでも）に必ず下ろす。
pub(crate) struct Raised<'a>(&'a std::sync::atomic::AtomicBool);

impl<'a> Raised<'a> {
    pub(crate) fn raise(flag: &'a std::sync::atomic::AtomicBool) -> Raised<'a> {
        flag.store(true, std::sync::atomic::Ordering::SeqCst);
        Raised(flag)
    }
}

impl Drop for Raised<'_> {
    fn drop(&mut self) {
        self.0.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

/// アプリの識別子（第1章 9.1）。
pub const APP_IDENTIFIER: &str = "jp.nrsd.c2pa4cosplayer";
pub const APP_NAME: &str = "c2pa4cosplayer";
/// 取り消しの段数の既定（第10章 10）。
pub const HISTORY_LIMIT: usize = 200;
/// 更新・参照情報の確かめの間隔（第1章 7.5、第9章 4.1）。
pub const CHECK_INTERVAL_HOURS: i64 = 24;

/// 設定の鍵（第10章 10）。
pub mod keys {
    pub const LANGUAGE: &str = "device.display.language";
    pub const NOTICES_READ: &str = "notices.read";
    pub const SKIP_ON_METERED: &str = "device.update.skip_on_metered";
    pub const UPDATE_STAGED: &str = "device.update.staged";
    pub const TSA_ACCOUNTS: &str = "device.registration.tsa_accounts";
    pub const NOTICE_POSTED: &str = "identity.notice_posted";
    pub const VERIFY_ONLY: &str = "device.identity.verify_only";
}

/// アプリの状態（第1章 7 の8つ）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum AppState {
    BeforeFirstRun,
    VerifyOnly,
    NoConsent,
    Normal,
    Over20Years,
    BelowMinimumVersion,
    MigrationFailed,
    Successor,
}

/// B-295：起動時に画面から受ける値（第1章 6.2）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct WebviewInfo {
    pub user_agent: String,
    pub accept_language: String,
    pub lang: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeystoreKind {
    Os,
    File,
    /// 鍵のファイルを Secret の portal の秘密から導いた字で守る（Flatpak の版。利用者に合言葉を求めない。
    /// core-identity の段1設計 決め43）。字は `AppConfig::portal_passphrase`。
    PortalFile,
    Memory,
}

impl KeystoreKind {
    /// 起動の時の鍵保管（第2章 7.5「Linux の保管の選び」。段1設計 決め106 (a)）：Linux は鍵のファイル
    /// （`keystore/key.age`）があればファイル（鍵のある所に従う）、無ければ Secret Service があれば OS、無ければファイル。
    /// Windows・macOS は OS。`os_available` は殻が core-identity の `OsStore::available()` で見た値。`portal` は殻が
    /// Flatpak の中で Secret の portal の秘密を取れたか：portal の印（`keystore/key.portal`）のある鍵は portal でだけ
    /// 解き、取れなければ OS の鍵保管（読めない鍵保管として使う時に誤りになる）。印の無い鍵のファイルは今の合言葉の道。
    /// 鍵が無く portal が取れれば portal で守る鍵のファイル（core-identity の決め43）。
    pub fn choose(data_dir: &Path, linux: bool, os_available: bool, portal: bool) -> KeystoreKind {
        if !linux {
            return KeystoreKind::Os;
        }
        if core_identity::keystore::portal_marker(data_dir).exists() {
            return if portal {
                KeystoreKind::PortalFile
            } else {
                KeystoreKind::Os
            };
        }
        if FileStore::new(data_dir).exists() {
            KeystoreKind::File
        } else if portal {
            KeystoreKind::PortalFile
        } else if !os_available {
            KeystoreKind::File
        } else {
            KeystoreKind::Os
        }
    }
}

/// portal で守る鍵のファイル（core-identity の段1設計 決め43）：印を置き、導いた字で作る・解く（利用者に合言葉を
/// 求めない）。字が無い・解けない（portal の秘密が変わった等）時は記録に残して OS の鍵保管に替える（読めない鍵保管と
/// して、使う時に誤りになる。Secret Service が壊れた時と同じ）。
fn portal_keystore(cfg: &AppConfig, data_dir: &Path) -> Keystore {
    portal_keystore_in(
        &cfg.identifier,
        data_dir,
        cfg.portal_passphrase.as_ref().map(|p| p.as_str()),
    )
}

/// `portal_keystore` の本体（app を組まずに試せるよう、識別子・データの置き場・字だけを受ける）。OS の鍵保管に替える時も
/// 作るだけで、鍵保管には触らない。
pub(crate) fn portal_keystore_in(
    identifier: &str,
    data_dir: &Path,
    pass: Option<&str>,
) -> Keystore {
    let os = || {
        Keystore::os(identifier).with_device_file(core_identity::keystore::device_file(data_dir))
    };
    let Some(pass) = pass else {
        tracing::warn!("portal keystore without a passphrase");
        return os();
    };
    let marker = core_identity::keystore::portal_marker(data_dir);
    if !marker.exists() {
        let written = marker
            .parent()
            .map(std::fs::create_dir_all)
            .transpose()
            .and_then(|_| std::fs::write(&marker, b""));
        if let Err(e) = written {
            tracing::warn!(error = %e, "could not mark the portal keystore");
            return os();
        }
    }
    let ks = Keystore::file(FileStore::new(data_dir));
    match ks.create(pass) {
        Ok(()) => ks,
        Err(e) => {
            tracing::warn!(error_number = %e.number_text(), "portal keystore could not be opened");
            os()
        }
    }
}

/// `App::build` に渡す組み立ての値（app-tauri が集める。試験は記憶の鍵保管・HTTP 無し）。
pub struct AppConfig {
    pub paths: Paths,
    pub assets_dir: PathBuf,
    /// 文言のファイル（`<lang>.json`。殻は resources の `i18n`）。中心がファイルや OS の窓に書く文（core-common の
    /// `text`）の元（第10章 5。段1設計 決め35、(6)）。
    pub messages_dir: PathBuf,
    pub app_version: String,
    /// `linux-x86_64`・`windows-x86_64`・`darwin-aarch64`（更新の案内の platform の鍵）。
    pub platform: String,
    pub keystore: KeystoreKind,
    /// `KeystoreKind::PortalFile` の鍵のファイルの合言葉の代わりの字（殻が Secret の portal の秘密から
    /// `core_identity::keystore::portal_passphrase` で導く。他の種類では使わない。core-identity の決め43）。
    pub portal_passphrase: Option<zeroize::Zeroizing<String>>,
    /// 偽なら通信しない（取得・時刻証明・同期の中継を使わない）。
    pub online: bool,
    pub with_models: bool,
    /// 公開ページとミラー（第8章 3.1。`Sources` の既定）。
    pub sources: Vec<Url>,
    /// 同梱の参照情報の包み（`assets/reference`）。
    pub bundled_reference: Option<PathBuf>,
    /// TUF の埋め込みの初版の root。
    pub trusted_root: Vec<u8>,
    /// 更新の電子署名の公開鍵（minisign。tauri の `pubkey` と同じ形）。
    pub update_pubkey: String,
    /// 偽なら自己更新の確かめをしない（Flatpak の版。第9章 2.1。殻が `FLATPAK_ID` で決める）。
    pub self_update: bool,
    /// 更新を入れ替えられない場所（macOS の読むだけの mount）から起動している。殻が実行物の道で
    /// `updater::read_only_install` を呼んで決める（第9章 2.1。段1設計 決め144）。
    pub install_read_only: bool,
    pub device_name: String,
    pub events: Arc<dyn EventSink>,
    pub os: Arc<dyn OsBridge>,
    pub lookup: Arc<dyn core_sync::lookup::AddressLookup>,
    pub directory: Arc<dyn core_sync::codephrase::PhraseDirectory>,
    pub sync_in_memory: bool,
    /// 試験の手元の TSA（段1設計 23。`Some` なら参照情報の `tsa.json` の代わりにこれを使う）。
    pub tsa_override: Option<Vec<core_sign::timestamps::TsaCredential>>,
    /// 窓の識別子（本人のアプリは `APP_IDENTIFIER`、引き継ぎの窓は `<APP_IDENTIFIER>.successor.<名>`）。
    /// OS の鍵保管の service も同じ名（core-backup の段1設計 決め31、core-identity の段1設計 決め20）。
    pub identifier: String,
    /// 引き継ぎの窓の名（本人のアプリは `None`）。
    pub successor: Option<String>,
    /// 識別番号の種（L1 の試験だけ。殻は `None` で OS の乱数。T-L5-06 の「同じ作業」。段1設計 決め132）。
    pub work_id_seed: Option<u64>,
}

/// 識別番号の出どころ（段1設計 決め132）。本番は OS の暗号用の乱数（第1章 8.2）。`Seeded` は L1 の試験が選ぶ決まった
/// 並び（splitmix64）で、3つの OS で同じ作業を書き出す試験（T-L5-06）に使う。
pub enum WorkIdSource {
    Random,
    Seeded(Mutex<u64>),
}

impl WorkIdSource {
    pub fn seeded(seed: u64) -> WorkIdSource {
        WorkIdSource::Seeded(Mutex::new(seed))
    }
    pub fn next(&self) -> WorkId {
        match self {
            WorkIdSource::Random => WorkId::random(),
            WorkIdSource::Seeded(state) => {
                let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
                *s = s.wrapping_add(0x9E37_79B9_7F4A_7C15);
                let mut z = *s;
                z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
                z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
                WorkId::from_bits(z ^ (z >> 31))
            }
        }
    }
}

/// 全 core の部品を束ねた物（段1設計 2）。
pub struct App {
    /// 自分の `Arc`（段1設計 16。スレッドへ渡す時に `arc()` で上げる）。
    me: std::sync::Weak<App>,
    pub paths: Paths,
    pub assets_dir: PathBuf,
    pub app_version: String,
    pub platform: String,
    pub online: bool,
    pub update_pubkey: String,
    pub self_update: bool,
    /// 更新を入れ替えられない場所から起動している（`AppConfig::install_read_only`。決め144）。
    pub install_read_only: bool,
    pub device_name: String,
    pub schema: Arc<Schema>,
    /// App ごとに1つの時計（core-common の段1設計 決め31）。身元・連鎖・時刻証明・起動の下限に同じ1つを配る。
    pub clock: Arc<Clock>,
    pub keystore: Arc<Keystore>,
    pub identity: Arc<IdentityStore>,
    pub chain: Arc<Chain>,
    pub settings: Arc<Settings>,
    pub work_index: Arc<WorkIndex>,
    pub http: Arc<Http>,
    pub dns: Option<Arc<Dns>>,
    pub reach: Arc<Reachability>,
    pub scheduler: Arc<Scheduler>,
    /// 更新の取得・検証の状態（G-21 の行。第9章 4.1 の段2・3。段1設計 決め102）。
    pub update_status: Mutex<updater::UpdateStatus>,
    /// この起動の間に退けた記録の名（台帳 STO-002 の知らせ。段1設計 決め102 (e)）。
    pub set_aside: Mutex<Vec<String>>,
    /// 工程の始まり（残った一時の名だけを掃除する。core-store の段1設計 決め65、段1設計 決め104）。
    pub started: std::time::SystemTime,
    pub ref_store: Arc<Store>,
    pub consent: Arc<Consent>,
    pub sources: Arc<Sources>,
    pub fetcher: RwLock<Fetcher>,
    pub timestamps: Arc<Timestamps>,
    pub works: Arc<Works>,
    pub export_queue: ExportQueue,
    pub fonts: RwLock<Arc<Fonts>>,
    /// ONNX のモデル。透かしは持ち続けず、使う時に `watermark()` で取る（core-mark の5分の解放と u2netp と同時に持たない
    /// 決まりを効かせる。第3章 5、第4章 14.4。段1設計 決め41）。
    pub onnx: Option<Arc<Onnx>>,
    pub sync: Mutex<Option<Arc<Node>>>,
    pub run_marker: RunMarker,
    pub history: History,
    pub webview: Mutex<WebviewInfo>,
    pub state: Mutex<AppState>,
    pub events: Arc<dyn EventSink>,
    pub os: Arc<dyn OsBridge>,
    pub cancel: Mutex<Cancel>,
    /// 書き出しが動いている印（第1章 10.5「種類ごとに1つ」。INP-022）。
    pub export_running: std::sync::atomic::AtomicBool,
    /// 窓の識別子と引き継ぎの窓の名（`AppConfig` の同じ欄）。
    pub identifier: String,
    pub successor: Option<String>,
    /// 書き出しの識別番号の出どころ（段1設計 決め132）。
    pub work_ids: WorkIdSource,
    /// 登録が動いている印（控えは書き出し・登録の途中に作らない。第8章 5.2 の2。core-backup の段2設計 12）。
    /// 登録は種類ごとに1つ（第1章 10.5。INP-022）の印も兼ねる。
    pub registering: std::sync::atomic::AtomicBool,
    /// 登録の取り消しの印（`cancel_register`。段1設計 決め38）。
    pub register_cancel: Mutex<Cancel>,
    /// 原本を探す処理が動いている印（種類ごとに1つ。INP-022）と取り消しの印（段1設計 決め83）。
    pub finding_originals: std::sync::atomic::AtomicBool,
    pub find_cancel: Mutex<Cancel>,
    /// 自動配置が動いている印と取り消しの印（第1章 10.5。段1設計 決め38）。
    pub auto_place_running: std::sync::atomic::AtomicBool,
    pub auto_place_cancel: Mutex<Cancel>,
    /// 作業ごとに動いている長い処理の種類（書き出しと自動配置は同じ作業の写真の記録を書くので、同じ作業では並べない。
    /// 別の作業なら並べて動かせる。第1章 10.5、第4章 7.2 の「時間」の3。段1設計 決め170）。
    pub(crate) session_ops: Mutex<HashMap<Uuid, LongOp>>,
    /// 一括の書き出しの終わりの書きの失敗（作業の番号と番号。段2設計 DA4）。
    pub export_finish_failures: Mutex<Vec<(Uuid, String)>>,
    /// 開いている作業の使用中の印（第4章 11.7。core-work の段1設計 決め27。取れなければ読むだけで開く）。
    pub open_locks: Mutex<HashMap<Uuid, core_store::session_lock::SessionLock>>,
    /// データの門：裏の処理・書き出し・登録は読みの鍵を持って走り、控えの取り込みは書きの鍵で待つ
    /// （取り込みの間に記録を書かせない。core-backup の段1設計 決め41）。読みの鍵は1度だけ取る。
    pub data_gate: Arc<std::sync::RwLock<()>>,
    /// この端末の記録を消した印（第9章 2.3 の4・5。段1設計 決め127）。立っている間は、閉じる時の保存・裏の仕事・見回り・
    /// `exit_app` 以外の命令が消した場所に書き戻さない。記憶の中だけ（次の起動は初回）。
    pub wiped: std::sync::atomic::AtomicBool,
    /// 利用者が長い処理の途中の閉じるで「止めて閉じる」を選んだ印（`confirm_close`）。立っていれば閉じる時に確かめを
    /// 頼まない。記憶の中だけ（段1設計 決め173 (D)）。
    pub closing_confirmed: std::sync::atomic::AtomicBool,
    /// 利用者の控えの処理（作成・取り込み・引き継ぎの開き）の取り消しの印。書き出しの `cancel` と別に持つ
    /// （core-backup の段1設計 決め43）。
    pub backup_cancel: Mutex<Cancel>,
    /// 裏の控え（自動の作成・まとめ直し・月1の確かめ）の取り消しの印。利用者の控えの処理が始まると立てる。
    pub backup_bg_cancel: Mutex<Cancel>,
    /// 利用者の控えの処理の間の印（裏の控えは飛ばす）。
    pub backup_user_active: std::sync::atomic::AtomicBool,
    /// 裏の控えが走る間の印（利用者の控えの処理はこれが下りるまで待つ。core-backup の段2設計の監査 BM17）。
    pub backup_bg_running: std::sync::atomic::AtomicBool,
    /// OS の利用者のパスワードで本人を確かめた印の期限（polkit の無い Linux。1回使うと消える。段1設計 決め35）。
    pub os_verified_until: Mutex<Option<std::time::Instant>>,
    /// 前のプレビューの窓の画面の名と、使った ICC の印（SHA-256 の16進、無ければ `srgb`）。プレビューの前は None
    /// （第4章 9.4。段1設計 決め117 (c)(d)）。
    pub display_seen: Mutex<Option<(Option<String>, String)>>,
    /// 起動の直列の結果（`get_startup_state`）。
    pub startup_report: Mutex<Option<startup::StartupReport>>,
    /// 利用者が選んだ・落としたパス（`Guard::scope`）。
    pub picked: Mutex<Vec<PathBuf>>,
    /// 開いている作業・テンプレート（編集の命令）。
    pub open_sessions: Mutex<HashMap<Uuid, Session>>,
    pub open_templates: Mutex<HashMap<Uuid, Template>>,
    /// 書き出しの失敗の一覧（`export_result`）。
    pub export_failures: Mutex<Vec<commands::exporting::ExportFailureView>>,
    /// 書き出しの処理の一覧の知らせ（core-sign の段2設計 B1）。
    pub export_notes: Mutex<Vec<commands::exporting::ExportNoteView>>,
    pub lookup: Arc<dyn core_sync::lookup::AddressLookup>,
    pub directory: Arc<dyn core_sync::codephrase::PhraseDirectory>,
    pub sync_in_memory: bool,
    pub tsa_override: Option<Vec<core_sign::timestamps::TsaCredential>>,
}

impl App {
    /// 自分の `Arc`（段1設計 16）。
    pub fn arc(&self) -> Arc<App> {
        self.me.upgrade().expect("App は Arc の中にだけ在る")
    }
    /// 全部を組む（起動の直列の中で `Startup::run` が呼ぶ前提の物は作らない）。
    pub fn build(cfg: AppConfig) -> Result<Arc<App>, Event> {
        // 工程の始まり（この時より前の一時の名だけが「残った」物。段1設計 決め104）
        let started = std::time::SystemTime::now();
        // 文言（core-common の B-009）：書き出しの見出し・報告書・緊急キット・OS の確かめの窓の文（段1設計 決め35）
        core_common::text::init(&cfg.messages_dir);
        let paths = cfg.paths.clone();
        paths.ensure_layout().map_err(|_| sto(6))?;
        let schema = Arc::new(Schema::new());
        // core-store より下の持ち主の移行の関数は app-client が登録する（第9章 4.4。core-store の段1設計 決め18）。
        // 移行より前に記録を書かない起動の順（第1章 7。今は ensure_defaults が先に書く）は app-client の通しで直す
        // （core-store の段1設計 決め33）。
        schema.register_migration(
            "nrsd.clock",
            1,
            2,
            Box::new(core_common::clock::migrate_clock_1_to_2),
        );
        let keystore = Arc::new(match cfg.keystore {
            // 端末の公開鍵のファイル（core-identity の段1設計 決め34。合言葉のファイルは鍵のファイルの隣を既定にする）
            KeystoreKind::Os => Keystore::os(&cfg.identifier)
                .with_device_file(core_identity::keystore::device_file(paths.data_dir())),
            KeystoreKind::File => Keystore::file(FileStore::new(paths.data_dir())),
            KeystoreKind::PortalFile => portal_keystore(&cfg, paths.data_dir()),
            KeystoreKind::Memory => Keystore::memory(),
        });
        // 時計は1つだけ開き、身元と連鎖に配る（2つ開くと同じ state/seq を別々に進め、単調な番号が重なる。I1）。
        let clock = Arc::new(Clock::open(
            &paths.state_dir(),
            schema.clone(),
            Box::new(core_common::clock::OsMonotonic),
        ));
        let identity = Arc::new(IdentityStore::open(
            paths.clone(),
            keystore.clone(),
            schema.clone(),
            ClockSource::Shared(clock.clone()),
        )?);
        let chain = Arc::new(Chain::with_clock(
            paths.clone(),
            identity.signer(),
            schema.clone(),
            ClockSource::Shared(clock.clone()),
        ));
        // 組み立ては端末の番号を読まない（鍵保管が解除の前・断る間も立つ。段1設計 決め73）。設定は書く時に取る（core-store の決め56）
        let settings = Arc::new(Settings::open_with(
            paths.clone(),
            {
                let ks = keystore.clone();
                Arc::new(move || ks.device_id())
            },
            schema.clone(),
        ));
        // 索引は連鎖の畳み込み（core-store の段1設計 決め42）。作品の行の意味は core-sign の畳み方（決め59。一覧の要約）
        let work_index = Arc::new(WorkIndex::open_with(
            chain.clone(),
            Arc::new(core_sign::works::WorkSummaryFold),
        ));
        let http = Arc::new(Http::new(&cfg.app_version)?);
        let dns = if cfg.online {
            Dns::system().ok().map(Arc::new)
        } else {
            None
        };
        let reach = Arc::new(Reachability::new());
        let scheduler = Arc::new(Scheduler::new());
        scheduler.attach(&reach);
        let ref_store = Arc::new(Store::open(
            paths.data_dir(),
            cfg.bundled_reference.as_deref(),
            schema.clone(),
        ));
        let consent = Arc::new(Consent::open(paths.data_dir(), schema.clone()));
        let sources = Arc::new(Sources::open(
            &paths.state_dir(),
            &cfg.sources,
            schema.clone(),
        ));
        let fetcher = Fetcher::new(
            http.clone(),
            sources.clone(),
            ref_store.clone(),
            consent.clone(),
            schema.clone(),
            Box::new(Tough),
            cfg.trusted_root.clone(),
            &cfg.app_version,
        );
        // 取り込みの扉（core-backup の決め43）。時刻証明の口も取り込みの間は書かないので先に作る
        let data_gate = Arc::new(std::sync::RwLock::new(()));
        // 時刻証明の応答で時計のずれを学ぶ（第1章 10.7。core-sign の段1設計 決め25）。初めて時刻証明を得た日で
        // 個人のルートを延ばす（第2章 3.1・3.4。段1設計 決め31）：引き継ぎの窓・取り込みの間・身元の無い時は何もしない
        let epoch_hook: core_sign::timestamps::EpochHook = {
            let identity = identity.clone();
            let gate = data_gate.clone();
            let successor = cfg.successor.is_some();
            Arc::new(move |date| {
                if successor || identity.current().is_none() {
                    return;
                }
                let Ok(_g) = gate.try_read() else {
                    return;
                };
                if let Err(e) = identity.set_epoch(date) {
                    tracing::warn!(error_number = %e.number_text(), "first timestamp did not extend the root");
                }
            })
        };
        let timestamps = Arc::new(
            Timestamps::new(paths.clone(), clock.clone(), schema.clone())
                .with_epoch_hook(epoch_hook),
        );
        let works = Arc::new(Works::new(
            chain.clone(),
            work_index.clone(),
            paths.data_dir(),
        ));
        // 待ち行列も記録の書き口で（core-sign の段1設計 決め29）
        let export_queue = ExportQueue::new(&paths, schema.clone());
        // 同梱と持ち込みのフォント（素材の置き場）を読む（第4章 6.4。段1設計 決め61）
        let fonts = load_fonts(
            &cfg.assets_dir,
            &Templates::new(paths.data_dir(), schema.clone()),
        );
        let onnx = cfg
            .with_models
            .then(|| Arc::new(Onnx::new(&cfg.assets_dir)));
        // 設定の取り消しの段数（無ければ既定。第4章 10.4、第10章 10。段1設計 決め98）
        let undo_steps = settings
            .get("edit.undo_steps")
            .and_then(|v| v.as_u64())
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(HISTORY_LIMIT);
        let app = Arc::new_cyclic(|me| App {
            me: me.clone(),
            paths: paths.clone(),
            assets_dir: cfg.assets_dir,
            app_version: cfg.app_version,
            platform: cfg.platform,
            online: cfg.online,
            update_pubkey: cfg.update_pubkey,
            self_update: cfg.self_update,
            install_read_only: cfg.install_read_only,
            device_name: cfg.device_name,
            schema,
            clock,
            keystore: keystore.clone(),
            identity,
            chain,
            settings,
            work_index,
            http,
            dns,
            reach,
            scheduler,
            update_status: Mutex::new(updater::UpdateStatus::default()),
            set_aside: Mutex::new(Vec::new()),
            started,
            ref_store,
            consent,
            sources,
            fetcher: RwLock::new(fetcher),
            timestamps,
            works,
            export_queue,
            fonts: RwLock::new(Arc::new(fonts)),
            onnx,
            sync: Mutex::new(None),
            run_marker: RunMarker::new(&paths),
            history: History::new(undo_steps),
            webview: Mutex::new(WebviewInfo::default()),
            state: Mutex::new(AppState::BeforeFirstRun),
            events: cfg.events,
            // 引き継ぎの窓は OS の知らせを出さない（core-backup の段2設計の実装の監査 BM21）
            os: if cfg.successor.is_some() {
                Arc::new(osbridge::QuietNotify(cfg.os))
            } else {
                cfg.os
            },
            cancel: Mutex::new(Cancel::new()),
            export_running: std::sync::atomic::AtomicBool::new(false),
            identifier: cfg.identifier.clone(),
            successor: cfg.successor.clone(),
            work_ids: cfg
                .work_id_seed
                .map(WorkIdSource::seeded)
                .unwrap_or(WorkIdSource::Random),
            registering: std::sync::atomic::AtomicBool::new(false),
            register_cancel: Mutex::new(Cancel::new()),
            finding_originals: std::sync::atomic::AtomicBool::new(false),
            find_cancel: Mutex::new(Cancel::new()),
            auto_place_running: std::sync::atomic::AtomicBool::new(false),
            auto_place_cancel: Mutex::new(Cancel::new()),
            session_ops: Mutex::new(HashMap::new()),
            export_finish_failures: Mutex::new(Vec::new()),
            open_locks: Mutex::new(HashMap::new()),
            data_gate,
            wiped: std::sync::atomic::AtomicBool::new(false),
            closing_confirmed: std::sync::atomic::AtomicBool::new(false),
            backup_cancel: Mutex::new(Cancel::new()),
            backup_bg_cancel: Mutex::new(Cancel::new()),
            backup_user_active: std::sync::atomic::AtomicBool::new(false),
            backup_bg_running: std::sync::atomic::AtomicBool::new(false),
            os_verified_until: Mutex::new(None),
            display_seen: Mutex::new(None),
            startup_report: Mutex::new(None),
            picked: Mutex::new(Vec::new()),
            open_sessions: Mutex::new(HashMap::new()),
            open_templates: Mutex::new(HashMap::new()),
            export_failures: Mutex::new(Vec::new()),
            export_notes: Mutex::new(Vec::new()),
            lookup: cfg.lookup,
            directory: cfg.directory,
            sync_in_memory: cfg.sync_in_memory,
            tsa_override: cfg.tsa_override,
        });
        // 合言葉のファイルを解除するまで（まだ無い間も）端末の鍵を読めないので、同期は解除・作成の後に始める
        // （core-identity の段2設計 T5）。
        if !matches!(
            keystore.status(),
            KeystoreStatus::FileLocked | KeystoreStatus::FileUnset
        ) {
            app.start_sync();
        }
        Ok(app)
    }

    pub fn state(&self) -> AppState {
        *self.state.lock().unwrap()
    }
    /// この端末の記録を消したか（段1設計 決め127）。
    pub fn is_wiped(&self) -> bool {
        self.wiped.load(std::sync::atomic::Ordering::SeqCst)
    }
    pub fn set_state(&self, s: AppState) {
        *self.state.lock().unwrap() = s;
    }
    pub fn lang(&self) -> Lang {
        let code = self
            .settings
            .get(keys::LANGUAGE)
            .and_then(|v| v.as_str().map(|s| s.to_string()))
            .filter(|s| s != "system")
            .unwrap_or_else(|| self.webview.lock().unwrap().lang.clone());
        lang_of(&code)
    }
    pub fn lang_code(&self) -> &'static str {
        core_guidance::lang_code(self.lang())
    }
    pub fn http(&self) -> Option<Arc<Http>> {
        self.online.then(|| self.http.clone())
    }
    pub fn templates(&self) -> Templates {
        Templates::new(self.paths.data_dir(), self.schema.clone())
    }
    pub fn sessions(&self) -> Sessions {
        Sessions::new(self.paths.data_dir(), self.schema.clone())
    }
    pub fn fonts_reload(&self) {
        *self.fonts.write().unwrap() = Arc::new(load_fonts(&self.assets_dir, &self.templates()));
    }
    pub fn fonts(&self) -> Arc<Fonts> {
        self.fonts.read().unwrap().clone()
    }
    pub fn events(&self) -> events::Events<'_> {
        events::Events(self.events.as_ref())
    }
    pub fn bundle(&self) -> Result<core_ref::bundle::RefBundle, Event> {
        self.ref_store
            .current()
            .ok_or_else(|| Event::new(Category::REF, 11))
    }

    /// 承認書・共同の権利の書面の発行者の個人のルートの指紋（公開鍵の SHA-256 の16進。延ばしても同じ。段1設計 決め32）。
    pub fn known_roots(&self) -> Vec<String> {
        use core_identity::grants::{party_certs, Grants};
        Grants::new(&self.identity)
            .list()
            .iter()
            .filter_map(|d| party_certs(&d.issuer).ok())
            .filter_map(|(_, root)| core_store::jws::root_fingerprint(&root).ok())
            .map(|f| core_common::hash::hex(&f))
            .collect()
    }

    /// 透かしのモデル（使う時に取り、その処理の間だけ持つ。段1設計 決め41）。モデルが無ければ SIG-002、同梱のランタイム・
    /// モデルの照合に通らなければ core-mark の番号（SIG-003）。
    pub fn watermark(&self) -> Result<Arc<dyn Watermark>, Event> {
        let onnx = self
            .onnx
            .as_ref()
            .ok_or_else(|| Event::new(core_common::error::Category::SIG, 2))?;
        Ok(onnx.watermark()? as Arc<dyn Watermark>)
    }

    pub fn case_env(&self) -> CaseEnv {
        let wv = self.webview.lock().unwrap().clone();
        CaseEnv {
            paths: self.paths.clone(),
            chain: self.chain.clone(),
            identity: self.identity.clone(),
            keystore: self.keystore.clone(),
            http: self.http(),
            dns: self.dns.clone(),
            // 透かしは処理の間だけ持つ（段1設計 決め41）
            watermark: self.watermark().ok(),
            timestamps: self.timestamps.clone(),
            app_version: self.app_version.clone(),
            page_user_agent: wv.user_agent,
            page_accept_language: wv.accept_language,
            lang: self.lang(),
            known_roots: self.known_roots(),
            evidence_limit: core_case::EVIDENCE_LIMIT,
            // ごみ箱は OsBridge を通す（試験の橋は試験の場所の中へ移す。段1設計 決め116）
            trash: Arc::new(crate::osbridge::BridgeTrash(self.os.clone())),
        }
    }

    pub fn backup_env(&self) -> BackupEnv {
        BackupEnv {
            paths: self.paths.clone(),
            chain: self.chain.clone(),
            schema: self.schema.clone(),
            identity: self.identity.clone(),
            keystore: self.keystore.clone(),
            settings: self.settings.clone(),
            work_index: self.work_index.clone(),
            app_version: self.app_version.clone(),
            assets_dir: self.assets_dir.clone(),
        }
    }

    pub fn sync_env(self: &Arc<Self>) -> Arc<SyncEnv> {
        let relays = self
            .ref_store
            .current()
            .map(|b| b.relays().into_iter().map(|r| r.url).collect())
            .unwrap_or_default();
        Arc::new(SyncEnv {
            paths: self.paths.clone(),
            chain: self.chain.clone(),
            schema: self.schema.clone(),
            identity: self.identity.clone(),
            keystore: self.keystore.clone(),
            settings: self.settings.clone(),
            ref_store: self.ref_store.clone(),
            ref_export: Some({
                let app = Arc::downgrade(self);
                Arc::new(move || {
                    let app = app.upgrade().ok_or_else(|| Event::new(Category::REF, 11))?;
                    let f = app.fetcher.read().unwrap();
                    f.export_bundle()
                })
            }),
            relays,
            device_name: self.device_name.clone(),
            app_version: self.app_version.clone(),
            lookup: self.lookup.clone(),
            directory: self.directory.clone(),
        })
    }

    /// 端末どうしの接続を起こす（鍵保管が解けた後）。相手の参照情報の包みを core-ref の元に足す。
    pub fn start_sync(self: &Arc<Self>) {
        if self.sync.lock().unwrap().is_some() {
            return;
        }
        match Node::start(self.sync_env(), self.sync_in_memory) {
            Ok(node) => {
                self.fetcher.write().unwrap().add_source(Box::new(
                    core_sync::node::PeerBundleSource(node.shared.clone()),
                ));
                node.publish();
                *self.sync.lock().unwrap() = Some(node);
            }
            Err(e) => tracing::warn!(error_number = %e.number_text(), "sync not started"),
        }
    }
    pub fn sync_node(&self) -> Option<Arc<Node>> {
        self.sync.lock().unwrap().clone()
    }
}

pub fn lang_of(code: &str) -> Lang {
    let c = code.to_ascii_lowercase();
    if c.starts_with("ja") {
        Lang::Ja
    } else if c.starts_with("zh") {
        Lang::ZhHans
    } else {
        Lang::En
    }
}

/// 同梱（可視署名の並び）と、素材の置き場の持ち込みのフォントを読む（第4章 6.4。段1設計 決め61、段2設計 項8）。
/// 読めないファイルは警告を残して飛ばす。
pub(crate) fn load_fonts(assets_dir: &Path, templates: &Templates) -> Fonts {
    let mut fonts = Fonts::new();
    if let Err(e) = fonts.load_bundled(assets_dir) {
        tracing::warn!(error_number = %e.number_text(), "bundled fonts");
    }
    for p in templates.font_assets() {
        if let Err(e) = fonts.load(&p) {
            tracing::warn!(error_number = %e.number_text(), "imported font");
        }
    }
    fonts
}

/// 持ち込みのフォントを取り込んだ後・テンプレートを取り込んだ後に読み直す。
pub(crate) fn reload_fonts(app: &App) {
    app.fonts_reload();
}

pub(crate) fn now() -> time::OffsetDateTime {
    core_common::clock::now()
}
pub(crate) fn rfc3339(t: time::OffsetDateTime) -> String {
    t.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}
/// 今日（端末の地方時の暦の日。書き出しのフォルダーの日付・差し込みの書き出しの日・手がかりの日。段1設計 決め39 (b)）。
pub(crate) fn today() -> time::Date {
    core_common::clock::local_today()
}

/// 種類ごとに1つの長い処理の印（第1章 10.5）。取れた時だけ持ち、落とすと下ろす。
pub(crate) struct RunFlag<'a>(&'a std::sync::atomic::AtomicBool);

impl<'a> RunFlag<'a> {
    /// 印が下りていれば立てて持つ。既に立っていれば無し（呼ぶ側は INP-022）。
    pub(crate) fn take(flag: &'a std::sync::atomic::AtomicBool) -> Option<RunFlag<'a>> {
        flag.compare_exchange(
            false,
            true,
            std::sync::atomic::Ordering::AcqRel,
            std::sync::atomic::Ordering::Acquire,
        )
        .ok()
        .map(|_| RunFlag(flag))
    }
}

impl Drop for RunFlag<'_> {
    fn drop(&mut self) {
        self.0.store(false, std::sync::atomic::Ordering::Release);
    }
}

/// 作業の写真の記録を書く長い処理の種類（`App::session_ops`。段1設計 決め170）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LongOp {
    Export,
    AutoPlace,
}

/// 作業に長い処理の種類を書く。その作業で違う種類が動いていれば書かずに偽（呼ぶ側は INP-022）。読みと書きは錠の
/// 下で1度に行う（段1設計 決め170 の改め）。
pub(crate) fn claim_session(app: &App, id: &Uuid, op: LongOp) -> bool {
    let mut ops = app.session_ops.lock().unwrap();
    match ops.get(id) {
        Some(other) if *other != op => false,
        _ => {
            ops.insert(*id, op);
            true
        }
    }
}

/// 作業の長い処理の種類を消す（終わった時と、始まりで断った時）。
pub(crate) fn release_session(app: &App, id: &Uuid) {
    app.session_ops.lock().unwrap().remove(id);
}

/// 戻りで消える作業の種類（自動配置。書き出しは裏の糸の終わりで `release_session` を呼ぶ）。
pub(crate) struct SessionClaim<'a> {
    app: &'a App,
    id: Uuid,
}

impl<'a> SessionClaim<'a> {
    pub(crate) fn take(app: &'a App, id: &Uuid, op: LongOp) -> Option<SessionClaim<'a>> {
        // `then_some` は値を先に作り、断った時にその値が落ちて相手の種類を消すので、`then` で断った時は作らない
        claim_session(app, id, op).then(|| SessionClaim { app, id: *id })
    }
}

impl Drop for SessionClaim<'_> {
    fn drop(&mut self) {
        release_session(self.app, &self.id);
    }
}
/// 更新の案内の platforms の鍵（`<OS>-<CPU>`。第9章 4.3 の表、dev/schemas の `nrsd.update_manifest/1`）。macOS の
/// OS の名（Rust の `std::env::consts::OS` は `macos`）は Tauri の案内の形の `darwin` に読み替える（段1設計 決め141）。
pub fn platform_key(os: &str, arch: &str) -> String {
    let os = if os == "macos" { "darwin" } else { os };
    format!("{os}-{arch}")
}

pub(crate) fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// 命令の最初の引数 `&App` を型の収集から外す（第17稿 5.1。試作で確かめた）。
#[cfg(feature = "bindings")]
impl specta::function::FunctionArg for &App {
    fn to_datatype(_: &mut specta::Types) -> Option<specta::datatype::DataType> {
        None
    }
}
