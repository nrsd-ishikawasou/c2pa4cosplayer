#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""2つの ELF の実行物を節ごとに比べ、違う節を出す（再現可能ビルドの比べの赤の訳。P-10 の段1設計 決め43）。

  tools/diff_elf_sections.py <a> <b>     同じなら 0、違えば 1、ELF でなければ 2
違う節ごとに、名・大きさ・違うバイトの数・初めに違う所の前後の字（印字できる字だけ）を出す。GitHub Actions の中
（`GITHUB_ACTIONS=true`）では節ごとに `::error` の注記にする（1つの段に10まで。ログは認証が無いと読めないため）。
"""
import os
import struct
import sys

from known_red import escape, fit, utf8_stdout

CONTEXT = 48
SHOWN = 3
MAX_NOTES = 10
CHUNK = 1 << 16
NOBITS = 8
BUILD_ID = ".note.gnu.build-id"


def sections(data):
    """ELF の節の表 → {名: (型, ファイルの中の位置, 大きさ, 番地)}。64・32ビット、小さい端・大きい端。ELF でなければ ValueError。"""
    if data[:4] != b"\x7fELF" or data[4] not in (1, 2) or data[5] not in (1, 2):
        raise ValueError("not an ELF file")
    e = "<" if data[5] == 1 else ">"
    if data[4] == 2:
        shoff = struct.unpack_from(e + "Q", data, 0x28)[0]
        shentsize, shnum, shstrndx = struct.unpack_from(e + "HHH", data, 0x3A)
        place = (e + "QQQ", 0x10)
    else:
        shoff = struct.unpack_from(e + "I", data, 0x20)[0]
        shentsize, shnum, shstrndx = struct.unpack_from(e + "HHH", data, 0x2E)
        place = (e + "III", 0x0C)

    def header(i):
        base = shoff + i * shentsize
        name, typ = struct.unpack_from(e + "II", data, base)
        addr, off, size = struct.unpack_from(place[0], data, base + place[1])
        return name, typ, off, size, addr

    _, _, stroff, strsize, _ = header(shstrndx)
    names = data[stroff : stroff + strsize]
    out = {}
    for i in range(1, shnum):
        name, typ, off, size, addr = header(i)
        label = names[name : names.index(b"\0", name)].decode("utf-8", "replace")
        out[label if label not in out else f"{label}#{i}"] = (typ, off, size, addr, i)
    return out


def symbols(data, secs):
    """`.symtab` と `.strtab` の関数の記号（STT_FUNC）→ [(番地, 大きさ, 名, 節の番号)]。無ければ空（strip した実行物。
    決め52）。節の番号は記号が属する節（再配置の形の .o は節の番地が全部0なので、番地だけでは引けない。決め55）。"""
    if ".symtab" not in secs or ".strtab" not in secs:
        return []
    e = "<" if data[5] == 1 else ">"
    _, soff, ssize, _, _ = secs[".symtab"]
    _, toff, tsize, _, _ = secs[".strtab"]
    strtab = data[toff : toff + tsize]
    out = []
    if data[4] == 2:
        for base in range(soff, soff + ssize - 23, 24):
            name, info, _, shndx, value, size = struct.unpack_from(e + "IBBHQQ", data, base)
            if info & 0xF == 2 and size:
                out.append((value, size, name, shndx))
    else:
        for base in range(soff, soff + ssize - 15, 16):
            name, value, size, info, _, shndx = struct.unpack_from(e + "IIIBBH", data, base)
            if info & 0xF == 2 and size:
                out.append((value, size, name, shndx))
    return [(v, s, strtab[n : strtab.index(b"\0", n)].decode("utf-8", "replace"), x) for v, s, n, x in out]


def symbol_at(syms, addr, index):
    """節 `index` に属し、番地を含む関数の記号の名（無ければ None。節の番号が SHN_XINDEX の記号は引かない）。"""
    for value, size, name, shndx in syms:
        if shndx == index and value <= addr < value + size:
            return name
    return None


def printable(raw):
    return "".join(chr(c) if 32 <= c < 127 else "." for c in raw)


def differing(x, y):
    """同じ長さの2つ → (違うバイトの数, 前後を見せる位置の並び（互いに 2*CONTEXT 以上離れた初めの SHOWN か所）)。"""
    count, shown = 0, []
    for start in range(0, len(x), CHUNK):
        cx, cy = x[start : start + CHUNK], y[start : start + CHUNK]
        if cx == cy:
            continue
        for i, (p, q) in enumerate(zip(cx, cy)):
            if p != q:
                count += 1
                at = start + i
                if len(shown) < SHOWN and (not shown or at - shown[-1] >= 2 * CONTEXT):
                    shown.append(at)
    return count, shown


def compare(a, b):
    """違う節ごとに (名, 文) の並び。節の違いが無くてもファイルが違えば、節の外の初めの違いを1つ。"""
    sa, sb = sections(a), sections(b)
    syms = symbols(a, sa)
    out = []
    for name in [*sa, *(n for n in sb if n not in sa)]:
        if name not in sb or name not in sa:
            side, (_, _, size, _, _) = ("a", sa[name]) if name in sa else ("b", sb[name])
            out.append((name, f"only in {side} ({size} bytes)"))
            continue
        (ta, oa, za, addr, index), (_, ob, zb, _, _) = sa[name], sb[name]
        if za != zb:
            out.append((name, f"size {za} -> {zb} bytes"))
            continue
        if ta == NOBITS:
            continue
        x, y = a[oa : oa + za], b[ob : ob + zb]
        if x == y:
            continue
        count, shown = differing(x, y)
        lines = [f"{count} of {za} bytes differ; first at +0x{shown[0]:x}"]
        for at in shown:
            lo, hi = max(0, at - CONTEXT), at + CONTEXT
            func = symbol_at(syms, addr + at, index)
            if func:
                lines.append(f"+0x{at:x} in {func}")
            lines += [f"+0x{at:x} a: {printable(x[lo:hi])}", f"+0x{at:x} b: {printable(y[lo:hi])}"]
        if name == BUILD_ID:
            lines.append("(the build id is a hash of the contents; it differs whenever anything else differs)")
        out.append((name, "\n".join(lines)))
    if not out and a != b:
        at = next(i for i, (p, q) in enumerate(zip(a, b)) if p != q) if len(a) == len(b) else min(len(a), len(b))
        out.append(("(outside the sections)", f"first difference at file offset 0x{at:x} (sizes {len(a)} and {len(b)})"))
    return out


def main(argv=None):
    utf8_stdout()
    argv = argv if argv is not None else sys.argv[1:]
    if len(argv) != 2:
        print(__doc__, file=sys.stderr)
        return 2
    a, b = (open(p, "rb").read() for p in argv)
    try:
        diffs = compare(a, b)
    except (ValueError, struct.error) as e:
        print(f"diff_elf_sections: {e}", file=sys.stderr)
        return 2
    github = os.environ.get("GITHUB_ACTIONS") == "true"
    for i, (name, text) in enumerate(diffs):
        if github and i < MAX_NOTES:
            print(f"::error title={escape('REPRODUCIBLE DIFF ' + name, prop=True)}::{escape(fit(text))}")
        elif not github:
            print(f"== {name}\n{text}")
    if github and len(diffs) > MAX_NOTES:
        print(f"::error title=REPRODUCIBLE DIFF::{len(diffs) - MAX_NOTES} more sections differ")
    return 1 if diffs else 0


if __name__ == "__main__":
    sys.exit(main())
