// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 閉じる時（S-01d）の殻の流れ（app-client の段1設計 決め172 (A)）。ほかの module に依らない（L2 の試験
//! tests/close.rs が `#[path]` で読む）。

use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{AppHandle, CloseRequestApi, Manager, Runtime, Window};

/// 窓の閉じるの受け。`decide` は中心の閉じる時の処理（入れ替えるなら真）、`install` は入れ替え（済めば真）。
///
/// 入れ替えると決まったら、入れ替えが終わるまで窓を閉じない。最後の窓が消えると tauri-runtime-wry 2.12.1 は輪を終え
/// （lib.rs 4256〜4269行）、tao 0.37.1 の輪は終わりで `process::exit` する（Linux event_loop.rs 1007行）ので、閉じたままの
/// 裏の入れ替えは待たれない（段1設計 決め172 (A)）。入れ替えたら起動し直し、入れ替えられなければ窓を壊して、殻の
/// ふつうの終わりの道で終える（置いた物と次の起動の印は残り、次の起動が入れ替えを試して失敗を知らせる。段2設計 GB2）。
pub fn on_close_requested<R, D, I, F>(
    window: &Window<R>,
    api: &CloseRequestApi,
    installing: &AtomicBool,
    decide: D,
    install: I,
) where
    R: Runtime,
    D: FnOnce() -> bool,
    I: FnOnce(AppHandle<R>) -> F + Send + 'static,
    F: Future<Output = bool> + Send + 'static,
{
    // 入れ替えの途中の2度目の閉じるは閉じるを止めるだけ（閉じる時の処理と入れ替えを2度流さない。段2設計 GB5）
    if installing.load(Ordering::SeqCst) {
        api.prevent_close();
        return;
    }
    if !decide() {
        return;
    }
    installing.store(true, Ordering::SeqCst);
    api.prevent_close();
    let _ = window.hide();
    let (h, w) = (window.app_handle().clone(), window.clone());
    tauri::async_runtime::spawn(async move {
        if install(h.clone()).await {
            h.restart();
        }
        let _ = w.destroy();
    });
}
