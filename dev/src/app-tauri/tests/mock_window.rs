// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 殻の試験（L2。WP-0 (d)：MockRuntime で窓が作れるか。第11章 7.1 のとおり webkit2gtk を持つ容器で回す）。

use tauri::test::{mock_builder, mock_context, noop_assets};

#[test]
fn mock_runtime_can_create_the_main_window() {
    let app = mock_builder()
        .build(mock_context(noop_assets()))
        .expect("mock app");
    let w = tauri::WebviewWindowBuilder::new(&app, "main", tauri::WebviewUrl::App("index.html".into()))
        .build()
        .expect("window on the mock runtime");
    assert_eq!(w.label(), "main");
}
