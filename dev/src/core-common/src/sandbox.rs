// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 砂箱の見分け（Flatpak の版。第9章 2.1）。本人の確かめ（core-identity）とごみ箱へ移す道（core-case）が同じ規則で
//! 見分ける（core-case の段1設計 決め59）。

use std::path::Path;

/// Flatpak の砂箱の中か（`<root>/.flatpak-info`。Flatpak が箱の根に置く。flatpak-metadata(5)）。`root` は本番で `/`、
/// 試験は試験の場所。
pub fn in_flatpak(root: &Path) -> bool {
    root.join(".flatpak-info").exists()
}
