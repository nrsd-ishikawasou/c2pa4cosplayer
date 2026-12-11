// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 試験だけの口：L1 の試験の作業の場所（試験の設計書 04 の「L1 の作業の場所の後始末」。段1設計 決め42、段2設計 決め42 の 4）。

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime};

/// 残す跡の古さ（直前の流しの分は、落ちた試験を調べるために残す）。
const KEEP: Duration = Duration::from_secs(60 * 60);

/// 作業の場所 `<OS の一時の場所>/c2pa4cosplayer-<name>-<UUID v7>` を作る。工程で前置きごとに最初の1回だけ、同じ
/// 前置きの1時間より古いフォルダーを先に消す。
pub fn tempdir(name: &str) -> PathBuf {
    let prefix = format!("c2pa4cosplayer-{name}-");
    sweep_stale_test_dirs(&prefix);
    let d = std::env::temp_dir().join(format!("{prefix}{}", uuid::Uuid::now_v7()));
    if let Err(e) = std::fs::create_dir_all(&d) {
        panic!("作業の場所を作れない {}: {e}", d.display());
    }
    d
}

/// 工程で前置きごとに1回の門。初めての時だけ OS の一時の場所を1時間前を境に掃き、初めてだったかを返す。
pub fn sweep_stale_test_dirs(prefix: &str) -> bool {
    static DONE: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    let first = DONE
        .get_or_init(|| Mutex::new(HashSet::new()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(prefix.to_string());
    if first {
        if let Some(cutoff) = SystemTime::now().checked_sub(KEEP) {
            sweep_dirs(&std::env::temp_dir(), prefix, cutoff);
        }
    }
    first
}

/// `root` の直下で、名が `prefix` で始まり、変更の時刻が `cutoff` より前のフォルダーを消す。ファイルと記号のリンクは
/// 消さない（本番が一時の場所に置くファイルと名が重なりうる。`DirEntry::file_type` はリンクをたどらない）。消せない物は飛ばす。
pub fn sweep_dirs(root: &Path, prefix: &str, cutoff: SystemTime) {
    let Ok(rd) = std::fs::read_dir(root) else {
        return;
    };
    for e in rd.flatten() {
        if !e
            .file_name()
            .to_str()
            .is_some_and(|n| n.starts_with(prefix))
        {
            continue;
        }
        if !e.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| t < cutoff);
        if old {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}
