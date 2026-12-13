// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-002：操作の記録（第1章 10.4）。tracing の JSON Lines、英語、info。
//! 行の欄の名前（全ブロックが書く契約。段1設計 15）：`op`、`error_number`、`count`、`elapsed_ms`。

use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

pub const FIELD_OP: &str = "op";
pub const FIELD_ERROR_NUMBER: &str = "error_number";
pub const FIELD_COUNT: &str = "count";
pub const FIELD_ELAPSED_MS: &str = "elapsed_ms";

pub const FILE_NAME: &str = "app.log";
/// 1ファイル10MB で切り替え、5本（合計50MB）。初期値（第1章 10.4）。
pub const MAX_FILE_BYTES: u64 = 10 * 1024 * 1024;
pub const MAX_FILES: usize = 5;

struct Rolling {
    dir: PathBuf,
    app_version: String,
    file: File,
    written: u64,
}

impl Rolling {
    fn open(dir: &Path, app_version: &str) -> std::io::Result<Rolling> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join(FILE_NAME);
        let file = OpenOptions::new().append(true).create(true).open(&path)?;
        let written = file.metadata()?.len();
        let mut r = Rolling {
            dir: dir.to_path_buf(),
            app_version: app_version.to_string(),
            file,
            written,
        };
        if written == 0 {
            r.header()?;
        }
        Ok(r)
    }
    /// 新しいファイルの先頭にアプリの版（段2設計）。
    fn header(&mut self) -> std::io::Result<()> {
        let line = format!(
            "{{\"app_version\":{}}}\n",
            serde_json::to_string(&self.app_version).unwrap()
        );
        self.file.write_all(line.as_bytes())?;
        self.written += line.len() as u64;
        Ok(())
    }
    fn roll(&mut self) -> std::io::Result<()> {
        let name = |i: usize| {
            if i == 0 {
                self.dir.join(FILE_NAME)
            } else {
                self.dir.join(format!("{FILE_NAME}.{i}"))
            }
        };
        let _ = std::fs::remove_file(name(MAX_FILES - 1));
        for i in (1..MAX_FILES).rev() {
            let _ = std::fs::rename(name(i - 1), name(i));
        }
        self.file = OpenOptions::new().append(true).create(true).open(name(0))?;
        self.written = 0;
        self.header()
    }
}

impl Write for Rolling {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.written + buf.len() as u64 > MAX_FILE_BYTES {
            self.roll()?;
        }
        let n = self.file.write(buf)?;
        self.written += n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

#[derive(Clone)]
struct Shared(Arc<Mutex<Rolling>>);

impl Write for Shared {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().write(buf)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.0.lock().unwrap().flush()
    }
}

struct Init {
    dir: PathBuf,
    _guard: tracing_appender::non_blocking::WorkerGuard,
}

static INIT: OnceLock<Init> = OnceLock::new();

/// 記録の既定の絞り（`NRSD_LOG` が無い時）。ONNX Runtime の内部の記録（`ort::logging`）は警告から：モデルを読むたびに
/// グラフの変換と記憶の割り当ての INFO を数十行書き、第1章 10.4 の「書くこと」に当たらない（段1設計 決め49）。
/// DHT の部品 mainline の受けの口（`mainline::rpc::socket`）は誤りから：時間切れを `WouldBlock` の時だけ黙って
/// 扱い、Windows の時間切れ（`TimedOut`）は受けの時間切れ（50ms）のたびに警告を書いて記録を埋める（決め50）。
pub const DEFAULT_FILTER: &str = "info,ort::logging=warn,mainline::rpc::socket=error";

/// 10MB で切り替え、合計50MB。`NRSD_LOG=debug` で詳細。工程に1度だけで、始め済みなら何もしない（別の置き場に記録の
/// ファイルを作らない。段1設計 決め46）。
pub fn init_logging(dir: &Path, app_version: &str) {
    if INIT.get().is_some() {
        return;
    }
    let rolling = match Rolling::open(dir, app_version) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("logging: {e}");
            return;
        }
    };
    let (writer, guard) = tracing_appender::non_blocking(Shared(Arc::new(Mutex::new(rolling))));
    let filter = tracing_subscriber::EnvFilter::try_from_env("NRSD_LOG")
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new(DEFAULT_FILTER));
    let _ = tracing_subscriber::fmt()
        .json()
        .with_env_filter(filter)
        .with_writer(writer)
        .with_ansi(false)
        .try_init();
    let _ = INIT.set(Init {
        dir: dir.to_path_buf(),
        _guard: guard,
    });
    tracing::info!(app_version, "start");
}

/// 指摘の文面に添える直近のエラーの番号の数（第1章 10.4 の初期値。段1設計 決め46）。
pub const RECENT_ERRORS: usize = 10;

/// 新しい方から n 件（指摘の文面は `RECENT_ERRORS`）のエラーの番号。
pub fn recent_errors(n: usize) -> Vec<String> {
    let Some(init) = INIT.get() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for i in 0..MAX_FILES {
        let path = if i == 0 {
            init.dir.join(FILE_NAME)
        } else {
            init.dir.join(format!("{FILE_NAME}.{i}"))
        };
        let Ok(f) = File::open(&path) else { continue };
        let lines: Vec<String> = BufReader::new(f).lines().map_while(Result::ok).collect();
        for line in lines.iter().rev() {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(line) {
                if let Some(num) = v.pointer("/fields/error_number").and_then(|x| x.as_str()) {
                    out.push(num.to_string());
                    if out.len() >= n {
                        return out;
                    }
                }
            }
        }
    }
    out
}

/// ファイル名だけ（写真の場所の全体は書かない）。
pub fn path_for_log(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// 問い合わせの部分と断片を落とす。
pub fn url_for_log(url: &str) -> String {
    match url::Url::parse(url) {
        Ok(mut u) => {
            u.set_query(None);
            u.set_fragment(None);
            u.to_string()
        }
        Err(_) => url.split(['?', '#']).next().unwrap_or("").to_string(),
    }
}

/// ログに見つかった目印（試験の設計書 T-L1-17）。
#[cfg(any(test, feature = "test-support"))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub file: std::path::PathBuf,
    /// 1から数えた行。
    pub line: usize,
    pub needle: String,
}

/// T-14 の確かめ（第1章 10.4 の「書かないこと」。段1設計 24）：`dir`（記録の場所の `logs/`）の
/// `app.log` と切り替えた古いファイルを行ごとに読み、目印を含む行を返す。L1 の各シーケンスの終わりに呼ぶ。
#[cfg(any(test, feature = "test-support"))]
pub fn find_in_logs(dir: &Path, needles: &[&str]) -> Vec<Hit> {
    let mut hits = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return hits;
    };
    let mut files: Vec<std::path::PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(FILE_NAME))
        })
        .collect();
    files.sort();
    for f in files {
        let Ok(bytes) = std::fs::read(&f) else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes);
        for (i, line) in text.lines().enumerate() {
            for n in needles {
                if !n.is_empty() && line.contains(n) {
                    hits.push(Hit {
                        file: f.clone(),
                        line: i + 1,
                        needle: (*n).to_string(),
                    });
                }
            }
        }
    }
    hits
}
