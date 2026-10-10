// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-026：使用中の印 `state/running`（第8章 2.1、第1章 7.8）。

use std::path::PathBuf;

pub struct RunMarker {
    path: PathBuf,
}

impl RunMarker {
    pub fn new(paths: &crate::paths::Paths) -> RunMarker {
        RunMarker {
            path: paths.state_dir().join("running"),
        }
    }
    /// 起動の時に書く。
    pub fn start(&self) -> std::io::Result<()> {
        if let Some(p) = self.path.parent() {
            std::fs::create_dir_all(p)?;
        }
        std::fs::write(&self.path, b"")
    }
    /// 正しく閉じた時に消す。
    pub fn clean_exit(&self) -> std::io::Result<()> {
        match std::fs::remove_file(&self.path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
    /// 残っていれば前回は正しく閉じられなかった。
    pub fn last_exit_was_clean(&self) -> bool {
        !self.path.exists()
    }
}
