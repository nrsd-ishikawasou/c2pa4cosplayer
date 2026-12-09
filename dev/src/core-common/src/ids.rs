// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-004・B-005・B-008・B-011：識別子（第1章 8.2、8.6、第2章 2.4）。

use sha2::{Digest, Sha256};

use crate::error::{Category, Event};

fn inp(number: u16) -> Event {
    Event {
        category: Category::INP,
        number,
        args: Vec::new(),
    }
}

/// 識別番号（61ビット）。表示は 5-5-3 の13文字、CRC-4 を下位に。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WorkId(u64);

const BITS61_MASK: u64 = (1u64 << 61) - 1;

impl WorkId {
    /// OS の暗号用の乱数から61ビット（段1設計 3）。手元の作品データとの重なりの確かめは呼ぶ側。
    pub fn random() -> WorkId {
        let v = getrandom::u64().expect("OS の乱数");
        WorkId(v & BITS61_MASK)
    }
    pub fn from_bits(bits61: u64) -> WorkId {
        WorkId(bits61 & BITS61_MASK)
    }
    /// 文字の形の誤りは正常系（INP-001・INP-002）。
    pub fn parse(text: &str) -> Result<WorkId, Event> {
        let syms = base32::decode(text)?;
        if syms.len() != 13 {
            return Err(inp(1));
        }
        let mut n: u128 = 0;
        for s in syms {
            n = (n << 5) | s as u128;
        }
        let crc = (n & 0xF) as u8;
        let bits = ((n >> 4) as u64) & BITS61_MASK;
        if crc4::check61(bits) != crc {
            return Err(inp(2));
        }
        Ok(WorkId(bits))
    }
    /// 例：`P0KT0-G82CJ-B2M`。
    pub fn display(&self) -> String {
        let c = self.display_compact();
        format!("{}-{}-{}", &c[0..5], &c[5..10], &c[10..13])
    }
    /// 区切り無しの13文字（ファイル名用。第3章 7.1）。
    pub fn display_compact(&self) -> String {
        let n: u128 = ((self.0 as u128) << 4) | crc4::check61(self.0) as u128;
        (0..13)
            .rev()
            .map(|i| base32::ALPHABET[((n >> (i * 5)) & 31) as usize] as char)
            .collect()
    }
    pub fn to_bits(&self) -> u64 {
        self.0
    }
}

/// 告知コード（第2章 2.4）。`NRSD-` と Base32 の20文字、28文字。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct NoticeCode([u8; 13]); // 100ビット（末尾の4ビットは0）

impl NoticeCode {
    /// 個人のルートの公開鍵（SubjectPublicKeyInfo の DER）から。
    pub fn from_spki_der(der: &[u8]) -> NoticeCode {
        let h = Sha256::digest(der);
        let h: &[u8] = h.as_ref();
        let mut b = [0u8; 13];
        b.copy_from_slice(&h[..13]);
        b[12] &= 0xF0;
        NoticeCode(b)
    }
    pub fn parse(text: &str) -> Result<NoticeCode, Event> {
        let t = text.trim();
        let rest = t
            .get(..5)
            .filter(|p| p.eq_ignore_ascii_case("NRSD-"))
            .map(|_| &t[5..])
            .ok_or_else(|| inp(3))?;
        let syms = base32::decode(rest).map_err(|_| inp(3))?;
        if syms.len() != 20 {
            return Err(inp(3));
        }
        Ok(NoticeCode(base32::pack(&syms)))
    }
    pub fn display(&self) -> String {
        let s = base32::encode(&self.0, 100);
        format!(
            "NRSD-{}-{}-{}-{}",
            &s[0..5],
            &s[5..10],
            &s[10..15],
            &s[15..20]
        )
    }
}

/// 端末の番号（第1章 8.2）。公開鍵の SHA-256 の先頭40ビット、Base32 8文字。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DeviceId(u64);

impl DeviceId {
    pub fn from_pubkey(ed25519_pubkey: &[u8; 32]) -> DeviceId {
        let h = Sha256::digest(ed25519_pubkey);
        let h: &[u8] = h.as_ref();
        let mut v: u64 = 0;
        for b in &h[..5] {
            v = (v << 8) | *b as u64;
        }
        DeviceId(v)
    }
    pub fn display(&self) -> String {
        (0..8)
            .rev()
            .map(|i| base32::ALPHABET[((self.0 >> (i * 5)) & 31) as usize] as char)
            .collect()
    }
    pub fn parse(text: &str) -> Result<DeviceId, Event> {
        let syms = base32::decode(text).map_err(|_| inp(4))?;
        if syms.len() != 8 {
            return Err(inp(4));
        }
        Ok(DeviceId(
            syms.iter().fold(0u64, |v, s| (v << 5) | *s as u64),
        ))
    }
}

/// Crockford の Base32。
pub mod base32 {
    use super::inp;
    use crate::error::Event;
    pub const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

    /// 上位のビットから5ビットずつ。`bit_len` は 5 の倍数。
    pub fn encode(bytes: &[u8], bit_len: usize) -> String {
        let mut out = String::with_capacity(bit_len / 5);
        let mut i = 0;
        while i + 5 <= bit_len {
            let mut v = 0u8;
            for k in 0..5 {
                let b = i + k;
                let bit = (bytes[b / 8] >> (7 - (b % 8))) & 1;
                v = (v << 1) | bit;
            }
            out.push(ALPHABET[v as usize] as char);
            i += 5;
        }
        out
    }

    /// 1文字を5ビットの値に。I・L→1、O→0、小文字→大文字。区切りの `-` と空白は読み飛ばす。
    /// 表に無い字は INP-005。
    pub fn decode(text: &str) -> Result<Vec<u8>, Event> {
        let mut out = Vec::with_capacity(text.len());
        for c in text.chars() {
            let c = match c.to_ascii_uppercase() {
                '-' | ' ' => continue,
                'I' | 'L' => '1',
                'O' => '0',
                c => c,
            };
            match ALPHABET.iter().position(|a| *a as char == c) {
                Some(p) => out.push(p as u8),
                None => return Err(inp(5)),
            }
        }
        Ok(out)
    }

    /// 20個の5ビットの値（100ビット）を13バイトに詰める（末尾の4ビットは0）。
    pub(crate) fn pack(syms: &[u8]) -> [u8; 13] {
        let mut n: u128 = 0;
        for s in syms {
            n = (n << 5) | *s as u128;
        }
        n <<= 4; // 100 → 104 ビット
        let mut b = [0u8; 13];
        for (i, slot) in b.iter_mut().enumerate() {
            *slot = (n >> ((12 - i) * 8)) as u8;
        }
        b
    }
}

/// CRC-4（生成多項式 x^4+x+1、初期値0、反転なし、XOR なし。61ビットを上位から。第1章 8.2）。
/// reveng の一覧の CRC-4/G-704 は入出力の反転ありで別の物なので、その名を使わない（段1設計 26）。
pub mod crc4 {
    pub fn check61(bits61: u64) -> u8 {
        let mut crc = 0u8;
        for i in (0..61).rev() {
            let bit = ((bits61 >> i) & 1) as u8;
            let top = (crc >> 3) & 1;
            crc = (crc << 1) & 0xF;
            if top ^ bit == 1 {
                crc ^= 0x3;
            }
        }
        crc
    }
}

/// その他の番号と名前（第1章 8.2、8.6）。
pub mod misc {
    use unicode_normalization::UnicodeNormalization;

    // UUID v7 そのものは各 crate が uuid の crate の `Uuid::now_v7`（RFC 9562）を直に使う（B-008。2026-12-09）。
    /// 事件の番号：`C` に続けて UUID v7。
    pub fn case_id() -> String {
        format!("C{}", uuid::Uuid::now_v7())
    }
    /// NFC に正規化し、OS で使えない文字と制御文字を `_` にする（第1章 8.6）。末尾の点・空白と予約語は core-sign の側。
    pub fn sanitize_filename(name: &str) -> String {
        name.nfc()
            .map(|c| match c {
                '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
                c if c.is_control() => '_',
                c => c,
            })
            .collect()
    }
}

// 記録の JSON には第1章 8.2 の文字の形で入れる（識別番号は区切りなしの13字、告知コードは `NRSD-` と20字、端末の番号は8字）。
macro_rules! text_serde {
    ($t:ty, $to:expr, $from:expr) => {
        impl serde::Serialize for $t {
            fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_str(&$to(self))
            }
        }
        impl<'de> serde::Deserialize<'de> for $t {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let text = <String as serde::Deserialize>::deserialize(d)?;
                $from(&text).map_err(|e: Event| serde::de::Error::custom(e.number_text()))
            }
        }
    };
}
text_serde!(WorkId, |v: &WorkId| v.display_compact(), WorkId::parse);
text_serde!(NoticeCode, |v: &NoticeCode| v.display(), NoticeCode::parse);
text_serde!(DeviceId, |v: &DeviceId| v.display(), DeviceId::parse);
