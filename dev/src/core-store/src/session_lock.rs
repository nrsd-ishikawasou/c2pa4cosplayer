// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-030：フォルダーの使用中の印 `lock`（第1章 10.2。OS のファイルの鍵。Rust 標準の `File::try_lock`）。

use std::fs::File;
use std::path::Path;

use core_common::error::{Category, Event};

/// 落とすと OS が解く。
#[derive(Debug)]
pub struct SessionLock {
    _file: File,
}

impl SessionLock {
    /// 取れなければ STO-009（呼ぶ側は読むだけで開く）。
    pub fn acquire(dir: &Path) -> Result<SessionLock, Event> {
        std::fs::create_dir_all(dir).map_err(|_| Event::new(Category::STO, 6))?;
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join("lock"))
            .map_err(|_| Event::new(Category::STO, 6))?;
        match file.try_lock() {
            Ok(()) => Ok(SessionLock { _file: file }),
            Err(std::fs::TryLockError::WouldBlock) => Err(Event::new(Category::STO, 9)),
            Err(std::fs::TryLockError::Error(_)) => Err(Event::new(Category::STO, 6)),
        }
    }
}
