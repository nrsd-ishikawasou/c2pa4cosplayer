// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-012：進みと取り消し（第1章 10.5）。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Progress {
    pub done: u32,
    pub total: u32,
    /// 残りの見込み（秒）。
    pub eta: Option<u64>,
}

/// 協調的な取り消し。長い処理は区切りごとに確かめる。
#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn new() -> Cancel {
        Cancel::default()
    }
    pub fn is_requested(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
    pub fn request(&self) {
        self.0.store(true, Ordering::SeqCst)
    }
}
