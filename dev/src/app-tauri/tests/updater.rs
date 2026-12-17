// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 殻の試験（L2。試験の設計書 03 の T-L2-04）：置いた物の入れ替えの案内（app-client の段1設計 決め137）。127.0.0.1 の使い捨ての案内から、
//! tauri-plugin-updater の `check()` が置いた物の版の `Update` を作る。`install` は入れ物を書き換えるので流さない
//! （手順書 10 の受け入れの「1つ前の版からの更新」で見る）。

use tauri::test::{mock_builder, mock_context, noop_assets};
use tauri_plugin_updater::UpdaterExt;

#[test]
fn staged_install_manifest_builds_an_update() {
    let mut ctx = mock_context(noop_assets());
    // 殻の設定と同じ形（P-9 の段1設計 決め30）：案内の場所は置かず、127.0.0.1 の HTTP を通す
    ctx.config_mut().plugins.0.insert(
        "updater".into(),
        serde_json::json!({ "pubkey": "dW51c2Vk", "dangerousInsecureTransportProtocol": true }),
    );
    let app = mock_builder()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .build(ctx)
        .expect("mock app");
    // mock の app の版は 0.1.0（tauri の mock_context）。それより新しい置いた物
    let staged = app_client::updater::Staged {
        version: "0.2.0".into(),
        path: std::path::PathBuf::from("unused"),
        sha256: "00".repeat(32),
        signature: "c2ln".into(),
        verified: true,
    };
    let manifest = app_client::updater::serve_install_manifest(&staged).unwrap();
    let updater = app
        .handle()
        .updater_builder()
        .endpoints(vec![manifest.url])
        .unwrap()
        .no_proxy()
        .build()
        .unwrap();
    let update = tauri::async_runtime::block_on(updater.check())
        .unwrap()
        .expect("置いた物の版の Update");
    assert_eq!(update.version, "0.2.0");
    assert_eq!(update.signature, "c2ln");
}
