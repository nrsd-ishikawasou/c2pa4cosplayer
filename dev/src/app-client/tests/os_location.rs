// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 更新を入れ替えられない場所の見分け（`updater::read_only_install`。第9章 2.1）を、その OS の本物の mount で確かめる
//! （段1設計 決め144）。macOS の枝は封じた系の volume と、hdiutil で作って読むだけで付けた DMG に当てる。CI の pixels の
//! job の Linux でない段で流す。

#[cfg(target_os = "macos")]
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use app_client::updater::read_only_install;

/// `<root>/x.app/Contents/MacOS/x` を作って実行物の道を返す。
fn fake_app(root: &Path) -> PathBuf {
    let exe = root.join("x.app").join("Contents").join("MacOS").join("x");
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    std::fs::write(&exe, b"x").unwrap();
    exe
}

#[test]
fn read_only_install_on_this_os() {
    let dir = core_common::testing::tempdir("client-location");
    let src = dir.join("src");
    let exe = fake_app(&src);
    assert!(!read_only_install(&exe), "書ける場所の .app");
    #[cfg(target_os = "macos")]
    {
        // 封じた系の volume（読むだけ）の上の .app
        let calc = Path::new("/System/Applications/Calculator.app/Contents/MacOS/Calculator");
        assert!(calc.exists(), "{calc:?}");
        assert!(read_only_install(calc), "{calc:?}");
        // ディスクイメージ（Tauri の DMG と同じ UDZO）を読むだけで付けた中の .app
        let dmg = dir.join("t.dmg");
        let mnt = dir.join("mnt");
        std::fs::create_dir_all(&mnt).unwrap();
        let hdiutil = |args: &[&OsStr]| {
            std::process::Command::new("hdiutil")
                .args(args)
                .status()
                .is_ok_and(|s| s.success())
        };
        assert!(hdiutil(&[
            "create".as_ref(),
            "-quiet".as_ref(),
            "-srcfolder".as_ref(),
            src.as_os_str(),
            "-format".as_ref(),
            "UDZO".as_ref(),
            "-volname".as_ref(),
            "t".as_ref(),
            dmg.as_os_str(),
        ]));
        assert!(hdiutil(&[
            "attach".as_ref(),
            "-quiet".as_ref(),
            "-nobrowse".as_ref(),
            "-readonly".as_ref(),
            "-mountpoint".as_ref(),
            mnt.as_os_str(),
            dmg.as_os_str(),
        ]));
        let inside = mnt.join("x.app").join("Contents").join("MacOS").join("x");
        let got = read_only_install(&inside);
        let detached = hdiutil(&["detach".as_ref(), "-quiet".as_ref(), mnt.as_os_str()]);
        assert!(got, "{inside:?}");
        assert!(detached, "外せた");
    }
    #[cfg(not(target_os = "macos"))]
    {
        assert!(!read_only_install(Path::new(
            "/System/Applications/Calculator.app/Contents/MacOS/Calculator"
        )));
    }
}
