// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 命令（B-280〜B-293）。名前はページの表のまま。業務の判断は持たず core に渡す（第1章 6.1）。
//! 呼ぶ前に `Guard::check_state(名前, 状態)` を通す（app-tauri の包みが行う。本体の関数は通した前提）。

pub mod backup;
pub mod cases;
pub mod editor;
pub mod export;
pub mod grants;
pub mod guidance;
pub mod home;
pub mod identity;
pub mod identity_status;
pub mod notices;
pub mod os;
pub mod settings;
pub mod startup;
pub mod works;

use core_common::error::Event;

use crate::guard::Guard;
use crate::App;

/// 状態の門を通してから本体を呼ぶ（app-tauri の包みが使う）。
pub fn guarded<T>(app: &App, cmd: &str, f: impl FnOnce() -> Result<T, Event>) -> Result<T, Event> {
    Guard::check_state(cmd, app.state())?;
    f()
}
