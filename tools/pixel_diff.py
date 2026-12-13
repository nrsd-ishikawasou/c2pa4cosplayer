#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""3つの OS で書き出した同じ作品の画素の差（第1章 14.2 の5、T-L5-06）。

  tools/pixel_diff.py --max 2 [--over 1 --share 0.001] a.jpg b.jpg [c.jpg …]

全ての組で、同じ位置の画素の値（RGB の各成分）の差の最大値を印字し、--max を超えれば 1 を返す。
--over L があれば、差が L を超える画素が全体の --share を超える組も 1（web-platform-tests の reftest の fuzzy と
同じ形：差の最大と画素の数で許す。P-10 の段1設計 決め50）。大きさが違えば 1。画像の読み込みは Pillow。
"""
import argparse
import os
import sys
from pathlib import Path

# 同じフォルダーの known_red.py（試験は importlib でこのファイルだけを読むので、探す道に足してから読む）
sys.path.insert(0, str(Path(__file__).resolve().parent))
from known_red import escape, fit, utf8_stdout  # noqa: E402


def max_diff(a, b):
    """同じ大きさの2つの RGB の画像の、成分ごとの差の最大値。"""
    if a.size != b.size:
        return None
    pa, pb = a.get_flattened_data(), b.get_flattened_data()
    m = 0
    for x, y in zip(pa, pb):
        for u, v in zip(x, y):
            d = u - v if u >= v else v - u
            if d > m:
                m = d
    return m


def over_limit(a, b, limit):
    """同じ大きさの2つの RGB の画像で、成分の差が limit を超える画素の数と、初めの位置 (x, y)（無ければ None）。"""
    count, first = 0, None
    width = a.size[0]
    for i, (x, y) in enumerate(zip(a.get_flattened_data(), b.get_flattened_data())):
        if any((u - v if u >= v else v - u) > limit for u, v in zip(x, y)):
            count += 1
            if first is None:
                first = (i % width, i // width)
    return count, first


def annotate(fa, fb, text):
    """GitHub Actions の中でだけ、組ごとに `::error` の注記（ログは認証が無いと読めない。P-10 の段1設計 決め46）。"""
    if os.environ.get("GITHUB_ACTIONS") == "true":
        title = f"PIXEL DIFF {Path(fa).name} vs {Path(fb).name}"
        print(f"::error title={escape(title, prop=True)}::{escape(fit(text))}")


def main(argv=None):
    utf8_stdout()
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--max", type=int, default=1)
    ap.add_argument("--over", type=int, default=None)
    ap.add_argument("--share", type=float, default=0.0)
    ap.add_argument("files", nargs="+")
    args = ap.parse_args(argv)
    from PIL import Image

    imgs = [(f, Image.open(f).convert("RGB")) for f in args.files]
    worst, bad = 0, False
    for i in range(len(imgs)):
        for j in range(i + 1, len(imgs)):
            (fa, a), (fb, b) = imgs[i], imgs[j]
            d = max_diff(a, b)
            if d is None:
                text = f"{fa} vs {fb}: size differs {a.size} vs {b.size}"
                print(text)
                annotate(fa, fb, text)
                return 1
            print(f"{fa} vs {fb}: max diff {d}")
            worst = max(worst, d)
            over_max = d > args.max
            if args.over is not None:
                count, first = over_limit(a, b, args.over)
                share = count / (a.size[0] * a.size[1])
                print(f"{fa} vs {fb}: {count} pixels over {args.over} ({share:.4%}, limit {args.share:.4%})")
                if over_max or share > args.share:
                    bad = True
                    annotate(fa, fb, f"{fa} vs {fb}: max diff {d} (limit {args.max}), {count} pixels over {args.over} ({share:.4%}, limit {args.share:.4%}), first at {first}")
            elif over_max:
                bad = True
                count, first = over_limit(a, b, args.max)
                annotate(fa, fb, f"{fa} vs {fb}: max diff {d}, {count} pixels over {args.max}, first at {first}")
    print(f"max diff over all pairs: {worst} (limit {args.max})")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
