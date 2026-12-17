// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 殻の試験（L2。試験の設計書 03 の T-L2-04）：閉じる時と工程の終わりの殻の流れ（app-client の段1設計 決め172 (A)・
//! 決め173）。本物の実行環境は最後の窓が消えると輪を終えて `process::exit` する。tauri の偽の実行環境の輪は、閉じるの
//! 知らせ・窓の取り除き・終わりの頼み・終わり（`RunEvent::Exit`）を本物と同じ順に回す（tauri 2.12.3 の
//! test/mock_runtime.rs 1361〜1419行）。殻と同じく輪の受け（`RunEvent::WindowEvent`・`RunEvent::Exit`）から `close` の
//! 関数を呼ぶ。入れ替えは失敗を返す形で流す（成功の `restart` は試験の実行物を起こし直す）。

#[path = "../src/close.rs"]
mod close;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tauri::test::{mock_builder, mock_context, noop_assets};
use tauri::Manager;

/// 止まらなければ時間で落とす（偽の実行環境の輪は窓が残る限り回り続ける）。
fn watchdog(name: &'static str) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(60));
        eprintln!("{name}: 60秒で輪が終わらない");
        std::process::exit(1);
    });
}

fn flag() -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(false))
}

/// 偽の実行環境の app と "main" の窓。輪が動く前の `close` は知らせにならず窓を外すだけ（mock_runtime.rs 90〜92行）
/// なので、閉じるのは輪の受けの `RunEvent::Ready` で。
fn app_with_window() -> (
    tauri::App<tauri::test::MockRuntime>,
    tauri::WebviewWindow<tauri::test::MockRuntime>,
) {
    let app = mock_builder()
        .build(mock_context(noop_assets()))
        .expect("mock app");
    let w =
        tauri::WebviewWindowBuilder::new(&app, "main", tauri::WebviewUrl::App("index.html".into()))
            .build()
            .expect("window on the mock runtime");
    (app, w)
}

/// 決め172 (A)：入れ替えると決まったら、入れ替えが終わるまで窓を閉じず輪が終わらない。閉じる時の流れが済んだ後の
/// 終わりでは OS の終了の流れを流さない（決め173 の GC1）。
#[test]
fn close_waits_for_the_install_before_the_process_ends() {
    watchdog("close_waits_for_the_install_before_the_process_ends");
    let (installed, closed, os_exit) = (flag(), flag(), flag());
    let state = Arc::new(close::CloseState::default());
    let (app, w) = app_with_window();
    let (done, ran, exited) = (installed.clone(), closed.clone(), os_exit.clone());
    app.run(move |h, event| match event {
        tauri::RunEvent::Ready => w.close().expect("close"),
        tauri::RunEvent::WindowEvent {
            label,
            event: tauri::WindowEvent::CloseRequested { api, .. },
            ..
        } => {
            // `get_window` は feature `unstable` の物（tauri 2.12.3 の lib.rs 567行）なので、webview の窓から引く
            let ww = h.get_webview_window(&label).expect("window");
            let webview: &tauri::Webview<_> = ww.as_ref();
            let (done, ran) = (done.clone(), ran.clone());
            close::on_close_requested(
                &webview.window(),
                &api,
                &state,
                || false,
                move || {
                    ran.store(true, Ordering::SeqCst);
                    true
                },
                move |_h| async move {
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    done.store(true, Ordering::SeqCst);
                    false
                },
            );
        }
        tauri::RunEvent::Exit => close::on_exit(&state, || exited.store(true, Ordering::SeqCst)),
        _ => {}
    });
    assert!(
        closed.load(Ordering::SeqCst),
        "閉じる時の流れが走っていない"
    );
    assert!(
        installed.load(Ordering::SeqCst),
        "入れ替えの終わりを待たずに工程が終わった"
    );
    assert!(
        !os_exit.load(Ordering::SeqCst),
        "閉じる時の流れの後に OS の終了の流れも流した"
    );
}

/// 決め173 (D)・(F)：利用者の長い処理の途中は、確かめを頼んで窓を閉じず、閉じる時の流れも流さない。そのまま工程が
/// 終われば（OS の終了等）、終わりの受けが OS の終了の流れを1度流す。
#[test]
fn close_asks_while_busy_and_exit_runs_the_os_exit_flow() {
    watchdog("close_asks_while_busy_and_exit_runs_the_os_exit_flow");
    let (asked, closed, alive, os_exit) = (flag(), flag(), flag(), flag());
    let state = Arc::new(close::CloseState::default());
    let (app, w) = app_with_window();
    // 確かめの後も窓が残る事を見てから、窓を壊して輪を終える（OS の終了の代わり）
    let (handle, seen) = (app.handle().clone(), alive.clone());
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1500));
        if let Some(ww) = handle.get_webview_window("main") {
            seen.store(true, Ordering::SeqCst);
            let _ = ww.destroy();
        }
    });
    let (a, ran, exited) = (asked.clone(), closed.clone(), os_exit.clone());
    app.run(move |h, event| match event {
        tauri::RunEvent::Ready => w.close().expect("close"),
        tauri::RunEvent::WindowEvent {
            label,
            event: tauri::WindowEvent::CloseRequested { api, .. },
            ..
        } => {
            let ww = h.get_webview_window(&label).expect("window");
            let webview: &tauri::Webview<_> = ww.as_ref();
            let (a, ran) = (a.clone(), ran.clone());
            close::on_close_requested(
                &webview.window(),
                &api,
                &state,
                move || {
                    a.store(true, Ordering::SeqCst);
                    true
                },
                move || {
                    ran.store(true, Ordering::SeqCst);
                    false
                },
                |_h| async { false },
            );
        }
        tauri::RunEvent::Exit => close::on_exit(&state, || {
            assert!(
                !exited.swap(true, Ordering::SeqCst),
                "OS の終了の流れを2度流した"
            );
        }),
        _ => {}
    });
    assert!(asked.load(Ordering::SeqCst), "確かめを頼んでいない");
    assert!(alive.load(Ordering::SeqCst), "確かめを頼んだのに窓を閉じた");
    assert!(
        !closed.load(Ordering::SeqCst),
        "確かめの前に閉じる時の流れを流した"
    );
    assert!(
        os_exit.load(Ordering::SeqCst),
        "終わりで OS の終了の流れを流していない"
    );
}

/// 決め173 (F) の GC1：終わりの受けは、閉じる時の流れが済んでいれば何もせず、途中なら済むのを待ち（5秒まで）、
/// 始まっていなければ OS の終了の流れを流す。
#[test]
fn exit_runs_the_os_exit_flow_only_without_the_close_flow() {
    let run = |state: &close::CloseState| {
        let called = AtomicBool::new(false);
        close::on_exit(state, || called.store(true, Ordering::SeqCst));
        called.load(Ordering::SeqCst)
    };
    assert!(
        run(&close::CloseState::default()),
        "閉じる時の流れの無い終わり"
    );
    let done = close::CloseState::default();
    done.running.store(true, Ordering::SeqCst);
    done.done.store(true, Ordering::SeqCst);
    assert!(!run(&done), "閉じる時の流れが済んだ後の終わり");
    let busy = Arc::new(close::CloseState::default());
    busy.running.store(true, Ordering::SeqCst);
    let b = busy.clone();
    let t = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        b.done.store(true, Ordering::SeqCst);
    });
    assert!(!run(&busy), "閉じる時の流れの途中の終わりは済むのを待つ");
    t.join().unwrap();
}
