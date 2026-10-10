#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""README の配布の区画（<!-- dist:<ja|zh|en>:begin --> … end）をリリースごとに書き換える（第9章 5・3.2、第8章 3.6）。

使い方：
  tools/readme_dist.py --version 2026.11.1 --sums dist/SHA256SUMS \
      --github-base https://github.com/nrsd-ishikawasou/c2pa4cosplayer/releases/download/v2026.11.1 \
      [--mirror-base https://<bucket>.oss-cn-hongkong.aliyuncs.com/release/2026.11.1] \
      [--verify-sums site/verify-sha256.txt | --verify-sha256 <hex>] [--readme README.md]
SHA256SUMS の各行は `<hex>  <配布物の名前>`。配布物の OS は名前で決める（.exe=Windows、.dmg=macOS、.AppImage=Linux）。
「確かめる」頁のハッシュは `refbuild build` が書く `site/verify-sha256.txt`（`<hex>  <言語>/verify.html`）から言語ごとに取る（第8章 3.3）。
印の外は触らない。
"""
import argparse
import re
import sys
from pathlib import Path

OS_OF = [(".exe", "windows"), (".dmg", "macos"), (".AppImage", "linux")]
LABEL = {
    "ja": {"windows": "Windows", "macos": "macOS", "linux": "Linux（AppImage）", "flathub": "Linux（Flathub）",
           "head": "版 {v}。各リンクの横は SHA-256。", "mirror": "中国本土向けの直接のリンク（NRSD の香港のミラー。同じ SHA-256）：",
           "verify": "「確かめる」頁の SHA-256：`{h}`", "flathub_text": "`flatpak install flathub jp.nrsd.c2pa4cosplayer`"},
    "zh": {"windows": "Windows", "macos": "macOS", "linux": "Linux（AppImage）", "flathub": "Linux（Flathub）",
           "head": "版本 {v}。链接旁为 SHA-256。", "mirror": "面向中国大陆的直链（NRSD 香港镜像，SHA-256 相同）：",
           "verify": "「验证」页的 SHA-256：`{h}`", "flathub_text": "`flatpak install flathub jp.nrsd.c2pa4cosplayer`"},
    "en": {"windows": "Windows", "macos": "macOS", "linux": "Linux (AppImage)", "flathub": "Linux (Flathub)",
           "head": "Version {v}. SHA-256 next to each link.", "mirror": "Direct links for mainland China (NRSD's Hong Kong mirror, same SHA-256):",
           "verify": "SHA-256 of the \"Verify\" page: `{h}`", "flathub_text": "`flatpak install flathub jp.nrsd.c2pa4cosplayer`"},
}


def read_sums(path):
    rows = []
    for line in Path(path).read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if not line:
            continue
        m = re.match(r"^([0-9a-f]{64})\s+\*?(.+)$", line)
        if not m:
            raise SystemExit(f"SHA256SUMS の行が読めない: {line}")
        rows.append((m.group(1), m.group(2).strip()))
    return rows


def os_of(name):
    for suf, os_ in OS_OF:
        if name.endswith(suf):
            return os_
    return None


def block(lang, version, rows, github_base, mirror_base, verify_sha):
    t = LABEL[lang]
    lines = [t["head"].format(v=version), ""]
    for sha, name in rows:
        os_ = os_of(name)
        if not os_:
            continue
        lines.append(f"- {t[os_]}: [{name}]({github_base.rstrip('/')}/{name}) `{sha}`")
    lines.append(f"- {t['flathub']}: {t['flathub_text']}")
    if lang == "zh" and mirror_base:
        lines += ["", t["mirror"]]
        for sha, name in rows:
            if os_of(name):
                lines.append(f"- [{name}]({mirror_base.rstrip('/')}/{name}) `{sha}`")
    h = verify_sha.get(lang) if isinstance(verify_sha, dict) else verify_sha
    if h:
        lines += ["", t["verify"].format(h=h)]
    return "\n".join(lines) + "\n"


def read_verify_sums(path):
    """`site/verify-sha256.txt` → {言語: hex}。"""
    out = {}
    for line in Path(path).read_text(encoding="utf-8").splitlines():
        m = re.match(r"^([0-9a-f]{64})\s+([a-z]{2})/verify\.html$", line.strip())
        if m:
            out[m.group(2)] = m.group(1)
    if set(out) != {"ja", "zh", "en"}:
        raise SystemExit(f"{path}: ja・zh・en の3行が要る")
    return out


def rewrite(text, version, rows, github_base, mirror_base=None, verify_sha=None):
    out = text
    for lang in ("ja", "zh", "en"):
        begin = f"<!-- dist:{lang}:begin -->"
        end = f"<!-- dist:{lang}:end -->"
        i = out.find(begin)
        j = out.find(end)
        if i < 0 or j < 0 or j < i:
            raise SystemExit(f"README に {lang} の区画が無い")
        body = block(lang, version, rows, github_base, mirror_base, verify_sha)
        out = out[: i + len(begin)] + "\n" + body + out[j:]
    return out


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--version", required=True)
    p.add_argument("--sums", required=True)
    p.add_argument("--github-base", required=True)
    p.add_argument("--mirror-base")
    p.add_argument("--verify-sha256")
    p.add_argument("--verify-sums")
    p.add_argument("--readme", default="README.md")
    a = p.parse_args(argv)
    rows = read_sums(a.sums)
    verify = read_verify_sums(a.verify_sums) if a.verify_sums else a.verify_sha256
    path = Path(a.readme)
    path.write_text(rewrite(path.read_text(encoding="utf-8"), a.version, rows, a.github_base, a.mirror_base, verify), encoding="utf-8")
    print(f"{a.readme}: 3 blocks rewritten for {a.version} ({len(rows)} files)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
