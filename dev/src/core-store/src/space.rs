// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-031：空き容量（第8章 6.1）。fs4。

use std::path::Path;

pub fn free_space(path: &Path) -> std::io::Result<u64> {
    let mut p = path;
    while !p.exists() {
        p = p
            .parent()
            .ok_or_else(|| std::io::Error::other("no existing ancestor"))?;
    }
    fs4::available_space(p)
}
