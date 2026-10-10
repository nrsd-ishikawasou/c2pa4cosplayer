// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-010：落ちた時の報告（第1章 10.3、第10章 9）。Breakpad と同じ形。
//! 親（アプリ）は crash-handler で OS の例外を受け、minidumper の Client で子プロセスに頼む。
//! 子（`--crash-handler`）は minidumper の Server で minidump を書く（段2設計 crash）。

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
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
    client: Option<Client>,
    crashes_dir: PathBuf,
    app_version: String,
    last_op: Mutex<String>,
    /// 落ちた時に使う報告のフォルダー（例外の中でフォルダーの名前を決めないため、先に決めておく）。
    crash_dir: PathBuf,
    _child: Mutex<Option<std::process::Child>>,
}

static GLOBAL: OnceLock<CrashReport> = OnceLock::new();
static HANDLER: OnceLock<crash_handler::CrashHandler> = OnceLock::new();

struct OnCrash;

unsafe impl crash_handler::CrashEvent for OnCrash {
    fn on_crash(&self, ctx: &crash_handler::CrashContext) -> crash_handler::CrashEventResult {
        if let Some(cr) = GLOBAL.get() {
            if let Some(c) = &cr.client {
                let msg = cr.message(None, cr.crash_dir.clone());
                let _ = c.send_message(MSG_CRASH, serde_json::to_vec(&msg).unwrap_or_default());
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
        let client = Client::with_name(SocketName::Path(Path::new(socket_name))).ok();
        if client.is_none() {
            tracing::warn!("crash handler not connected");
        }
        let cr = CrashReport {
            client,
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
        let _ = GLOBAL.set(cr);
        if let Ok(h) = crash_handler::CrashHandler::attach(Box::new(OnCrash)) {
            // Linux の Yama（ptrace_scope=1）で子が親を読めるようにする（段2設計 crash）。
            #[cfg(target_os = "linux")]
            h.set_ptracer(child_pid);
            #[cfg(not(target_os = "linux"))]
            let _ = child_pid;
            let _ = HANDLER.set(h);
        }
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
        let mut server = Server::with_name(SocketName::Path(Path::new(socket_name)))
            .expect("crash server socket");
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
        if let Some(c) = &self.client {
            let _ = c.send_message(MSG_REQUEST, serde_json::to_vec(&msg).unwrap_or_default());
        }
        dir
    }
    /// OS の例外は crash-handler が受ける（`OnCrash`）。手で呼ぶのは試験だけ。
    pub fn on_crash(&self) {
        if let Some(c) = &self.client {
            let msg = self.message(None, self.crash_dir.clone());
            let _ = c.send_message(MSG_CRASH, serde_json::to_vec(&msg).unwrap_or_default());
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
    pub fn set_last_operation(&self, kind: &str) {
        if let Ok(mut s) = self.last_op.lock() {
            *s = kind.to_string();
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
