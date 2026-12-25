#!/bin/bash
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0

# macOS の自己署名の証明書を作る（任意・無料。第9章 3.1：同じ証明書で署名した版どうしは、更新の後に鍵束の確かめが出ない。
# P-12 の段1設計 決め38）。手順書 01 の段5 で運営者の PC が使い、CI の dist（macOS）も使い捨ての証明書をこれで作って署名を
# 確かめる（P-10 の段1設計 決め109）。
# 使い方：tools/macos_self_signed_cert.sh <置き場> <名>
#   置き場（新しい、または空のフォルダー）に cert.p12（秘密鍵と証明書。environment `release` の秘密 NRSD_MACOS_SELF_SIGNED_P12 に
#   base64 で置く）、password.txt（その合言葉。NRSD_MACOS_SELF_SIGNED_PASSWORD）、cert.pem（公開の証明書）を書く。<名> は
#   NRSD_MACOS_SELF_SIGNED_IDENTITY に置く codesign の身元の名（英数字・空白・「.」「_」「-」だけ）。
#   p12 は macOS の鍵束が読む形（3DES と SHA-1 の MAC）にする。openssl の引数は OpenSSL 1.0 からある物だけ（-addext を使わない）。
#   macOS の /bin/bash は 3.2。
set -euo pipefail
OUT="${1:-}"
NAME="${2:-}"
if [ -z "$OUT" ] || [ -z "$NAME" ]; then
  echo "使い方：tools/macos_self_signed_cert.sh <置き場> <名>" >&2
  exit 2
fi
if ! printf '%s' "$NAME" | grep -Eq '^[A-Za-z0-9 ._-]+$'; then
  echo "名は英数字・空白・「.」「_」「-」だけ：$NAME" >&2
  exit 2
fi
if [ -e "$OUT" ] && [ -n "$(ls -A "$OUT" 2>/dev/null || echo x)" ]; then
  echo "置き場が空でない（前の証明書を上書きしない）：$OUT" >&2
  exit 1
fi
umask 077
mkdir -p "$OUT"
cfg="$OUT/openssl.cnf"
trap 'rm -f "$cfg" "$OUT/key.pem"' EXIT
cat > "$cfg" <<EOF
[req]
distinguished_name = dn
prompt = no
[dn]
CN = $NAME
[cs]
basicConstraints = critical,CA:FALSE
keyUsage = critical,digitalSignature
extendedKeyUsage = critical,codeSigning
subjectKeyIdentifier = hash
EOF
openssl rand -hex 24 > "$OUT/password.txt"
openssl req -x509 -newkey rsa:2048 -nodes -keyout "$OUT/key.pem" -out "$OUT/cert.pem" -days 3650 -config "$cfg" -extensions cs
openssl pkcs12 -export -inkey "$OUT/key.pem" -in "$OUT/cert.pem" -name "$NAME" -out "$OUT/cert.p12" \
  -passout "file:$OUT/password.txt" -certpbe PBE-SHA1-3DES -keypbe PBE-SHA1-3DES -macalg sha1
fp="$(openssl x509 -in "$OUT/cert.pem" -noout -fingerprint -sha256)"
end="$(openssl x509 -in "$OUT/cert.pem" -noout -enddate)"
cat <<EOF
身元の名：$NAME
証明書の $fp
期限：${end#notAfter=}（期限の前に作り直す。作り直した版の更新の後に1度だけ鍵束の確かめが出る）
置く秘密（environment release。手順書 01）：
  NRSD_MACOS_SELF_SIGNED_P12      ＝ cert.p12 の base64（base64 < cert.p12 | tr -d '\\n'）
  NRSD_MACOS_SELF_SIGNED_PASSWORD ＝ password.txt の中身
  NRSD_MACOS_SELF_SIGNED_IDENTITY ＝ $NAME
cert.p12 と password.txt は運営者の PC の外に出さない。漏れたら作り直して3つを置き直す（第11章 8.3）。
EOF
