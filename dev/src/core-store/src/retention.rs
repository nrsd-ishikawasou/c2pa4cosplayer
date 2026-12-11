// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-028：保持と自動の削除（第1章 8.4、第8章 6.1）。`sessions/` と出力フォルダーには触れない。

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::paths::Paths;
use crate::Hash;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Removed {
    pub path: PathBuf,
    pub reason: Reason,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// 操作の記録 90日。
    LogAge,
    /// 落ちた時の報告 10件・30日。
    CrashReport,
    /// 縮小の画像 1GB 超の古いもの。
    ThumbCache,
    /// 移行の写し 30日。
    MigrationBackup,
    /// 残った一時のファイル。
    TempFile,
    /// 使われなくなった素材。
    UnreferencedAsset,
}

/// 初期値（第1章 8.4、第8章 6.1）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub log_days: u64,
    pub crash_keep: usize,
    pub crash_days: u64,
    pub thumb_cache_bytes: u64,
    pub migration_backup_days: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            log_days: 90,
            crash_keep: 10,
            crash_days: 30,
            thumb_cache_bytes: 1024 * 1024 * 1024,
            migration_backup_days: 30,
        }
    }
}

fn older_than(p: &Path, days: u64) -> bool {
    std::fs::metadata(p)
        .and_then(|m| m.modified())
        .map(|t| {
            SystemTime::now().duration_since(t).unwrap_or_default()
                > Duration::from_secs(days * 86400)
        })
        .unwrap_or(false)
}

fn entries(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|rd| rd.flatten().map(|e| e.path()).collect())
        .unwrap_or_default()
}

fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for p in entries(&d) {
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push(p);
            }
        }
    }
    out
}

fn modified(p: &Path) -> SystemTime {
    std::fs::metadata(p)
        .and_then(|m| m.modified())
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

fn dir_size(dir: &Path) -> u64 {
    let mut total = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for p in entries(&d) {
            if p.is_dir() {
                stack.push(p);
            } else {
                total += std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
            }
        }
    }
    total
}

/// 起動の時。
/// `started` は呼ぶ工程の始まり（それより後に変わった一時の名は、この工程の書き手の物なので消さない。段1設計 決め65）。
pub fn sweep(paths: &Paths, started: std::time::SystemTime) -> Vec<Removed> {
    sweep_with(paths, Limits::default(), started)
}

pub(crate) fn sweep_with(
    paths: &Paths,
    limits: Limits,
    started: std::time::SystemTime,
) -> Vec<Removed> {
    let mut removed = Vec::new();
    // 操作の記録
    for p in entries(paths.log_dir()) {
        if p.is_file() && older_than(&p, limits.log_days) && std::fs::remove_file(&p).is_ok() {
            removed.push(Removed {
                path: p,
                reason: Reason::LogAge,
            });
        }
    }
    // 落ちた時の報告（新しい順に10件。30日より前）
    let mut crashes: Vec<PathBuf> = entries(&paths.data_dir().join("crashes"))
        .into_iter()
        .filter(|p| p.is_dir())
        .collect();
    crashes.sort_by_key(|p| std::cmp::Reverse(modified(p)));
    for (i, p) in crashes.into_iter().enumerate() {
        if (i >= limits.crash_keep || older_than(&p, limits.crash_days))
            && std::fs::remove_dir_all(&p).is_ok()
        {
            removed.push(Removed {
                path: p,
                reason: Reason::CrashReport,
            });
        }
    }
    // 縮小の画像
    let thumbs = paths.cache_dir().join("thumbs");
    if dir_size(&thumbs) > limits.thumb_cache_bytes {
        // 作業ごとのフォルダーの下も含めて、古い更新日時から
        let mut files: Vec<(SystemTime, PathBuf)> = files_under(&thumbs)
            .into_iter()
            .map(|p| (modified(&p), p))
            .collect();
        files.sort();
        let mut size = dir_size(&thumbs);
        for (_, p) in files {
            if size <= limits.thumb_cache_bytes {
                break;
            }
            let len = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
            if std::fs::remove_file(&p).is_ok() {
                size = size.saturating_sub(len);
                removed.push(Removed {
                    path: p,
                    reason: Reason::ThumbCache,
                });
            }
        }
    }
    // 移行の写し：済みの印のある物だけを、印の日時から数えて（印の無い物は途中で止まった移行で、
    // 次の移行の初めに元へ戻すので消さない。段1設計 19）
    for p in entries(&paths.data_dir().join("migration-backup")) {
        if p.is_dir()
            && p.join("done").is_file()
            && older_than(&p.join("done"), limits.migration_backup_days)
            && std::fs::remove_dir_all(&p).is_ok()
        {
            removed.push(Removed {
                path: p,
                reason: Reason::MigrationBackup,
            });
        }
    }
    // 残った一時のファイル（sessions/ は core-work の事柄）
    let exclude = vec![paths.data_dir().join("sessions")];
    for p in crate::atomic::sweep_temps(paths.data_dir(), &exclude, started) {
        removed.push(Removed {
            path: p,
            reason: Reason::TempFile,
        });
    }
    removed
}

/// 控えのまとめ直しの時だけ。候補は core-backup が core-work から集めて渡す。
pub fn sweep_assets(paths: &Paths, unreferenced: &[Hash]) -> Vec<Removed> {
    let mut removed = Vec::new();
    for h in unreferenced {
        let name = core_common::hash::hex(h);
        let p = paths.data_dir().join("assets").join(name);
        if p.is_file() && std::fs::remove_file(&p).is_ok() {
            removed.push(Removed {
                path: p,
                reason: Reason::UnreferencedAsset,
            });
        }
    }
    removed
}
