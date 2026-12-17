// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 閉じる時（S-01d）と工程の終わり（第9章 4.1 の OS の終了）の殻の流れ（app-client の段1設計 決め172 (A)・決め173）。
//! ほかの module に依らない（L2 の試験 tests/close.rs が `#[path]` で読む）。

use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tauri::{AppHandle, CloseRequestApi, Manager, Runtime, Window};

/// 閉じる時の流れの状態（工程に1つ）。
#[derive(Default)]
pub struct CloseState {
    /// 閉じる時の流れが始まった（2度目の閉じるは止めるだけ。段2設計 GB5）。
    pub running: AtomicBool,
    /// 閉じる時の流れ（中心の `on_close`）が済んだ（工程の終わりで OS の終了の流れを流さない。決め173 の GC1）。
    pub done: AtomicBool,
}

/// 窓の閉じるの受け。`ask` は中心の確かめ（利用者の長い処理の途中なら画面に確かめを頼んで真）、`close` は中心の閉じる時の
/// 流れ（長い処理を止めて待ち、保存・控え・印。入れ替えるなら真）、`install` は入れ替え（済めば真）。
///
/// 閉じる時の流れは長い処理の止まりを待つので、窓を隠して裏の糸で流し、済んでから窓を壊す。最後の窓が消えると
/// tauri-runtime-wry 2.12.1 は輪を終え（lib.rs 4256〜4269行）、tao 0.37.1 の輪は終わりで `process::exit` する（Linux
/// event_loop.rs 1007行）ので、窓を閉じたままの裏の仕事は待たれない（決め172 (A)）。入れ替えたら起動し直し、入れ替えられ
/// なければ窓を壊して殻のふつうの終わりの道で終える（置いた物と次の起動の印は残り、次の起動が入れ替えを試して失敗を
/// 知らせる。段2設計 GB2）。
pub fn on_close_requested<R, A, C, I, F>(
    window: &Window<R>,
    api: &CloseRequestApi,
    state: &Arc<CloseState>,
    ask: A,
    close: C,
    install: I,
) where
    R: Runtime,
    A: FnOnce() -> bool,
    C: FnOnce() -> bool + Send + 'static,
    I: FnOnce(AppHandle<R>) -> F + Send + 'static,
    F: Future<Output = bool> + Send + 'static,
{
    if state.running.load(Ordering::SeqCst) {
        api.prevent_close();
        return;
    }
    // 利用者の長い処理の途中は画面が確かめる（窓は出したまま。決め173 (D)）
    if ask() {
        api.prevent_close();
        return;
    }
    state.running.store(true, Ordering::SeqCst);
    api.prevent_close();
    let _ = window.hide();
    let (h, w, st) = (window.app_handle().clone(), window.clone(), state.clone());
    tauri::async_runtime::spawn(async move {
        let swap = tauri::async_runtime::spawn_blocking(close)
            .await
            .unwrap_or(false);
        st.done.store(true, Ordering::SeqCst);
        if swap && install(h.clone()).await {
            h.restart();
        }
        let _ = w.destroy();
    });
}

/// 工程の終わり（`RunEvent::Exit`）の受け。閉じる時の流れが済んでいなければ OS の終了の流れ（`os_exit`：中心の
/// `on_os_exit`）を流す：macOS のメニューの終了・ログアウト（`applicationWillTerminate`）、Windows の電源断・ログオフ
/// （WM_ENDSESSION）、信号（決め173 (F)）。閉じる時の流れの途中なら、済むのを5秒まで待つ。
pub fn on_exit(state: &CloseState, os_exit: impl FnOnce()) {
    let start = Instant::now();
    while state.running.load(Ordering::SeqCst)
        && !state.done.load(Ordering::SeqCst)
        && start.elapsed() < Duration::from_secs(5)
    {
        std::thread::sleep(Duration::from_millis(50));
    }
    if !state.done.load(Ordering::SeqCst) {
        os_exit();
    }
}
