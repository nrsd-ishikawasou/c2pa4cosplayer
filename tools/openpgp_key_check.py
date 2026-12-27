#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""指摘の暗号化の OpenPGP の鍵と security.txt の電子署名を見る（第8章 3.3、RFC 9116 の 2.3・2.5.4。P-12 の段1設計 決め35・36）。

  python3 tools/openpgp_key_check.py [--key site/.well-known/openpgp-key.txt] [--security site/src/security.yaml]
                                     [--security-txt site/.well-known/security.txt]

鍵：security.txt の `Encryption:` が指すファイルが ASCII armor の公開鍵だけで（秘密鍵を置いていない）、取り消し・期限
切れでない主鍵のうち1つが、取り消し・期限切れでない暗号化の鍵（副鍵、または用途 e の主鍵）を持ち、その2つの期限が無いか
security.txt の `Expires`（security.yaml の `expires`）より後である事。電子署名：security.txt が平文の署名の形で、鍵の
ファイルの鍵で gpg の確かめが通り（GOODSIG と VALIDSIG）、署名した鍵の主鍵が上の使える主鍵の1つである事（鍵の確かめが
通った時だけ見る）。両方が通れば 0、ほかは `::error` の注記を出して 1。gpg は一時の homedir で動かし（利用者の鍵束に
触らない）、終われば agent を止める。欄と状態の行の読み方は GnuPG の doc/DETAILS（`--with-colons`・`--status-fd`）。
"""

import argparse
import datetime as dt
import re
import shutil
import subprocess
import sys
import tempfile
from contextlib import contextmanager
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from known_red import utf8_stdout  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
PUBLIC ="-----BEGIN PGP PUBLIC KEY BLOCK-----"
SIGNED = "-----BEGIN PGP SIGNED MESSAGE-----"
# DETAILS の Field 2（有効さ）のうち使えない物
UNUSABLE = {"i": "無効", "d": "使わない印が付いている", "r": "取り消されている", "e": "期限が切れている", "n": "有効でない"}
# DETAILS の状態の行のうち、署名が使えない物（どれも GOODSIG と同時には出ない）
BAD_STATUS = ("BADSIG", "EXPSIG", "EXPKEYSIG", "REVKEYSIG", "ERRSIG")


def read_expires(path):
    """security.yaml の行頭の `expires:` の値（RFC 3339）。PyYAML に依らない。"""
    m = re.search(r"^expires:\s*['\"]?([^'\"\s]+)", Path(path).read_text(encoding="utf-8"), re.M)
    if not m:
        raise ValueError(f"{path} に expires が無い")
    return dt.datetime.fromisoformat(m.group(1).replace("Z", "+00:00"))


def colon_time(field):
    """DETAILS の Field 6・7：紀元からの秒、または ISO 8601 の基本の形（T を含む）。空は期限なし。"""
    if not field:
        return None
    if "T" in field:
        return dt.datetime.strptime(field, "%Y%m%dT%H%M%S").replace(tzinfo=dt.timezone.utc)
    return dt.datetime.fromtimestamp(int(field), dt.timezone.utc)


def day(t):
    return "無し" if t is None else t.strftime("%Y-%m-%d")


@contextmanager
def gpg_home():
    """一時の homedir。終われば agent ほかを止めて消す。"""
    home = tempfile.mkdtemp(prefix="openpgp-key-check-")
    try:
        yield home
    finally:
        try:
            subprocess.run(["gpgconf", "--homedir", home, "--kill", "all"], capture_output=True)
        except FileNotFoundError:
            pass
        shutil.rmtree(home, ignore_errors=True)


def gpg(home, *args):
    """(終了コード, 出力, 誤りの出力)。gpg が無ければ終了コードは None。"""
    try:
        r = subprocess.run(["gpg", "--homedir", home, "--batch", "--no-tty", *args], capture_output=True)
    except FileNotFoundError:
        return None, "", ""
    return r.returncode, r.stdout.decode("utf-8", "replace"), r.stderr.decode("utf-8", "replace")


def show_keys(key):
    with gpg_home() as home:
        return gpg(home, "--with-colons", "--show-keys", str(key))


def unquote(s):
    """DETAILS の Field 10 は C の文字列の形で逃がす（`\\x3a` 等）。"""
    return re.sub(r"\\x([0-9a-fA-F]{2})", lambda m: chr(int(m.group(1), 16)), s)


def parse(out):
    """(主鍵の並び, 秘密鍵の行（sec・ssb）の数)。主鍵は副鍵・指紋・利用者の名を持つ。"""
    keys, secret, cur, last = [], 0, None, None
    for line in out.splitlines():
        f = line.split(":")
        f += [""] * (12 - len(f))
        kind = f[0]
        if kind in ("sec", "ssb"):
            secret += 1
        if kind in ("pub", "sec"):
            cur = {"validity": f[1], "expires": colon_time(f[6]), "caps": f[11], "fpr": "", "uids": [], "subs": []}
            keys.append(cur)
            last = cur
        elif kind in ("sub", "ssb") and cur is not None:
            last = {"validity": f[1], "expires": colon_time(f[6]), "caps": f[11], "fpr": ""}
            cur["subs"].append(last)
        elif kind == "fpr" and last is not None and not last["fpr"]:
            last["fpr"] = f[9]
        elif kind == "uid" and cur is not None:
            cur["uids"].append(unquote(f[9]))
    return keys, secret


def why_not(k, until):
    """鍵を使えない訳。使えれば None。期限は until より後でなければ使えない。"""
    v = k["validity"][:1]
    if v in UNUSABLE:
        return UNUSABLE[v]
    if k["expires"] is not None and k["expires"] <= until:
        return f"期限 {day(k['expires'])} が security.txt の Expires {day(until)} より後でない"
    return None


def check(key, until):
    """(誤りの並び, 印字の行, 使える主鍵の指紋の並び)。"""
    key = Path(key)
    if not key.is_file():
        return [f"{key} が無い"], [], []
    text = key.read_bytes().decode("utf-8", "replace")
    if "PRIVATE KEY BLOCK" in text:
        return [f"{key} に秘密鍵の区切り（PRIVATE KEY BLOCK）がある。公開鍵だけを `gpg --armor --export <指紋>` で書き出す"], [], []
    if PUBLIC not in text:
        return [f"{key} が ASCII armor の公開鍵（{PUBLIC}）でない。`gpg --armor --export <指紋>` で書き出す"], [], []
    code, out, err = show_keys(key)
    if code is None:
        return ["gpg が無い（GnuPG を入れる）"], [], []
    if code != 0:
        return [f"gpg が {key} を読めない：{' '.join(err.split())}"], [], []
    keys, secret = parse(out)
    if secret:
        return [f"{key} に秘密鍵（sec・ssb の行）がある"], [], []
    if not keys:
        return [f"{key} に鍵が無い"], [], []
    good, fprs, reasons = [], [], []
    for k in keys:
        name = "・".join(k["uids"]) or "名なし"
        r = why_not(k, until)
        if r:
            reasons.append(f"{k['fpr']}（{name}）の主鍵が{r}")
            continue
        # 主鍵の12の欄の大文字は鍵の全体の用途なので、小文字の e（その鍵の用途）だけを見る
        encs = [s for s in [k] + k["subs"] if "e" in s["caps"] and why_not(s, until) is None]
        if not encs:
            subs = [f"{s['fpr']} は{why_not(s, until)}" for s in k["subs"] if "e" in s["caps"]]
            reasons.append(f"{k['fpr']}（{name}）に使える暗号化の鍵が無い" + (f"（{'、'.join(subs)}）" if subs else ""))
            continue
        e = encs[0]
        good.append(f"{k['fpr']}（{name}）：主鍵の期限 {day(k['expires'])}、暗号化の鍵 {e['fpr']} の期限 {day(e['expires'])}")
        fprs.append(k["fpr"])
    if not good:
        return [f"{key} に使える鍵が無い：" + "／".join(reasons)], [], []
    return [], good + [f"使わない鍵：{r}" for r in reasons], fprs


def check_signature(key, txt, fprs):
    """(誤りの並び, 印字の行)。security.txt の平文の署名を、鍵のファイルを取り込んだ一時の homedir で確かめる。"""
    txt = Path(txt)
    if not txt.is_file():
        return [f"{txt} が無い"], []
    if not txt.read_bytes().decode("utf-8", "replace").startswith(SIGNED):
        return [f"{txt} に OpenPGP の電子署名が無い（手順書 07 の署名の並び）"], []
    with gpg_home() as home:
        code, _, err = gpg(home, "--import", str(key))
        if code is None:
            return ["gpg が無い（GnuPG を入れる）"], []
        if code != 0:
            return [f"gpg が {key} を取り込めない：{' '.join(err.split())}"], []
        _, out, err = gpg(home, "--status-fd", "1", "--verify", str(txt))
    status = [l[len("[GNUPG:] "):].split() for l in out.splitlines() if l.startswith("[GNUPG:] ")]
    status = [s for s in status if s]
    bad = sorted({s[0] for s in status if s[0] in BAD_STATUS})
    if bad:
        return [f"{txt} の電子署名を確かめられない（{'・'.join(bad)}）"], []
    valid = [s for s in status if s[0] == "VALIDSIG"]
    if not valid or not any(s[0] == "GOODSIG" for s in status):
        return [f"{txt} の電子署名を確かめられない：{' '.join(err.split())}"], []
    primary = valid[0][-1]
    if primary not in fprs:
        return [f"{txt} に電子署名した鍵 {primary} は使える鍵でない（手順書 07 の署名の並びで付け直す）"], []
    return [], [f"{txt} の電子署名：{primary} の鍵で正しい"]


def main(argv=None):
    utf8_stdout()
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--key",default=str(ROOT / "site" / ".well-known" / "openpgp-key.txt"))
    ap.add_argument("--security", default=str(ROOT / "site" / "src" / "security.yaml"))
    ap.add_argument("--security-txt", default=str(ROOT / "site" / ".well-known" / "security.txt"))
    a = ap.parse_args(argv)
    try:
        until = read_expires(a.security)
    except (OSError, ValueError) as e:
        print(f"::error title=OpenPGP の鍵::security.txt の Expires を読めない（{e}）")
        return 1
    errs, lines, fprs = check(a.key, until)
    if not errs:
        errs, more = check_signature(a.key, a.security_txt, fprs)
        lines += more
    for e in errs:
        print(f"::error title=OpenPGP の鍵::{e}")
    for line in lines:
        print(line)
    return 1 if errs else 0


if __name__ == "__main__":
    sys.exit(main())
