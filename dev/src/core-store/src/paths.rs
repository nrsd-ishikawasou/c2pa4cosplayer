// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-020：置き場所（第1章 9.1、第8章 2.1）。3つの場所は app-client が渡す（段1設計 1）。

use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Paths {
    data: PathBuf,
    cache: PathBuf,
    log: PathBuf,
}

/// 第8章 2.1 の表の、アプリのデータの場所の下のフォルダー。
pub const DATA_DIRS: &[&str] = &[
    "identity",
    "identity/past_roots",
    "identity/history",
    "works",
    "cases",
    "approvals",
    "approvals/docs",
    "templates",
    "assets",
    "sessions",
    "reference",
    "state",
    "state/outbox",
    "crashes",
    "migration-backup",
];
pub const CACHE_DIRS: &[&str] = &["thumbs", "kits"];

impl Paths {
    pub fn new(data_dir: &Path, cache_dir: &Path, log_dir: &Path) -> Paths {
        Paths {
            data: data_dir.to_path_buf(),
            cache: cache_dir.to_path_buf(),
            log: log_dir.to_path_buf(),
        }
    }
    pub fn data_dir(&self) -> &Path {
        &self.data
    }
    pub fn cache_dir(&self) -> &Path {
        &self.cache
    }
    pub fn log_dir(&self) -> &Path {
        &self.log
    }
    /// `state/`（第8章 2.1）。
    pub fn state_dir(&self) -> PathBuf {
        self.data.join("state")
    }
    /// 第8章 2.1 のフォルダーを作る。
    pub fn ensure_layout(&self) -> std::io::Result<()> {
        for d in DATA_DIRS {
            std::fs::create_dir_all(self.data.join(d))?;
        }
        for d in CACHE_DIRS {
            std::fs::create_dir_all(self.cache.join(d))?;
        }
        std::fs::create_dir_all(&self.log)
    }
    /// Windows の長いパスの接頭 `\\?\`（第3章 10.1）。他の OS はそのまま。
    pub fn long(path: &Path) -> PathBuf {
        #[cfg(windows)]
        {
            let s = path.to_string_lossy();
            if s.starts_with("\\\\?\\") || !path.is_absolute() {
                return path.to_path_buf();
            }
            if let Some(rest) = s.strip_prefix("\\\\") {
                return PathBuf::from(format!("\\\\?\\UNC\\{rest}"));
            }
            return PathBuf::from(format!("\\\\?\\{s}"));
        }
        #[cfg(not(windows))]
        path.to_path_buf()
    }
}
