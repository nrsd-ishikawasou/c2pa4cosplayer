// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! Mach-O の署名の区画を除いた中身の SHA-256（第11章 DD-11-14。段1設計 決め26）。
//!
//! macOS の配布物は同梱の ONNX ランタイムを本体と同じ身元（Developer ID・自己署名の証明書・アドホック）で署名し直すので、
//! SHA-256 が取り元と変わる。署名し直し（codesign。中で cctools の misc/codesign_allocate.c）が変えるのは、LC_CODE_SIGNATURE
//! の dataoff・datasize と、`__LINKEDIT` の LC_SEGMENT_64 の filesize・vmsize と、署名の区画そのもの（dataoff は署名でない
//! linkedit の終わりを丸めた所で、前の丸めと同じなら同じ値）。その4つの欄を0にし、署名の区画の前で切って末尾の0（署名の前の
//! 詰め物）を除いた物は、誰が署名し直しても変わらない。同じ規則を tools/macho_content_hash.py が持つ。署名そのもの（暗号）は
//! 確かめない：Developer ID の版は読み込みの時に OS のライブラリの検証が確かめる。

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const MH_MAGIC_64: u32 = 0xfeed_facf;
const LC_SEGMENT_64: u32 = 0x19;
const LC_CODE_SIGNATURE: u32 = 0x1d;
/// 命令の並びの上限（超える物は読まない。段2設計 決め22 の RX2）。
const MAX_CMDS: usize = 1 << 20;
const CHUNK: usize = 64 * 1024;

/// 薄い 64 ビットの Mach-O（本アプリの macOS の配布物は aarch64 だけ）の、署名の区画を除いた中身の SHA-256 の16進。
/// fat・32 ビット・署名の命令が無い・形の外れは None。
pub(crate) fn content_sha256(path: &Path) -> Option<String> {
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let mut head = vec![0u8; 32];
    f.read_exact(&mut head).ok()?;
    if le32(&head, 0)? != MH_MAGIC_64 {
        return None;
    }
    let ncmds = le32(&head, 16)? as usize;
    let sizeofcmds = le32(&head, 20)? as usize;
    if sizeofcmds > MAX_CMDS {
        return None;
    }
    head.resize(32 + sizeofcmds, 0);
    f.read_exact(&mut head[32..]).ok()?;
    let end_cmds = head.len() as u64;
    let mut off = 32usize;
    let mut dataoff = None;
    for _ in 0..ncmds {
        let cmd = le32(&head, off)?;
        let size = le32(&head, off + 4)? as usize;
        let next = off.checked_add(size)?;
        if size < 8 || next > head.len() {
            return None;
        }
        if cmd == LC_CODE_SIGNATURE && size >= 16 {
            dataoff = Some(u64::from(le32(&head, off + 8)?));
            head[off + 8..off + 16].fill(0);
        } else if cmd == LC_SEGMENT_64
            && size >= 72
            && segname(&head[off + 8..off + 24]) == b"__LINKEDIT"
        {
            head[off + 32..off + 40].fill(0);
            head[off + 48..off + 56].fill(0);
        }
        off = next;
    }
    let dataoff = dataoff?;
    if dataoff < end_cmds || dataoff > len {
        return None;
    }
    // 末尾の0を除く：dataoff から前へ読み、最後の0でないバイトを探す（命令の並びの終わりで止める）
    let mut buf = vec![0u8; CHUNK];
    let mut end = dataoff;
    while end > end_cmds {
        let n = (end - end_cmds).min(CHUNK as u64) as usize;
        f.seek(SeekFrom::Start(end - n as u64)).ok()?;
        f.read_exact(&mut buf[..n]).ok()?;
        match buf[..n].iter().rposition(|&b| b != 0) {
            Some(i) => {
                end = end - n as u64 + i as u64 + 1;
                break;
            }
            None => end -= n as u64,
        }
    }
    let mut h = core_common::hash::Sha256Stream::new();
    h.update(&head);
    f.seek(SeekFrom::Start(end_cmds)).ok()?;
    let mut left = end - end_cmds;
    while left > 0 {
        let n = left.min(CHUNK as u64) as usize;
        f.read_exact(&mut buf[..n]).ok()?;
        h.update(&buf[..n]);
        left -= n as u64;
    }
    Some(core_common::hash::hex(&h.finish()))
}

/// 区画の名（16バイト、0で終わる）。
fn segname(raw: &[u8]) -> &[u8] {
    &raw[..raw.iter().position(|&b| b == 0).unwrap_or(raw.len())]
}

fn le32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        b.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}
