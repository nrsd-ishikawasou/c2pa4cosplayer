// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 殻の試験（L2。試験の設計書 03 の T-L2-04）：閉じる時に入れ替えると決まったら、入れ替えが終わるまで窓を閉じず、工程を終えない（app-client の
//! 段1設計 決め172 (A)。本物の実行環境は最後の窓が消えると輪を終えて `process::exit` する）。tauri の偽の実行環境の輪は、
//! 閉じるの知らせ・窓の取り除き・終わりの頼みを本物と同じ順に回す（tauri 2.12.3 の test/mock_runtime.rs 1361〜1406行）。
//! 偽の実行環境は Builder の `on_window_event` を窓に付けない（同 722〜724行）ので、殻と同じ `close::on_close_requested`
//! を輪の受け（`RunEvent::WindowEvent`）から呼ぶ。入れ替えは失敗を返す形で流す（成功の `restart` は試験の実行物を
//! 起こし直す）。

#[path = "../src/close.rs"]
mod close;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use tauri::test::{mock_builder, mock_context, noop_assets};
use tauri::Manager;

#[test]
fn close_waits_for_the_install_before_the_process_ends() {
    let installed = Arc::new(AtomicBool::new(false));
    let decided = Arc::new(AtomicBool::new(false));
    let installing = Arc::new(AtomicBool::new(false));
    let app = mock_builder()
        .build(mock_context(noop_assets()))
        .expect("mock app");
    let w =
        tauri::WebviewWindowBuilder::new(&app, "main", tauri::WebviewUrl::App("index.html".into()))
            .build()
            .expect("window on the mock runtime");
    // 止まらなければ時間で落とす（偽の実行環境の輪は窓が残る限り回り続ける）
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(60));
        eprintln!("close_waits_for_the_install_before_the_process_ends: 60秒で輪が終わらない");
        std::process::exit(1);
    });
    let (done, asked) = (installed.clone(), decided.clone());
    // 偽の実行環境は輪が動く前の `close` を知らせにせず窓を外すだけ（mock_runtime.rs 90〜92行）なので、輪が動いてから
    // 閉じる。輪は窓が無くなり、終わりの頼みが止められなければ戻る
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
            let window = webview.window();
            let (done, asked) = (done.clone(), asked.clone());
            close::on_close_requested(
                &window,
                &api,
                &installing,
                move || {
                    asked.store(true, Ordering::SeqCst);
                    true
                },
                move |_h| async move {
                    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                    done.store(true, Ordering::SeqCst);
                    false
                },
            );
        }
        _ => {}
    });
    assert!(
        decided.load(Ordering::SeqCst),
        "閉じるの受けが呼ばれていない"
    );
    assert!(
        installed.load(Ordering::SeqCst),
        "入れ替えの終わりを待たずに工程が終わった"
    );
}
