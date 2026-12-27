#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""試行の作業の束（試験の設計書 04 の D-6）を作る（P-12 の段1設計 決め30）。

<置き場>/photos/ に tools/trial_photos.txt の写真50枚（The Met の Open Access。CC0）をハッシュを照らして置き、
<置き場>/repost-example.wacz に転載の例（拡張「証拠を残す」と同じ形の記録。tools/trial_repost.mjs）を作り、
<置き場>/README.txt に課題と写真の出どころを書く。記録の日時は作った時なので、束は試行の直前に作る（手順書 10）。
自動配置の当たりの率（T-U-05）は第4章 7.2 のとおりコスプレ写真で測るので、NRSD が置く写る人の同意のある写真のフォルダーを
`--cosplay` で受けて <置き場>/photos-cosplay/ に写す（無ければ止める。P-12 の段1設計 決め30 の改め）。
要る物：Node（拡張の源で記録を作る）と Pillow（画面の画像を作る）。ハッシュが合わなければ名を出して終了コード1。
使い方：python3 tools/trial_kit.py <置き場> --cosplay <コスプレ写真のフォルダー>
"""
import argparse
import shutil
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from fetch_c2pa_testfiles import fetch_bytes, sha256  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
LIST = ROOT / "tools" / "trial_photos.txt"
OBJECT_PAGE = "https://www.metmuseum.org/art/collection/search/"
README = """試行の作業の束 / Trial kit

入れ方は、公開リポジトリの README の「3. 入れ方」にあります（署名の無い版で出る警告の進め方）。 / How to install: section 3 of the README in the public repository (how to get past the warning for an unsigned build).

中身 / Contents
- photos/：写真50枚 / 50 photos
- photos-cosplay/：コスプレ写真（写る人の同意を得た物。ほかに渡さない） / cosplay photos (used with the consent of the people in them; do not pass on)
- repost-example.wacz：転載の例の記録 / a record of an example repost

課題 / Tasks
1. アプリを起動し、告知の掲示まで進めてください。 / Start the app and go as far as posting your notice.
2. photos フォルダーの写真をまとめて書き出してください。 / Export the photos in the photos folder at once.
3. repost-example.wacz を転載として登録してください。 / Register repost-example.wacz as a repost.
4. photos-cosplay フォルダーの写真もまとめて書き出してください。 / Also export the photos in the photos-cosplay folder at once.

写真の出どころ / Photo sources
The Metropolitan Museum of Art, Open Access (CC0)。各写真の作品の頁 / object page of each photo:
"""


def entries(text):
    """一覧の行を (SHA-256, 物の番号, URL) の並びに。形の外れは ValueError。"""
    out = []
    for n, line in enumerate(text.splitlines(), 1):
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        parts = line.split("  ")
        if len(parts) != 3:
            raise ValueError(f"{n}行：<SHA-256>  <物の番号>  <URL> の形でない")
        digest, oid, url = parts
        if len(digest) != 64 or any(c not in "0123456789abcdef" for c in digest):
            raise ValueError(f"{n}行：SHA-256 が64桁の16進でない")
        if not oid.isdigit():
            raise ValueError(f"{n}行：物の番号が数でない")
        if not url.startswith("https://images.metmuseum.org/"):
            raise ValueError(f"{n}行：The Met の画像の URL でない")
        out.append((digest, oid, url))
    return out


def place_photos(dest, items, fetch=fetch_bytes):
    """写真を dest/photos に置く。戻りは合わなかった物の番号の並び。"""
    photos = dest / "photos"
    photos.mkdir(parents=True, exist_ok=True)
    bad = []
    for digest, oid, url in items:
        target = photos / f"met-{oid}.jpg"
        if target.is_file() and sha256(target.read_bytes()) == digest:
            continue
        data = fetch(url)
        if sha256(data) != digest:
            bad.append(oid)
            continue
        target.write_bytes(data)
    return bad


def screenshot_png(photo, out):
    """転載の頁の画面の画像（白の地に頁の名と写真）。"""
    from PIL import Image, ImageDraw

    with Image.open(photo) as im:
        im = im.convert("RGB")
        canvas = Image.new("RGB", (im.width + 80, im.height + 160), "white")
        ImageDraw.Draw(canvas).text((40, 40), "repost.example", fill="black")
        canvas.paste(im, (40, 120))
        canvas.save(out, format="PNG")


def readme(items):
    return README + "".join(f"- {OBJECT_PAGE}{oid}\n" for _, oid, _ in items)


IMAGE_EXTS = {".jpg", ".jpeg", ".png", ".tif", ".tiff", ".webp"}


def place_cosplay(dest, src):
    """NRSD のコスプレ写真（画像だけ）を dest/photos-cosplay に写す。戻りは写した数。"""
    out = dest / "photos-cosplay"
    out.mkdir(parents=True, exist_ok=True)
    n = 0
    for p in sorted(Path(src).iterdir()) if Path(src).is_dir() else []:
        if p.is_file() and p.suffix.lower() in IMAGE_EXTS:
            shutil.copy2(p, out / p.name)
            n += 1
    return n


def main(argv=None):
    ap = argparse.ArgumentParser(description="試行の作業の束（試験の設計書 04 の D-6）を作る")
    ap.add_argument("dest", help="束の置き場")
    ap.add_argument("--cosplay", required=True, help="NRSD のコスプレ写真のフォルダー（T-U-05。写る人の同意のある物）")
    args = ap.parse_args(argv)
    dest = Path(args.dest)
    if place_cosplay(dest, args.cosplay) == 0:
        print(f"コスプレ写真が無い：{args.cosplay}（手順書 10 の NRSD が置く物）", file=sys.stderr)
        return 1
    items = entries(LIST.read_text(encoding="utf-8"))
    bad = place_photos(dest, items)
    for oid in bad:
        print(f"SHA-256 が一覧と合わない：{oid}", file=sys.stderr)
    if bad:
        return 1
    photo = dest / "photos" / f"met-{items[0][1]}.jpg"
    png = dest / "repost-example-page.png"
    screenshot_png(photo, png)
    subprocess.run(
        ["node", str(ROOT / "tools" / "trial_repost.mjs"), str(photo), str(png), str(dest / "repost-example.wacz")],
        check=True,
        stdout=subprocess.DEVNULL,
    )
    png.unlink()
    (dest / "README.txt").write_text(readme(items), encoding="utf-8")
    return 0


if __name__ == "__main__":
    sys.exit(main())
