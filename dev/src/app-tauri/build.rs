// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

fn main() {
    // Windows の app manifest に longPathAware（第3章 10.1。P-9 の段1設計 決め19）。Common-Controls v6 の依存は
    // tauri-build の既定と同じく残す（tauri の dialog が要る）。他の OS の組み立てでは使われない
    let windows = tauri_build::WindowsAttributes::new()
        .app_manifest(include_str!("windows-app-manifest.xml"));
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows))
        .expect("failed to run tauri-build");
}
