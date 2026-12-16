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
/// 子が書く途中の minidump。書き終えてから `MINIDUMP_FILE` に置き換える（段1設計 決め51 (3)）。
const DUMP_PART_FILE: &str = "minidump.dmp.part";
/// 子が minidump を書けなかった訳。
const DUMP_ERR_FILE: &str = "minidump.err";
/// 異常検出の頼みの後に書き終わりを待つ長さ（minidumper 0.11.0 の macOS の `request_dump` の受けの待ちと同じ）。
const REQUEST_WAIT: std::time::Duration = std::time::Duration::from_secs(5);
/// macOS の2つ目の口で送る頼みの印（例外の欄の kind。段1設計 決め51 (2)）。
pub(crate) const LIVE_KIND: u32 = u32::from_be_bytes(*b"NRSD");
/// 同じ番号の異常検出の報告を作り直さない間（Chromium の `DumpWithoutCrashing` の既定の `time_between_dumps` と同じ
/// 1日。段1設計 決め52）。
const REPEAT_GAP: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);

/// macOS の2つ目の mach の口の名（ソケットの道に `.live`。段1設計 決め51 (2)）。名は NUL 込みで128バイトまでで、道は
/// 103バイトまで（決め41）なので入る。
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn live_port_name(socket: &Path) -> Option<std::ffi::CString> {
    std::ffi::CString::new(format!("{}.live", socket.to_str()?)).ok()
}

/// macOS の頼みの欄から報告のフォルダーを組む（code に UUID の上の64ビット、subcode に下の64ビット）。印が違う・欄が欠ける・
/// 親が作ったフォルダーが無いなら None（段1設計 決め51 CR3）。
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn live_dir(
    crashes_dir: &Path,
    kind: u32,
    code: u64,
    subcode: Option<u64>,
) -> Option<PathBuf> {
    if kind != LIVE_KIND {
        return None;
    }
    let id = uuid::Uuid::from_u64_pair(code, subcode?);
    let dir = crashes_dir.join(id.to_string());
    dir.is_dir().then_some(dir)
}

/// 頼んだ後に子の書き終わり（`minidump.dmp` か `minidump.err`）を待つ（段1設計 決め51 (3)）。
fn wait_dump(dir: &Path, limit: std::time::Duration) {
    let start = std::time::Instant::now();
    while start.elapsed() < limit {
        if dir.join(MINIDUMP_FILE).exists() || dir.join(DUMP_ERR_FILE).exists() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// 子が書かなかった訳を親が残す（どちらのファイルも無い時だけ）。
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn note_err(dir: &Path, why: &str) {
    if !dir.join(MINIDUMP_FILE).exists() && !dir.join(DUMP_ERR_FILE).exists() {
        let _ = std::fs::write(dir.join(DUMP_ERR_FILE), why);
    }
}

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
    /// macOS の異常検出の頼みの口（段1設計 決め51 (2)）。`client` と一緒に繋ぐ。
    #[cfg(target_os = "macos")]
    live: OnceLock<crash_context::ipc::Client>,
    /// 異常検出の頼みを1つずつにする（決め51 (3)。落ちる時の道では取らない）。
    request_lock: Mutex<()>,
    /// 番号ごとに最後に報告を作った時とそのフォルダー（決め52。頼みの錠の内でだけ読み書きする）。
    reported: Mutex<std::collections::HashMap<String, (std::time::Instant, PathBuf)>>,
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

/// 試験：落ちた時に付随の情報を送らない（macOS の子は落ちた時の頼みを socket の知らせより先に扱うので、落ちた時の送りは
/// 間に合わない。その順をどの OS でも写す。段1設計 決め55）。
#[cfg(test)]
pub(crate) static SKIP_CRASH_SEND: AtomicBool = AtomicBool::new(false);

struct OnCrash;

unsafe impl crash_handler::CrashEvent for OnCrash {
    fn on_crash(&self, ctx: &crash_handler::CrashContext) -> crash_handler::CrashEventResult {
        if let Some(cr) = GLOBAL.get() {
            // `OnceLock::get` は錠を取らない（例外の受け手の中で読む。段2設計 2026-12-11 の項2）
            if let Some(c) = cr.client.get() {
                let bytes = PREBUILT.read();
                #[cfg(test)]
                let bytes: &[u8] = if SKIP_CRASH_SEND.load(Ordering::Relaxed) {
                    &[]
                } else {
                    bytes
                };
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
        let cr = CrashReport::new(Some(handler), crashes_dir, app_version);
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
                if let Some(g) = GLOBAL.get() {
                    if !g.connect(&socket) {
                        tracing::warn!("crash handler not connected");
                    }
                }
            });
    }

    /// 組み立て（`init` と試験。段2設計 決め51）。子は `init` が渡す（試験は自分で持つので None）。
    pub(crate) fn new(
        handler: Option<std::process::Child>,
        crashes_dir: &Path,
        app_version: &str,
    ) -> CrashReport {
        CrashReport {
            client: OnceLock::new(),
            crashes_dir: crashes_dir.to_path_buf(),
            app_version: app_version.to_string(),
            last_op: Mutex::new(String::new()),
            crash_dir: crashes_dir.join(uuid::Uuid::now_v7().to_string()),
            _child: Mutex::new(handler),
            #[cfg(target_os = "macos")]
            live: OnceLock::new(),
            request_lock: Mutex::new(()),
            reported: Mutex::new(std::collections::HashMap::new()),
        }
    }

    /// 子の待ち受けを待って繋ぐ（100ミリ秒ごとに5秒まで。決め41 (b)）。macOS は異常検出の頼みの口も繋ぐ（子は
    /// ソケットより先に開く。決め51 (2)）。
    pub(crate) fn connect(&self, socket: &Path) -> bool {
        let Some(c) = connect_retry(socket, 50, std::time::Duration::from_millis(100)) else {
            return false;
        };
        let _ = self.client.set(c);
        let op = self.last_op.lock().map(|s| s.clone()).unwrap_or_default();
        self.send_extra(&crash_message(&self.app_version, &op, &self.crash_dir));
        #[cfg(target_os = "macos")]
        match live_port_name(socket).map(|n| crash_context::ipc::Client::create(&n)) {
            Some(Ok(l)) => {
                let _ = self.live.set(l);
            }
            Some(Err(e)) => {
                tracing::warn!(error = %e, "crash handler live port not connected");
            }
            None => {
                tracing::warn!("crash handler live port has no name");
            }
        }
        true
    }
    pub fn global() -> &'static CrashReport {
        GLOBAL.get().expect("CrashReport::init が先")
    }
    pub fn try_global() -> Option<&'static CrashReport> {
        GLOBAL.get()
    }
    /// 子に繋がったか（試験。落ちる役は繋がってから落ちる。段1設計 決め54）。
    #[cfg(test)]
    pub(crate) fn connected(&self) -> bool {
        self.client.get().is_some()
    }
    /// 子が先に送った知らせを受け終えたか（試験。子は1つの繋ぎの知らせを順に扱い、ping に答える。決め55）。
    #[cfg(test)]
    pub(crate) fn sync(&self) -> bool {
        self.client.get().is_some_and(|c| c.ping().is_ok())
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
        // macOS：異常検出の頼みの口をソケットより先に開く（親はソケットに繋いだ後にこの口を引く。段1設計 決め51 (2)）
        #[cfg(target_os = "macos")]
        match live_port_name(Path::new(socket_name)).map(|n| crash_context::ipc::Server::create(&n))
        {
            Some(Ok(port)) => {
                let dir = crashes_dir.to_path_buf();
                let _ = std::thread::Builder::new()
                    .name("crash-live".into())
                    .spawn(move || Handler::serve_live(port, &dir));
            }
            Some(Err(e)) => eprintln!("crash handler: cannot open the live port: {e}"),
            None => eprintln!("crash handler: the live port has no name"),
        }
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
    /// 子が書き終えるまで待つ（5秒まで。頼んだスレッドの stack が頼んだ所を写す。段1設計 決め51 (3)）。
    /// 戻りは報告のフォルダー（子が書けなくても extra.json は親が書く）。
    pub fn request(&self, error_number: Option<&str>) -> PathBuf {
        let _one = self.request_lock.lock().unwrap_or_else(|e| e.into_inner());
        // 同じ番号は1日の内は作り直さず、前の報告のフォルダーを返す（記録の行は `raise` が毎回書く。決め52）
        let key = error_number.unwrap_or_default().to_string();
        let mut reported = self.reported.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, prev)) = reported.get(&key) {
            if at.elapsed() < REPEAT_GAP {
                return prev.clone();
            }
        }
        let id = uuid::Uuid::now_v7();
        let dir = self.crashes_dir.join(id.to_string());
        reported.insert(key, (std::time::Instant::now(), dir.clone()));
        drop(reported);
        let msg = self.message(error_number, dir.clone());
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(
            dir.join(EXTRA_FILE),
            serde_json::to_vec_pretty(&msg.extra).unwrap_or_default(),
        );
        if let Some(c) = self.client.get() {
            if c.send_message(MSG_REQUEST, serde_json::to_vec(&msg).unwrap_or_default())
                .is_ok()
            {
                #[cfg(target_os = "macos")]
                self.send_live(id, &dir);
                #[cfg(not(target_os = "macos"))]
                let _ = id;
                wait_dump(&dir, REQUEST_WAIT);
            }
        }
        dir
    }

    /// macOS：今の task と今のスレッドの権利を2つ目の口で子へ渡し、書き終わりの知らせを待つ（段1設計 決め51 (2)）。
    #[cfg(target_os = "macos")]
    fn send_live(&self, id: uuid::Uuid, dir: &Path) {
        let Some(live) = self.live.get() else {
            note_err(dir, "live port not connected");
            return;
        };
        let (hi, lo) = id.as_u64_pair();
        // SAFETY: 今のスレッドの送りの権利を1つ得る（送った後に返す）。task の名は数を持たない写し
        let (task, thread) = unsafe {
            (
                mach2::traps::mach_task_self(),
                mach2::mach_init::mach_thread_self(),
            )
        };
        let ctx = crash_context::CrashContext {
            task,
            thread,
            handler_thread: mach2::port::MACH_PORT_NULL,
            exception: Some(crash_context::ExceptionInfo {
                kind: LIVE_KIND,
                code: hi,
                subcode: Some(lo),
            }),
        };
        let sent = live.send_crash_context(
            &ctx,
            Some(std::time::Duration::from_secs(2)),
            Some(REQUEST_WAIT),
        );
        // SAFETY: 上で得た今のスレッドの権利を返す
        unsafe { mach2::mach_port::mach_port_deallocate(task, thread) };
        match sent {
            Ok(Some(1)) => {}
            // 子が書けなかった（訳は子が `minidump.err` に書く。書けない時は親が残す）
            Ok(Some(_)) => note_err(dir, "live dump not written"),
            Ok(None) => note_err(dir, "live dump not acknowledged"),
            Err(e) => note_err(dir, &e.to_string()),
        }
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
    /// 直前の操作の種類。落ちた時の中身の箱も組み直す（例外の中では組まない。A17）。同じ物を子にも送って置く（決め55）。
    pub fn set_last_operation(&self, kind: &str) {
        if let Ok(mut s) = self.last_op.lock() {
            *s = kind.to_string();
        }
        let bytes = crash_message(&self.app_version, kind, &self.crash_dir);
        PREBUILT.write(&bytes);
        self.send_extra(&bytes);
    }
    /// 落ちた時の付随の情報を、落ちる前から子に置く（繋いだ時と直前の操作を置いた時。段1設計 決め55）。minidumper 0.11.0
    /// の macOS の子は、落ちた時の頼み（mach の口）を socket の知らせより先に扱うので、落ちた時の送りは間に合わない。
    /// 直前の操作を置いてから子の繰り返しの1回（10ミリ秒）より短い間に落ちると、その前の操作の名になり得る。
    fn send_extra(&self, bytes: &[u8]) {
        if let Some(c) = self.client.get() {
            if !bytes.is_empty() && bytes.len() <= PREBUILT_CAP {
                let _ = c.send_message(MSG_CRASH, bytes);
            }
        }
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

    /// 書いた一時のファイルを `minidump.dmp` に置き換える。書けなければ訳を `minidump.err` に（親はどちらかを待つ。
    /// 段1設計 決め51 (3)）。書き手はファイルを閉じてから返す（Windows は開いたままでは置き換えられない）。
    fn finish(dir: &Path, written: Result<(), String>) {
        let result = written.and_then(|()| {
            std::fs::rename(dir.join(DUMP_PART_FILE), dir.join(MINIDUMP_FILE))
                .map_err(|e| e.to_string())
        });
        if let Err(e) = result {
            let _ = std::fs::remove_file(dir.join(DUMP_PART_FILE));
            let _ = std::fs::write(dir.join(DUMP_ERR_FILE), e);
        }
    }

    /// 生きているプロセスの minidump（異常検出の時）。ヒープを含めない（既定）。
    #[cfg(target_os = "linux")]
    fn dump_live(dir: &Path, pid: u32) -> Result<(), String> {
        use minidump_writer::minidump_writer::MinidumpWriterConfig;
        let mut f = std::fs::File::create(dir.join(DUMP_PART_FILE)).map_err(|e| e.to_string())?;
        let mut cfg = MinidumpWriterConfig::new(pid as i32, pid as i32);
        cfg.skip_stacks_if_mapping_unreferenced().sanitize_stack();
        cfg.write(&mut f).map(|_| ()).map_err(|e| e.to_string())
    }
    /// Windows：親を開いて例外なしで書く（型は既定の Normal でヒープを含めない。スレッドの番号は例外が無い時と外の
    /// プロセスでは使われない。minidump-writer 0.13.0 の windows/minidump_writer.rs 156〜200行。段1設計 決め51 (1)）。
    #[cfg(windows)]
    fn dump_live(dir: &Path, pid: u32) -> Result<(), String> {
        let mut f = std::fs::File::create(dir.join(DUMP_PART_FILE)).map_err(|e| e.to_string())?;
        let ctx = minidump_writer::crash_context::CrashContext {
            exception_pointers: std::ptr::null(),
            exception_code: 0,
            process_id: pid,
            thread_id: 0,
        };
        minidump_writer::minidump_writer::MinidumpWriter::dump_crash_context(&ctx, None, &mut f)
            .map_err(|e| e.to_string())
    }

    /// macOS：2つ目の口で親の task と頼んだスレッドの権利を受け、欄のフォルダーに書いて知らせを返す（書けたら1）。
    /// 受けた権利は書いた後に返す。子が終わる（ソケットの繋ぎが0）まで受け続ける（段1設計 決め51 (2)）。
    #[cfg(target_os = "macos")]
    fn serve_live(mut port: crash_context::ipc::Server, crashes_dir: &Path) {
        loop {
            let mut got = match port.try_recv_crash_context(Some(std::time::Duration::from_secs(1)))
            {
                Ok(Some(got)) => got,
                Ok(None) => continue,
                Err(e) => {
                    eprintln!("crash handler: live port: {e}");
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    continue;
                }
            };
            let cc = got.crash_context;
            let dir = cc
                .exception
                .and_then(|e| live_dir(crashes_dir, e.kind, e.code, e.subcode));
            let ok = match &dir {
                Some(d) => {
                    // 欄は頼みの印に使ったので外す（例外の流れを書かない）
                    let ctx = crash_context::CrashContext {
                        task: cc.task,
                        thread: cc.thread,
                        handler_thread: cc.handler_thread,
                        exception: None,
                    };
                    let written = Self::dump_task(d, ctx);
                    let ok = written.is_ok();
                    Self::finish(d, written);
                    ok
                }
                None => false,
            };
            let _ = got
                .acker
                .send_ack(u32::from(ok), Some(std::time::Duration::from_secs(2)));
            // SAFETY: 受けた送りの権利を返す（NULL は返さない）
            unsafe {
                let me = mach2::traps::mach_task_self();
                for name in [cc.task, cc.thread, cc.handler_thread] {
                    if name != mach2::port::MACH_PORT_NULL {
                        mach2::mach_port::mach_port_deallocate(me, name);
                    }
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    fn dump_task(dir: &Path, ctx: crash_context::CrashContext) -> Result<(), String> {
        let mut f = std::fs::File::create(dir.join(DUMP_PART_FILE)).map_err(|e| e.to_string())?;
        minidump_writer::minidump_writer::MinidumpWriter::with_crash_context(ctx)
            .dump(&mut f)
            .map(|_| ())
            .map_err(|e| e.to_string())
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
    /// 落ちた時の頼みの書きの後（minidumper の `handle_crash_request` からだけ呼ばれる。生きている時の書きは別の道。
    /// 段1設計 決め51）。書けても書けなくても親は終わるので、子も終わる：minidumper 0.11.0 の macOS の道は、書いた後に
    /// 繋ぎを外しても繋ぎの数の合図（`on_client_disconnected`）を送らず、子が残り続けていた（決め54）。頼み手への知らせは
    /// Exit の前に送られる。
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
        LoopAction::Exit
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
                // macOS は親の task の権利が要るので2つ目の口で書く（`serve_live`。段1設計 決め51 (2)）
                #[cfg(not(target_os = "macos"))]
                Self::finish(&msg.dir, Self::dump_live(&msg.dir, msg.pid));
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
