// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 命令（B-280〜B-293）。名前はページの表のまま。業務の判断は持たず core に渡す（第1章 6.1）。
//! 呼ぶ前に `Guard::check_state(名前, 状態)` を通す（app-tauri の包みが行う。本体の関数は通した前提）。

pub mod backup;
pub mod cases;
pub mod editor;
pub mod exporting;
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
    // 記録を消した後は終える命令のほかを断る（消した場所に書き戻させない。段1設計 決め127）
    if app.is_wiped() && cmd != "exit_app" {
        return Err(crate::inp(19));
    }
    Guard::check_state(cmd, app.state())?;
    f()
}

/// 殻が画面へ返す失敗の線上の形（第1章 10.3、第17稿 5.3。段1設計 21）。
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct AppError {
    /// `SIG-012` の形。異常検出は登録済みの番号か `<分類>-000`。
    pub number: String,
    pub args: Vec<core_common::error::Arg>,
}

impl From<Event> for AppError {
    fn from(e: Event) -> AppError {
        AppError {
            number: e.number_text(),
            args: e.args,
        }
    }
}

impl From<core_common::error::Fault> for AppError {
    fn from(f: core_common::error::Fault) -> AppError {
        AppError {
            number: f.number_text(),
            args: Vec::new(),
        }
    }
}
