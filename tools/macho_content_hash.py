#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""Mach-O（薄い 64 ビット）の、署名の区画を除いた中身の SHA-256（第11章 DD-11-14。core-mark の段1設計 決め26）。

署名し直し（codesign。中で cctools の codesign_allocate）が変える所だけを0にする：LC_CODE_SIGNATURE の dataoff・datasize と、
`__LINKEDIT` の LC_SEGMENT_64 の vmsize・filesize。署名の区画の前（dataoff）で切り、末尾の0（署名の前の詰め物）を除いた物を
SHA-256 に通す。同じ規則を core-mark の `codesign::content_sha256` が持ち、両方の試験が同じ見本の値を見る。
REUSE.toml の macOS のランタイムの注記の `nrsd-sha256-content` は、取り元の dylib をこの道具に通した値。

  python3 tools/macho_content_hash.py <file>    中身の SHA-256 を16進で印字（読めない形なら 1）
"""
import hashlib
import struct
import sys

MH_MAGIC_64 = 0xFEEDFACF
LC_SEGMENT_64 = 0x19
LC_CODE_SIGNATURE = 0x1D
MAX_CMDS = 1 << 20


def content_sha256(data):
    """中身の SHA-256 の16進。薄い 64 ビットの Mach-O で署名の命令を持たない・形の外れは None。"""
    if len(data) < 32 or struct.unpack_from("<I", data, 0)[0] != MH_MAGIC_64:
        return None
    ncmds, sizeofcmds = struct.unpack_from("<II", data, 16)
    end_cmds = 32 + sizeofcmds
    if sizeofcmds > MAX_CMDS or end_cmds > len(data):
        return None
    head = bytearray(data[:end_cmds])
    off, dataoff = 32, None
    for _ in range(ncmds):
        if off + 8 > end_cmds:
            return None
        cmd, size = struct.unpack_from("<II", head, off)
        if size < 8 or off + size > end_cmds:
            return None
        if cmd == LC_CODE_SIGNATURE and size >= 16:
            dataoff = struct.unpack_from("<I", head, off + 8)[0]
            struct.pack_into("<II", head, off + 8, 0, 0)
        elif cmd == LC_SEGMENT_64 and size >= 72 and bytes(head[off + 8 : off + 24]).rstrip(b"\0") == b"__LINKEDIT":
            struct.pack_into("<Q", head, off + 32, 0)
            struct.pack_into("<Q", head, off + 48, 0)
        off += size
    if dataoff is None or dataoff < end_cmds or dataoff > len(data):
        return None
    end = dataoff
    while end > end_cmds and data[end - 1] == 0:
        end -= 1
    h = hashlib.sha256()
    h.update(bytes(head))
    h.update(data[end_cmds:end])
    return h.hexdigest()


def main(argv=None):
    argv = sys.argv[1:] if argv is None else argv
    if len(argv) != 1:
        print("使い方：macho_content_hash.py <file>", file=sys.stderr)
        return 2
    with open(argv[0], "rb") as f:
        got = content_sha256(f.read())
    if got is None:
        print(f"薄い 64 ビットの署名のある Mach-O でない：{argv[0]}", file=sys.stderr)
        return 1
    print(got)
    return 0


if __name__ == "__main__":
    sys.exit(main())
