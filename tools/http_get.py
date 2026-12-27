# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0
"""道具が網から読む口（P-10 の段1設計 決め115。規則は決め111 (a)）。

  get(url, headers=None, user_agent="tool-fetch/1", tries=3, wait=10, timeout=60) -> bytes

網の一時の落ち（URLError、時間切れ、接続の誤り、TLS の誤り、読みの途中の切れ）と HTTP の一時の答え（429 は送りすぎ：RFC 6585、
5xx は相手の側の誤り：RFC 9110）は wait 秒を置いて tries 度まで試し、最後の誤りをそのまま投げる。ほかの HTTP の答え
（404 等）はすぐ投げる。呼ぶ側は試した後の誤りを `ERRORS` で受け、`reason(e)`（HTTP の番号か網の誤りの1行目。見出しの
値を含まない）を注記に書く。`urllib.request.urlopen` と `time.sleep` は呼ぶ時に引く（試験が module の属性を差し替える）。
届くかを測る道具（check_windows）は落ちを値として記録するので、この口を使わない。
"""
import http.client
import ssl
import time
import urllib.error
import urllib.request

# 網の誤りだけ（OSError の全部は入れない：呼ぶ側の手元のファイルの誤りを「網から読めない」と言わない）
ERRORS = (urllib.error.URLError, TimeoutError, ConnectionError, ssl.SSLError, http.client.HTTPException)


def temporary(e):
    """試し直す誤りか。HTTP の答えは 429 と 5xx だけ、ほかの `ERRORS` は網の一時の落ちとみなす。"""
    if isinstance(e, urllib.error.HTTPError):
        return e.code == 429 or 500 <= e.code <= 599
    return isinstance(e, ERRORS)


def get(url, headers=None, user_agent="tool-fetch/1", tries=3, wait=10, timeout=60):
    """url を読んでバイトを返す。User-Agent は道具ごとの一般の名（作り手・利用者の名を載せない）。"""
    req = urllib.request.Request(url, headers={"User-Agent": user_agent, **(headers or {})})
    for i in range(tries):
        try:
            with urllib.request.urlopen(req, timeout=timeout) as r:
                return r.read()
        except ERRORS as e:
            if not temporary(e) or i == tries - 1:
                raise
            if isinstance(e, urllib.error.HTTPError):
                e.close()
            time.sleep(wait)
    raise ValueError("tries must be 1 or more")


def reason(e):
    """注記に書く1行の訳。"""
    if isinstance(e, urllib.error.HTTPError):
        return f"HTTP {e.code}"
    text = str(e.reason) if isinstance(e, urllib.error.URLError) else f"{type(e).__name__}: {e}"
    lines = text.splitlines()
    return (lines[0] if lines else type(e).__name__)[:300]
