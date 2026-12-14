// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! Mach-O の署名の区画（LC_CODE_SIGNATURE）から CodeDirectory の flags と Team ID を読む（段1設計 決め22 の (4)）。
//!
//! 形は Apple の xnu の cs_blobs.h：区画は SuperBlob（0xfade0cc0、big-endian）で、索引の型0が CodeDirectory
//! （0xfade0c02）。flags は CodeDirectory の頭から12バイト目、teamOffset は版 0x20200 からの48バイト目。署名そのもの（暗号）は
//! 確かめない：ランタイムを読み込む時に OS のライブラリの検証が確かめる。読めない形は署名なし（None）として扱う。

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// Hardened Runtime（CodeDirectory の flags）。
pub(crate) const CS_RUNTIME: u32 = 0x0001_0000;

const MH_MAGIC_64: u32 = 0xfeed_facf;
const LC_CODE_SIGNATURE: u32 = 0x1d;
const CSMAGIC_EMBEDDED_SIGNATURE: u32 = 0xfade_0cc0;
const CSMAGIC_CODEDIRECTORY: u32 = 0xfade_0c02;
const CSSLOT_CODEDIRECTORY: u32 = 0;
const CS_SUPPORTSTEAMID: u32 = 0x0002_0200;
/// 命令の並びと署名の区画の上限（超える物は読まない。段2設計 決め22 の RX2）。
const MAX_CMDS: usize = 1 << 20;
const MAX_SIG: usize = 16 << 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Signature {
    pub team: Option<String>,
    pub flags: u32,
}

/// 薄い 64 ビットの Mach-O の署名を読む（本アプリの macOS の配布物は aarch64 だけ）。fat・32 ビット・署名なし・形の外れは None。
pub(crate) fn read(path: &Path) -> Option<Signature> {
    let mut f = File::open(path).ok()?;
    let mut head = [0u8; 32];
    f.read_exact(&mut head).ok()?;
    if le32(&head, 0)? != MH_MAGIC_64 {
        return None;
    }
    let ncmds = le32(&head, 16)? as usize;
    let sizeofcmds = le32(&head, 20)? as usize;
    if sizeofcmds > MAX_CMDS {
        return None;
    }
    let mut cmds = vec![0u8; sizeofcmds];
    f.read_exact(&mut cmds).ok()?;
    let mut off = 0usize;
    let mut sig = None;
    for _ in 0..ncmds {
        let cmd = le32(&cmds, off)?;
        let size = le32(&cmds, off + 4)? as usize;
        if size < 8 {
            return None;
        }
        if cmd == LC_CODE_SIGNATURE {
            sig = Some((
                le32(&cmds, off + 8)? as u64,
                le32(&cmds, off + 12)? as usize,
            ));
        }
        off = off.checked_add(size)?;
    }
    let (dataoff, datasize) = sig?;
    if !(12..=MAX_SIG).contains(&datasize) {
        return None;
    }
    f.seek(SeekFrom::Start(dataoff)).ok()?;
    let mut blob = vec![0u8; datasize];
    f.read_exact(&mut blob).ok()?;
    code_directory(&blob)
}

fn code_directory(blob: &[u8]) -> Option<Signature> {
    if be32(blob, 0)? != CSMAGIC_EMBEDDED_SIGNATURE {
        return None;
    }
    let count = be32(blob, 8)? as usize;
    for i in 0..count {
        let at = 12usize.checked_add(i.checked_mul(8)?)?;
        if be32(blob, at)? != CSSLOT_CODEDIRECTORY {
            continue;
        }
        let cd = blob.get(be32(blob, at + 4)? as usize..)?;
        if be32(cd, 0)? != CSMAGIC_CODEDIRECTORY {
            return None;
        }
        let cd = cd.get(..be32(cd, 4)? as usize)?;
        let version = be32(cd, 8)?;
        let flags = be32(cd, 12)?;
        let team = match version >= CS_SUPPORTSTEAMID {
            true => match be32(cd, 48)? as usize {
                0 => None,
                o => {
                    let s = cd.get(o..)?;
                    let end = s.iter().position(|&b| b == 0)?;
                    Some(std::str::from_utf8(&s[..end]).ok()?.to_string())
                }
            },
            false => None,
        };
        return Some(Signature { team, flags });
    }
    None
}

/// 本体（`exe`）の署名が Hardened Runtime で空でない Team ID を持ち、`lib` の署名の Team ID がそれと同じ（段1設計 決め22 の (3)）。
pub(crate) fn same_team_hardened(exe: &Path, lib: &Path) -> bool {
    let (Some(e), Some(l)) = (read(exe), read(lib)) else {
        return false;
    };
    match (e.team, l.team) {
        (Some(t), Some(u)) => e.flags & CS_RUNTIME != 0 && !t.is_empty() && t == u,
        _ => false,
    }
}

fn le32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        b.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}

fn be32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(
        b.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}
