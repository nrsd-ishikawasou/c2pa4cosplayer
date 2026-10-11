#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""3つの OS で書き出した同じ作品の画素の差（第1章 14.2 の5、T-L5-06）。

  tools/pixel_diff.py --max 1 a.jpg b.jpg [c.jpg …]

全ての組で、同じ位置の画素の値（RGB の各成分）の差の最大値を印字し、--max を超えれば 1 を返す。
大きさが違えば 1。画像の読み込みは Pillow（CI の pixels-compare の job が pip で入れる）。
"""
import argparse
import sys


def max_diff(a, b):
    """同じ大きさの2つの RGB の画像の、成分ごとの差の最大値。"""
    if a.size != b.size:
        return None
    pa, pb = a.getdata(), b.getdata()
    m = 0
    for x, y in zip(pa, pb):
        for u, v in zip(x, y):
            d = u - v if u >= v else v - u
            if d > m:
                m = d
    return m


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--max", type=int, default=1)
    ap.add_argument("files", nargs="+")
    args = ap.parse_args(argv)
    from PIL import Image

    imgs = [(f, Image.open(f).convert("RGB")) for f in args.files]
    worst = 0
    for i in range(len(imgs)):
        for j in range(i + 1, len(imgs)):
            d = max_diff(imgs[i][1], imgs[j][1])
            if d is None:
                print(f"{imgs[i][0]} vs {imgs[j][0]}: size differs {imgs[i][1].size} vs {imgs[j][1].size}")
                return 1
            print(f"{imgs[i][0]} vs {imgs[j][0]}: max diff {d}")
            worst = max(worst, d)
    print(f"max diff over all pairs: {worst} (limit {args.max})")
    return 1 if worst > args.max else 0


if __name__ == "__main__":
    sys.exit(main())
