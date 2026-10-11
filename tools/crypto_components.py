#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""第9章 6.3 の①：新しく加えた部品に、標準でない暗号を実装する物が無いことを確かめる。

Cargo.lock と package-lock.json の部品の名前から暗号に関わる物（名前の語で選ぶ）を列挙し、
tools/crypto_allowlist.txt（公開の標準の暗号の部品。1行1つ。`#` は注記）に無い物を報告する。
使い方：tools/crypto_components.py [--cargo-lock dev/src/Cargo.lock] [--npm-lock ui/package-lock.json] [--allowlist tools/crypto_allowlist.txt]
戻り：報告が空なら 0、あれば 1。
"""
import argparse
import json
import re
import sys
from pathlib import Path

WORDS = ("crypto", "cipher", "aes", "chacha", "poly1305", "rsa", "ecdsa", "ed25519", "x25519", "curve25519",
         "p256", "p384", "secp", "argon", "scrypt", "pbkdf", "hkdf", "hmac", "sha1", "sha2", "sha3", "blake",
         "md5", "tls", "rustls", "ring", "aws-lc", "openssl", "pkcs", "cms", "x509", "age", "spake", "signature",
         "digest", "elliptic", "ecdh", "dsa", "cbc", "gcm", "ctr", "xts", "des", "rc4", "sm2", "sm3", "sm4", "zuc")


def cargo_names(path):
    names = set()
    for m in re.finditer(r'^name = "([^"]+)"\s*$', Path(path).read_text(encoding="utf-8"), re.M):
        names.add(m.group(1))
    return names


def npm_names(path):
    d = json.loads(Path(path).read_text(encoding="utf-8"))
    names = set()
    for k in d.get("packages", {}):
        if not k:
            continue
        names.add(k.split("node_modules/")[-1])
    return names


def crypto_like(name):
    n = name.lower()
    # `age` は語全体で見る（image 等を拾わない）
    parts = re.split(r"[-_/@.]", n)
    for w in WORDS:
        # 短い語は語全体で見る（image の age、universal の rsa 等を拾わない。2026-10-12 に rsa を足した）
        if w in ("age", "des", "ring", "cms", "dsa", "ctr", "cbc", "gcm", "xts", "rc4", "sm2", "sm3", "sm4", "zuc", "sha1", "md5", "ecdh", "rsa"):
            if w in parts:
                return True
        elif w in n:
            return True
    return False


def load_allow(path):
    out = set()
    for line in Path(path).read_text(encoding="utf-8").splitlines():
        line = line.split("#", 1)[0].strip()
        if line:
            out.add(line)
    return out


def report(names, allow):
    found = sorted(n for n in names if crypto_like(n))
    unknown = [n for n in found if n not in allow]
    return found, unknown


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    root = Path(__file__).resolve().parent.parent
    p.add_argument("--cargo-lock", default=str(root / "dev/src/Cargo.lock"))
    p.add_argument("--npm-lock", default=str(root / "ui/package-lock.json"))
    p.add_argument("--allowlist", default=str(root / "tools/crypto_allowlist.txt"))
    a = p.parse_args(argv)
    names = cargo_names(a.cargo_lock) | npm_names(a.npm_lock)
    found, unknown = report(names, load_allow(a.allowlist))
    print(f"暗号に関わる部品 {len(found)} 件（一覧に無い物 {len(unknown)} 件）")
    for n in found:
        print(("  NEW  " if n in unknown else "  ok   ") + n)
    if unknown:
        print("一覧に無い部品がある。標準でない暗号を実装していないか部品の説明で確かめ、tools/crypto_allowlist.txt に加える（第9章 6.3）。")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
