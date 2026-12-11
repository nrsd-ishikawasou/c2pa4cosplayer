// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-010：落ちた時の報告（第1章 10.3、第10章 9）。Breakpad と同じ形。
//! 親（アプリ）は crash-handler で OS の例外を受け、minidumper の Client で子プロセスに頼む。
//! 子（`--crash-handler`）は minidumper の Server で minidump を書く（段2設計 crash）。

use std::cell::UnsafeCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use minidumper::{Client, LoopAction, MinidumpBinary, Server, ServerHandler, SocketName};

/// 付随の情報（`extra.json` の4欄）。写真・記録・個人の情報は書かない。
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CrashExtra {
    pub app_version: String,
    pub os: String,
    /// 未登録は `<分類>-000` と検出した場所。
    pub error_number: Option<String>,
    pub last_operation_kind: String,
}

/// 親から子へ送る中身（extra と、報告のフォルダー、プロセスの番号）。
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct Message {
    extra: CrashExtra,
    dir: PathBuf,
    pid: u32,
}

const MSG_CRASH: u32 = 1;
const MSG_REQUEST: u32 = 2;

/// ソケットの道の上限のバイト数（`sun_path` から終わりの NUL を除く。Linux・Windows は108、macOS は104。unix(7)、
/// minidumper 0.11.0 の ipc。段1設計 決め41）。
#[cfg(target_os = "macos")]
const SOCKET_PATH_MAX: usize = 103;
#[cfg(not(target_os = "macos"))]
const SOCKET_PATH_MAX: usize = 107;

/// 落ちた時の報告の子のソケットの道（段1設計 決め41 (a)）。Linux は実行時の置き場（`XDG_RUNTIME_DIR`。利用者だけが
/// 読み書きできる。Flatpak の中は `app/<FLATPAK_ID>` の下）の `<識別子>.crash.sock`、無いか長すぎればキャッシュの
/// `crash.sock`。上限を超える道しか無ければ無し（子を起こさない）。抽象名は権限が効かないので使わない（unix(7)）。
/// 環境の値は呼ぶ側（殻）が読んで渡す。
pub fn socket_path(
    cache_dir: &Path,
    identifier: &str,
    runtime_dir: Option<&Path>,
    flatpak_id: Option<&str>,
) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    #[cfg(target_os = "linux")]
    if let Some(run) = runtime_dir {
        let base = match flatpak_id {
            Some(f) => run.join("app").join(f),
            None => run.to_path_buf(),
        };
        candidates.push(base.join(format!("{identifier}.crash.sock")));
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (identifier, runtime_dir, flatpak_id);
    candidates.push(cache_dir.join("crash.sock"));
    candidates
        .into_iter()
        .find(|p| p.as_os_str().len() <= SOCKET_PATH_MAX)
}

/// 子の待ち受けを待って繋ぐ（段1設計 決め41 (b)。minidumper の examples/diskwrite.rs の「Give it time to start」の形）。
pub(crate) fn connect_retry(
    socket: &Path,
    tries: u32,
    wait: std::time::Duration,
) -> Option<Client> {
    for i in 0..tries {
        if let Ok(c) = Client::with_name(SocketName::Path(socket)) {
            return Some(c);
        }
        if i + 1 < tries {
            std::thread::sleep(wait);
        }
    }
    None
}
pub const MINIDUMP_FILE: &str = "minidump.dmp";
pub const EXTRA_FILE: &str = "extra.json";
const KEEP_MARK: &str = "keep";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub id: uuid::Uuid,
    pub dir: PathBuf,
    pub extra: CrashExtra,
}

pub struct CrashReport {
    /// 子との繋ぎ。裏で繋がった時に一度だけ入る（OS の例外の受け手が錠を取らずに読む。段2設計 2026-12-11 の項2）。
    client: OnceLock<Client>,
    crashes_dir: PathBuf,
    app_version: String,
    last_op: Mutex<String>,
    /// 落ちた時に使う報告のフォルダー（例外の中でフォルダーの名前を決めないため、先に決めておく）。
    crash_dir: PathBuf,
    _child: Mutex<Option<std::process::Child>>,
}

static GLOBAL: OnceLock<CrashReport> = OnceLock::new();
static HANDLER: OnceLock<crash_handler::CrashHandler> = OnceLock::new();

/// 落ちた時に送る中身の大きさの上限。超える分は操作の名を切る（段2設計 2026-12-09 の crash）。
pub(crate) const PREBUILT_CAP: usize = 4096;

/// 落ちた時に子へ送る中身を前もって組んで置く2つの箱（段2設計 A17・M5）。
/// OS の例外の closure は今の箱を読むだけで、記憶の確保もロックもしない（minidumper の send_message も確保しない）。
pub(crate) struct Prebuilt {
    bufs: [UnsafeCell<[u8; PREBUILT_CAP]>; 2],
    lens: [AtomicUsize; 2],
    active: AtomicUsize,
    writer: Mutex<()>,
}

// SAFETY: 書く側は `writer` の Mutex で1つずつ、使っていない方の箱にだけ書き、書き終えてから `active` を切り替える。
// 読む側は `active` の箱だけを読む。読む間に2度切り替わる時だけ中身が崩れ得る（落ちる間際の報告の付随の情報に限る）。
unsafe impl Sync for Prebuilt {}

impl Prebuilt {
    pub(crate) const fn new() -> Prebuilt {
        Prebuilt {
            bufs: [
                UnsafeCell::new([0; PREBUILT_CAP]),
                UnsafeCell::new([0; PREBUILT_CAP]),
            ],
            lens: [AtomicUsize::new(0), AtomicUsize::new(0)],
            active: AtomicUsize::new(0),
            writer: Mutex::new(()),
        }
    }
    /// 普通のスレッドから。入らなければ false で、前の中身を残す。
    pub(crate) fn write(&self, bytes: &[u8]) -> bool {
        if bytes.len() > PREBUILT_CAP {
            return false;
        }
        let _g = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        let idx = 1 - self.active.load(Ordering::Acquire);
        // SAFETY: 使っていない方の箱で、書く側は Mutex で1つ。読む側は active の箱しか読まない。
        // 長さは PREBUILT_CAP 以下を上で確かめた。配列全体への参照は作らない。
        unsafe {
            std::ptr::copy_nonoverlapping(
                bytes.as_ptr(),
                self.bufs[idx].get().cast::<u8>(),
                bytes.len(),
            )
        };
        self.lens[idx].store(bytes.len(), Ordering::Release);
        self.active.store(idx, Ordering::Release);
        true
    }
    /// 例外の closure から。確保もロックもしない。
    pub(crate) fn read(&self) -> &[u8] {
        let idx = self.active.load(Ordering::Acquire);
        let len = self.lens[idx].load(Ordering::Acquire);
        // SAFETY: active の箱は書き終えた物（書く側は切り替えの前に書き終える）で、len は PREBUILT_CAP 以下。
        unsafe { std::slice::from_raw_parts(self.bufs[idx].get().cast::<u8>().cast_const(), len) }
    }
}

static PREBUILT: Prebuilt = Prebuilt::new();

/// 落ちた時の中身（extra、報告のフォルダー、プロセスの番号）を組む。上限を超えれば操作の名を切る。
pub(crate) fn crash_message(app_version: &str, last_op: &str, crash_dir: &Path) -> Vec<u8> {
    let build = |op: &str| {
        serde_json::to_vec(&Message {
            extra: CrashExtra {
                app_version: app_version.to_string(),
                os: std::env::consts::OS.to_string(),
                error_number: None,
                last_operation_kind: op.to_string(),
            },
            dir: crash_dir.to_path_buf(),
            pid: std::process::id(),
        })
        .unwrap_or_default()
    };
    let bytes = build(last_op);
    if bytes.len() <= PREBUILT_CAP {
        return bytes;
    }
    let short: String = last_op.chars().take(64).collect();
    let bytes = build(&short);
    if bytes.len() <= PREBUILT_CAP {
        return bytes;
    }
    build("")
}

struct OnCrash;

unsafe impl crash_handler::CrashEvent for OnCrash {
    fn on_crash(&self, ctx: &crash_handler::CrashContext) -> crash_handler::CrashEventResult {
        if let Some(cr) = GLOBAL.get() {
            // `OnceLock::get` は錠を取らない（例外の受け手の中で読む。段2設計 2026-12-11 の項2）
            if let Some(c) = cr.client.get() {
                let bytes = PREBUILT.read();
                if !bytes.is_empty() {
                    let _ = c.send_message(MSG_CRASH, bytes);
                }
                let _ = c.request_dump(ctx);
            }
        }
        crash_handler::CrashEventResult::Handled(true)
    }
}

impl CrashReport {
    /// app-client が `--crash-handler` の子プロセスを起動して渡す。アプリで1つ（段1設計 11）。
    /// 前回「送る」を選んだ報告（`keep` の印）はここで消す（第1章 10.3）。
    pub fn init(
        handler: std::process::Child,
        socket_name: &str,
        crashes_dir: &Path,
        app_version: &str,
    ) {
        let _ = std::fs::create_dir_all(crashes_dir);
        Self::sweep_kept(crashes_dir);
        let cr = CrashReport {
            client: OnceLock::new(),
            crashes_dir: crashes_dir.to_path_buf(),
            app_version: app_version.to_string(),
            last_op: Mutex::new(String::new()),
            crash_dir: crashes_dir.join(uuid::Uuid::now_v7().to_string()),
            _child: Mutex::new(Some(handler)),
        };
        let child_pid = cr
            ._child
            .lock()
            .ok()
            .and_then(|c| c.as_ref().map(|c| c.id()));
        // 例外の受け手を付ける前に、落ちた時の中身を箱に置く（A17）。
        PREBUILT.write(&crash_message(app_version, "", &cr.crash_dir));
        let _ = GLOBAL.set(cr);
        if let Ok(h) = crash_handler::CrashHandler::attach(Box::new(OnCrash)) {
            // Linux の Yama（ptrace_scope=1）で子が親を読めるようにする（段2設計 crash）。
            #[cfg(target_os = "linux")]
            h.set_ptracer(child_pid);
            #[cfg(not(target_os = "linux"))]
            let _ = child_pid;
            let _ = HANDLER.set(h);
        }
        // 子の待ち受けを裏で待って繋ぐ（起動を待たせない。100ミリ秒ごとに5秒まで。段1設計 決め41 (b)）。繋がる前に
        // 報告を求められた時は、付随の情報（extra.json）だけを本体が書く（今と同じ）。
        let socket = PathBuf::from(socket_name);
        let _ = std::thread::Builder::new()
            .name("crash-connect".into())
            .spawn(move || {
                match connect_retry(&socket, 50, std::time::Duration::from_millis(100)) {
                    Some(c) => {
                        if let Some(g) = GLOBAL.get() {
                            let _ = g.client.set(c);
                        }
                    }
                    None => tracing::warn!("crash handler not connected"),
                }
            });
    }
    pub fn global() -> &'static CrashReport {
        GLOBAL.get().expect("CrashReport::init が先")
    }
    pub fn try_global() -> Option<&'static CrashReport> {
        GLOBAL.get()
    }

    fn sweep_kept(crashes_dir: &Path) {
        let Ok(rd) = std::fs::read_dir(crashes_dir) else {
            return;
        };
        for e in rd.flatten() {
            if e.path().join(KEEP_MARK).exists() {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }

    fn message(&self, error_number: Option<&str>, dir: PathBuf) -> Message {
        Message {
            extra: CrashExtra {
                app_version: self.app_version.clone(),
                os: std::env::consts::OS.to_string(),
                error_number: error_number.map(str::to_string),
                last_operation_kind: self.last_op.lock().map(|s| s.clone()).unwrap_or_default(),
            },
            dir,
            pid: std::process::id(),
        }
    }

    /// 子プロセスの本体（段1設計 7）。app-client の入口から呼ぶ。終わるとプロセスを終える。
    pub fn serve(socket_name: &str, crashes_dir: &Path) -> ! {
        let _ = std::fs::create_dir_all(crashes_dir);
        // 開けなければ落ちずに終わる（本体は報告の付随の情報だけを書く。段1設計 決め41 (c)。子は操作の記録を持たない）
        let mut server = match Server::with_name(SocketName::Path(Path::new(socket_name))) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("crash handler: cannot listen on the socket: {e}");
                std::process::exit(0);
            }
        };
        let handler = Handler {
            crashes_dir: crashes_dir.to_path_buf(),
            pending: Mutex::new(None),
        };
        let shutdown = AtomicBool::new(false);
        let _ = server.run(Box::new(handler), &shutdown, None);
        std::process::exit(0)
    }

    /// 異常検出の時に子プロセスへ要求（minidump はヒープを含めない）。付随の情報は本体が集める（段1設計 12）。
    /// 戻りは報告のフォルダー（子が書けなくても extra.json は親が書く）。
    pub fn request(&self, error_number: Option<&str>) -> PathBuf {
        let dir = self.crashes_dir.join(uuid::Uuid::now_v7().to_string());
        let msg = self.message(error_number, dir.clone());
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(
            dir.join(EXTRA_FILE),
            serde_json::to_vec_pretty(&msg.extra).unwrap_or_default(),
        );
        if let Some(c) = self.client.get() {
            let _ = c.send_message(MSG_REQUEST, serde_json::to_vec(&msg).unwrap_or_default());
        }
        dir
    }
    /// OS の例外は crash-handler が受ける（`OnCrash`）。手で呼ぶのは試験だけ。
    pub fn on_crash(&self) {
        if let Some(c) = self.client.get() {
            let bytes = PREBUILT.read();
            if !bytes.is_empty() {
                let _ = c.send_message(MSG_CRASH, bytes);
            }
        }
    }
    pub fn pending(&self) -> Vec<Report> {
        let mut out = Vec::new();
        let Ok(rd) = std::fs::read_dir(&self.crashes_dir) else {
            return out;
        };
        for e in rd.flatten() {
            let dir = e.path();
            let Some(id) = dir
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| uuid::Uuid::parse_str(n).ok())
            else {
                continue;
            };
            let Ok(s) = std::fs::read_to_string(dir.join(EXTRA_FILE)) else {
                continue;
            };
            let Ok(extra) = serde_json::from_str::<CrashExtra>(&s) else {
                continue;
            };
            out.push(Report { id, dir, extra });
        }
        out.sort_by_key(|r| r.id);
        out
    }
    /// 「送らない」：すぐ消す。
    pub fn discard(&self, id: uuid::Uuid) {
        let _ = std::fs::remove_dir_all(self.crashes_dir.join(id.to_string()));
    }
    /// 「送る」：手で添えるために残し、次の起動で消す。
    pub fn keep(&self, id: uuid::Uuid) {
        let _ = std::fs::write(self.crashes_dir.join(id.to_string()).join(KEEP_MARK), b"");
    }
    /// 直前の操作の種類。落ちた時の中身の箱も組み直す（例外の中では組まない。A17）。
    pub fn set_last_operation(&self, kind: &str) {
        if let Ok(mut s) = self.last_op.lock() {
            *s = kind.to_string();
        }
        PREBUILT.write(&crash_message(&self.app_version, kind, &self.crash_dir));
    }
}

/// 子プロセスの側。
struct Handler {
    crashes_dir: PathBuf,
    pending: Mutex<Option<Message>>,
}

impl Handler {
    fn write_extra(dir: &Path, extra: &CrashExtra) {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(
            dir.join(EXTRA_FILE),
            serde_json::to_vec_pretty(extra).unwrap_or_default(),
        );
    }

    /// 生きているプロセスの minidump（異常検出の時）。ヒープを含めない（既定）。
    #[cfg(target_os = "linux")]
    fn dump_live(dir: &Path, pid: u32) -> Result<(), String> {
        use minidump_writer::minidump_writer::MinidumpWriterConfig;
        let mut f = std::fs::File::create(dir.join(MINIDUMP_FILE)).map_err(|e| e.to_string())?;
        let mut cfg = MinidumpWriterConfig::new(pid as i32, pid as i32);
        cfg.skip_stacks_if_mapping_unreferenced().sanitize_stack();
        cfg.write(&mut f).map(|_| ()).map_err(|e| e.to_string())
    }
    #[cfg(not(target_os = "linux"))]
    fn dump_live(_dir: &Path, _pid: u32) -> Result<(), String> {
        // 穴：Windows・macOS の生きているプロセスの書き手は未実装（段2設計 crash）。
        Err("live dump not implemented on this OS".to_string())
    }
}

impl ServerHandler for Handler {
    fn create_minidump_file(&self) -> Result<(std::fs::File, PathBuf), std::io::Error> {
        let dir = self
            .pending
            .lock()
            .ok()
            .and_then(|p| p.as_ref().map(|m| m.dir.clone()))
            .unwrap_or_else(|| self.crashes_dir.join(uuid::Uuid::now_v7().to_string()));
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(MINIDUMP_FILE);
        Ok((std::fs::File::create(&path)?, path))
    }
    fn on_minidump_created(&self, result: Result<MinidumpBinary, minidumper::Error>) -> LoopAction {
        if let Ok(md) = result {
            if let Some(dir) = md.path.parent() {
                if let Ok(p) = self.pending.lock() {
                    if let Some(m) = p.as_ref() {
                        Self::write_extra(dir, &m.extra);
                    }
                }
            }
        }
        LoopAction::Continue
    }
    fn on_message(&self, kind: u32, buffer: Vec<u8>) {
        let Ok(msg) = serde_json::from_slice::<Message>(&buffer) else {
            return;
        };
        match kind {
            MSG_CRASH => {
                if let Ok(mut p) = self.pending.lock() {
                    *p = Some(msg);
                }
            }
            MSG_REQUEST => {
                Self::write_extra(&msg.dir, &msg.extra);
                if let Err(e) = Self::dump_live(&msg.dir, msg.pid) {
                    let _ = std::fs::write(msg.dir.join("minidump.err"), e);
                }
            }
            _ => {}
        }
    }
    fn on_client_disconnected(&self, num_clients: usize) -> LoopAction {
        if num_clients == 0 {
            LoopAction::Exit
        } else {
            LoopAction::Continue
        }
    }
}
