#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""署名の形を資格の有無から決める（第9章 DD-9-1・3.1：コード署名は資格がある時だけ。P-10 の段1設計 決め109）。

release・preview の組み立ての job の「署名の形」の段が、environment `release` の秘密を段の env に置いて呼ぶ（秘密は
if に書けない）。秘密は手順書 01 の並び。

  tools/signing_mode.py windows|macos

形（Windows は signed・unsigned、macOS は developer-id・self-signed・adhoc）を `$GITHUB_OUTPUT` に `mode=<形>`、
`$GITHUB_ENV` に `C2PA4COSPLAYER_SIGNING_<OS>=<形>`（配布物の試験 T-L5-05 が読む）で書き、回の要約に注記を出す。
組の一部だけが在る時は ::error を出して 1 を返す（設定の誤りを黙って署名なしにしない）。秘密の値は出さない。
"""
import os
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from known_red import utf8_stdout  # noqa: E402

# OS ごとの組（先に見る組が勝つ）。どの組も全部が空なら FALLBACK
GROUPS = {
    "windows": [
        ("signed", ("AZURE_CLIENT_ID", "AZURE_TENANT_ID", "AZURE_SUBSCRIPTION_ID", "NRSD_ARTIFACT_SIGNING_ACCOUNT", "NRSD_CERTIFICATE_PROFILE")),
    ],
    "macos": [
        ("developer-id", ("APPLE_CERTIFICATE_P12", "APPLE_CERTIFICATE_PASSWORD", "APPLE_SIGNING_IDENTITY", "APPLE_TEAM_ID", "APPLE_API_KEY_BASE64", "APPLE_API_KEY", "APPLE_API_ISSUER")),
        ("self-signed", ("NRSD_MACOS_SELF_SIGNED_P12", "NRSD_MACOS_SELF_SIGNED_PASSWORD", "NRSD_MACOS_SELF_SIGNED_IDENTITY")),
    ],
}
FALLBACK = {"windows": "unsigned", "macos": "adhoc"}


def decide(os_name, env):
    """→ (形, None) か (None, 誤りの文)。空の値は無いのと同じ（GitHub は置いていない秘密を空の字にする）。"""
    for mode, names in GROUPS[os_name]:
        have = [n for n in names if env.get(n)]
        if len(have) == len(names):
            return mode, None
        if have:
            missing = [n for n in names if n not in have]
            return None, f"{os_name} の {mode} の資格の一部だけが在る（在る：{'・'.join(have)}。無い：{'・'.join(missing)}）"
    return FALLBACK[os_name], None


def append(path, line):
    if path:
        with open(path, "a", encoding="utf-8") as f:
            f.write(line + "\n")


def main(argv):
    # Windows の runner の Python はパイプへ ANSI の符号で書く（P-10 の段1設計 決め117）
    utf8_stdout()
    if len(argv) != 2 or argv[1] not in GROUPS:
        print(f"使い方：tools/signing_mode.py {'|'.join(GROUPS)}", file=sys.stderr)
        return 2
    os_name = argv[1]
    mode, err = decide(os_name, os.environ)
    if err:
        print(f"::error title=署名::{err}")
        return 1
    append(os.environ.get("GITHUB_OUTPUT"), f"mode={mode}")
    append(os.environ.get("GITHUB_ENV"), f"C2PA4COSPLAYER_SIGNING_{os_name.upper()}={mode}")
    print(f"::notice title=署名::{os_name} は {mode}（第9章 3.1）")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
