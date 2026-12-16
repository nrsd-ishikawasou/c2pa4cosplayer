#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""COLRv1 の絵文字の描画を Skia と見比べる（第4章 6.3、core-render の段1設計 決め27）。
  python3 tools/colr_compare.py <ttf> <書き出し>
書き出しは core-render の試験 colrv1_every_emoji_glyph_draws が NRSD_COLR_OUT に書く物：字ごとに「字の番号（u32 LE）＋64×64 の
straight の RGBA」。字ごとに、Google Fonts の COLRv1 の参照の描き手 blackrenderer の Skia（Chrome の描画の部品）の描き口で、
同じ変換（字の原点 (8, 48)、48/upem で y を反す）で描き、灰色（128）の地に重ねて比べる。差の平均が MEAN_MAX を超えるか、3×3 で
ならした差の最大が BLUR_MAX を超える字があれば、悪い順に注記に出して 1 を返す（ならすと縁の1画素の違いは小さくなり、3×3 以上の
違う色の染みは残る）。要る物：numpy・skia-python・blackrenderer・fontTools（CI の test の job で版を固定して入れる）。
"""
import struct
import sys
from pathlib import Path

# 同じフォルダーの known_red.py（試験は importlib でこのファイルだけを読むので、探す道に足してから読む）
sys.path.insert(0, str(Path(__file__).resolve().parent))
from known_red import escape, fit, utf8_stdout  # noqa: E402

SIZE = 64
ORIGIN = (8.0, 48.0)
PX = 48.0
# 2026-12-17 の測り（4,012字）：平均の最大 2.82、ならした最大の最大 50.1（旗の細い線）。灰の地に 3×3 の黒の染みは 128
MEAN_MAX = 4.0
BLUR_MAX = 80.0


def over(a):
    """straight の RGBA を灰色（128）の地に重ねた RGB。"""
    al = a[..., 3:4] / 255.0
    return a[..., :3] * al + 128.0 * (1.0 - al)


def box3(x):
    """3×3 の平均（端は端の値を伸ばす）。"""
    import numpy as np

    h, w = x.shape[:2]
    p = np.pad(x, ((1, 1), (1, 1), (0, 0)), mode="edge")
    return sum(p[i:i + h, j:j + w] for i in range(3) for j in range(3)) / 9.0


def metrics(ours, ref):
    """2つの straight の RGBA（高さ×幅×4、0〜255）の差：灰の地に重ねた差の平均と、3×3 でならした差の最大。"""
    import numpy as np

    a, b = over(np.asarray(ours, dtype=np.float64)), over(np.asarray(ref, dtype=np.float64))
    return {"mean": float(np.abs(a - b).mean()), "blur_max": float(np.abs(box3(a) - box3(b)).max())}


def main(argv):
    utf8_stdout()
    if len(argv) != 2:
        print("使い方：tools/colr_compare.py <ttf> <書き出し>", file=sys.stderr)
        return 2
    ttf, dump = argv
    if not Path(dump).is_file():
        print(f"::error title=colr-compare::{escape(f'書き出しが無い（core-render の試験が落ちたか、NRSD_COLR_OUT が無い）：{dump}')}")
        return 1
    try:
        return compare(ttf, dump)
    except Exception as e:  # noqa: BLE001  部品の読み込み・字の描きの落ちも訳を注記に（CI の記録は認証が無いと読めない）
        print(f"::error title=colr-compare::{escape(fit(f'{type(e).__name__}: {e}'))}")
        return 1


def compare(ttf, dump):
    """Skia（blackrenderer）で描いた字と見比べる。違う字があれば注記を出して 1。"""
    import numpy as np
    import skia
    from blackrenderer.backends.skia import SkiaCanvas
    from blackrenderer.font import BlackRendererFont
    from fontTools.ttLib import TTFont

    tt = TTFont(ttf, lazy=True)
    br = BlackRendererFont(ttf)
    scale = PX / br.unitsPerEm
    data = Path(dump).read_bytes()
    rec = 4 + SIZE * SIZE * 4
    if not data or len(data) % rec:
        print(f"::error title=colr-compare::{escape(f'書き出しの長さが字の記録の倍数でない：{len(data)}')}")
        return 1
    rows = []
    for i in range(len(data) // rec):
        gid = struct.unpack_from("<I", data, i * rec)[0]
        ours = np.frombuffer(data, dtype=np.uint8, count=SIZE * SIZE * 4, offset=i * rec + 4).reshape(SIZE, SIZE, 4)
        name = tt.getGlyphName(gid)
        surface = skia.Surface(SIZE, SIZE)
        canvas = surface.getCanvas()
        canvas.clear(skia.ColorTRANSPARENT)
        canvas.translate(*ORIGIN)
        canvas.scale(scale, -scale)
        br.drawGlyph(name, SkiaCanvas(canvas))
        ref = surface.makeImageSnapshot().toarray(colorType=skia.kRGBA_8888_ColorType, alphaType=skia.kUnpremul_AlphaType)
        m = metrics(ours, ref)
        rows.append((m["mean"], m["blur_max"], gid, name))
    means = sorted(r[0] for r in rows)
    blurs = sorted(r[1] for r in rows)
    print(f"colr compare: {len(rows)} glyphs; mean diff median {means[len(means) // 2]:.2f} max {means[-1]:.2f} "
          f"(limit {MEAN_MAX}); 3x3 blurred max diff median {blurs[len(blurs) // 2]:.1f} max {blurs[-1]:.1f} (limit {BLUR_MAX})")
    bad = sorted((r for r in rows if r[0] > MEAN_MAX or r[1] > BLUR_MAX), key=lambda r: (r[1], r[0]), reverse=True)
    if bad:
        lines = [f"gid {g} {n}: mean {m:.2f}, blurred max {b:.1f}" for m, b, g, n in bad[:40]]
        msg = fit(f"{len(bad)} glyphs differ from Skia (limits: mean {MEAN_MAX}, blurred max {BLUR_MAX})\n" + "\n".join(lines))
        print(f"::error title=colr-compare::{escape(msg)}")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
