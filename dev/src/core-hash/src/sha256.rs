// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-050：SHA-256（第3章 2）。ファイルは流し読み。

use std::io::Read;
use std::path::Path;

use core_common::Hash;
use sha2::{Digest, Sha256};

pub fn sha256_bytes(bytes: &[u8]) -> Hash {
    Sha256::digest(bytes).into()
}

pub fn sha256_file(path: &Path) -> std::io::Result<Hash> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().into())
}

pub fn hex(hash: &Hash) -> String {
    hash.iter().map(|b| format!("{b:02x}")).collect()
}
