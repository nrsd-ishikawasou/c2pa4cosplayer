// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-031：空き容量（第8章 6.1）。fs4。しきい値と判定はここ、知らせは app-client（段1設計 23）。

use std::path::Path;

use crate::paths::Paths;

/// 第8章 6.1 の「空きが1GB（初期値）を下回ったら知らせる」（1024³。保持の掃除の縮小の画像の1GB と同じ数え方）。
pub const LOW_SPACE: u64 = 1024 * 1024 * 1024;

pub fn free_space(path: &Path) -> std::io::Result<u64> {
    let mut p = path;
    while !p.exists() {
        p = p
            .parent()
            .ok_or_else(|| std::io::Error::other("no existing ancestor"))?;
    }
    fs4::available_space(p)
}

/// data の置き場の空きが `LOW_SPACE` を下回れば、その空きのバイト数。測れなければ None（知らせない）。
pub fn low(paths: &Paths) -> Option<u64> {
    free_space(paths.data_dir()).ok().and_then(low_with)
}

/// 判定だけ（試験のため）。
pub(crate) fn low_with(free: u64) -> Option<u64> {
    (free < LOW_SPACE).then_some(free)
}
