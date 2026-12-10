// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-003：SHA-256 とその16進（第11章 7.1。段1設計 34）。基盤の層を含む全 crate が使う。
//! 各 crate が自前に持っていた16進の関数は、それぞれの監査でここへ寄せる。

use std::io::Read;
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::Hash;

/// バイト列の SHA-256。
pub fn sha256(bytes: &[u8]) -> Hash {
    let d = Sha256::digest(bytes);
    let d: &[u8] = d.as_ref();
    let mut out = [0u8; 32];
    out.copy_from_slice(d);
    out
}

/// ファイルの SHA-256。64 KiB ずつ流して読み、大きな証拠を記憶に載せない。
pub fn sha256_file(path: &Path) -> std::io::Result<Hash> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = match f.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        h.update(&buf[..n]);
    }
    let d = h.finalize();
    let d: &[u8] = d.as_ref();
    let mut out = [0u8; 32];
    out.copy_from_slice(d);
    Ok(out)
}

/// 流しの SHA-256（読みながら・書きながら数える。core-backup の控えの項目。core-backup の段1設計 決め25）。
#[derive(Clone, Default)]
pub struct Sha256Stream(Sha256);

impl Sha256Stream {
    pub fn new() -> Sha256Stream {
        Sha256Stream(Sha256::new())
    }
    pub fn update(&mut self, bytes: &[u8]) {
        self.0.update(bytes);
    }
    pub fn finish(self) -> Hash {
        let d = self.0.finalize();
        let d: &[u8] = d.as_ref();
        let mut out = [0u8; 32];
        out.copy_from_slice(d);
        out
    }
}

/// 小文字の16進。
pub fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(DIGITS[(b >> 4) as usize] as char);
        s.push(DIGITS[(b & 0x0f) as usize] as char);
    }
    s
}
