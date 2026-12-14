#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""2つの ELF の実行物を節ごとに比べ、違う節を出す（再現可能ビルドの比べの赤の訳。P-10 の段1設計 決め43）。

  tools/diff_elf_sections.py [--known <宣言> --rustc <版>] <a> <b>     同じなら 0、違えば 1、ELF でなければ 2
違う節ごとに、名・大きさ・違うバイトの数・初めに違う所の前後の字（印字できる字だけ）を出す。GitHub Actions の中
（`GITHUB_ACTIONS=true`）では節ごとに `::error` の注記にする（1つの段に10まで。ログは認証が無いと読めないため）。
`--known` と `--rustc` を渡すと、道具（コンパイラ）の欠けとして宣言した関数（tools/known_repro_diff.txt の、その rustc の
版の行）の中の違いを分ける。違いが全部その中と、中身のハッシュの build-id だけなら 0（`::warning` の注記。決め70）。
"""
import argparse
import bisect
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


def symbol_table(syms):
    """節の番号 → (番地の並び, [(番地, 大きさ, 名)])。番地で並べて二分で引く（違うバイトを全部引く時に数万の記号を毎回
    なめない。決め70 の KR6）。"""
    by = {}
    for value, size, name, shndx in syms:
        by.setdefault(shndx, []).append((value, size, name))
    out = {}
    for shndx, rows in by.items():
        rows.sort()
        out[shndx] = ([r[0] for r in rows], rows)
    return out


def lookup(table, addr, index):
    """節 `index` に属し、番地を含む関数の記号の名（無ければ None）。"""
    starts, rows = table.get(index, ([], []))
    i = bisect.bisect_right(starts, addr) - 1
    if i >= 0:
        value, size, name = rows[i]
        if value <= addr < value + size:
            return name
    return None


def known_patterns(text, rustc):
    """宣言のファイル（1行 = `<rustc の版> <記号の名の一部>  # 訳`）から、その版の行の字の並び。"""
    out = []
    for line in text.splitlines():
        line = line.split("#", 1)[0].split()
        if len(line) == 2 and line[0] == rustc:
            out.append(line[1])
    return out


def differing_offsets(x, y):
    """同じ長さの2つの違うバイトの位置（違う塊の中だけをなめる）。"""
    for start in range(0, len(x), CHUNK):
        cx, cy = x[start : start + CHUNK], y[start : start + CHUNK]
        if cx != cy:
            for i, (p, q) in enumerate(zip(cx, cy)):
                if p != q:
                    yield start + i


UNKNOWN_CAP = 100_000  # 知らない違いのバイトをここまで数えたら打ち切る（まるで違う実行物で全部をなめない）


def classify(a, b, patterns):
    """違いを宣言の内と知らない違いに分ける（決め70）→ (知らない違いの説明の並び, {宣言の関数: 違うバイトの数})。説明が
    空なら宣言の内だけ。節の出入り・大きさの違い・関数の外・宣言に無い関数（関数ごとのバイトの数を全部）・節の外の
    バイトの違いは知らない違い。build-id は、ほかの違いが全部宣言の内の時だけ通す（中身のハッシュなので、それだけが
    違う事は無い。起きたら知らない違い）。"""
    sa, sb = sections(a), sections(b)
    if set(sa) != set(sb) or len(a) != len(b):
        return ["the sections or the file sizes differ"], {}
    table = symbol_table(symbols(a, sa))
    known, unknown, problems, build_id, covered, seen = {}, {}, [], False, [], 0
    for name, (ta, oa, za, addr, index) in sa.items():
        tb, ob, zb, _, _ = sb[name]
        if za != zb or ta != tb or oa != ob:
            problems.append(f"{name}: the layout differs")
            continue
        if ta == NOBITS:
            continue
        covered.append((oa, oa + za))
        x, y = a[oa : oa + za], b[ob : ob + zb]
        if x == y:
            continue
        if name == BUILD_ID:
            build_id = True
            continue
        for at in differing_offsets(x, y):
            func = lookup(table, addr + at, index)
            if func is not None and any(p in func for p in patterns):
                known[func] = known.get(func, 0) + 1
                continue
            key = f"{name}: {func if func else 'outside any function'}"
            unknown[key] = unknown.get(key, 0) + 1
            seen += 1
            if seen >= UNKNOWN_CAP:
                problems.append(f"stopped counting after {UNKNOWN_CAP} unknown bytes")
                break
    # 節の外（ELF の見出し・節の表・隙間）のバイト
    pos = 0
    for lo, hi in sorted(covered) + [(len(a), len(a))]:
        if lo > pos and a[pos:lo] != b[pos:lo]:
            problems.append("bytes outside the sections differ")
            break
        pos = max(pos, hi)
    if build_id and not known and not unknown:
        problems.append("only the build id differs")
    problems += [f"{n} bytes in {k}" for k, n in sorted(unknown.items(), key=lambda kv: -kv[1])]
    return problems, known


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
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--known", help="道具の欠けとして宣言した関数のファイル（tools/known_repro_diff.txt）")
    p.add_argument("--rustc", help="宣言のうち使う rustc の版（dev/src/rust-toolchain.toml の channel）")
    p.add_argument("a")
    p.add_argument("b")
    args = p.parse_args(argv if argv is not None else sys.argv[1:])
    a, b = (open(f, "rb").read() for f in (args.a, args.b))
    github = os.environ.get("GITHUB_ACTIONS") == "true"
    try:
        if args.known and args.rustc and a != b:
            patterns = known_patterns(open(args.known, encoding="utf-8").read(), args.rustc)
            problems, known = classify(a, b, patterns)
            kept = [f"{n} bytes in {func}" for func, n in sorted(known.items())]
            if not problems and known:
                lines = [f"{sum(known.values())} bytes differ, all inside the toolchain differences declared for rustc "
                         f"{args.rustc} in {os.path.basename(args.known)} (and the build id, a hash of the contents)"]
                text = "\n".join(lines + kept)
                print(f"::warning title=REPRODUCIBLE KNOWN DIFF::{escape(fit(text))}" if github else f"== known\n{text}")
                return 0
            # 宣言の外の違いを関数ごとに全部（1度の比べで、どの関数を調べるかが決まるように。決め70）
            lines = [f"differences outside the declared toolchain differences for rustc {args.rustc}:"] + problems
            if kept:
                lines += ["inside the declared ones:"] + kept
            text = "\n".join(lines)
            print(f"::error title=REPRODUCIBLE UNKNOWN DIFF::{escape(fit(text))}" if github else f"== unknown\n{text}")
        diffs = compare(a, b)
    except (ValueError, struct.error) as e:
        print(f"diff_elf_sections: {e}", file=sys.stderr)
        return 2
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
