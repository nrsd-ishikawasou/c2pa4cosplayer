// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-007・B-013：URL の正規化、投稿先の判定、本アプリの URL の方式（第1章 10.10、第7章 2.1）。

use std::collections::HashMap;
use std::path::PathBuf;

use url::Url;

use crate::error::{Category, Event};
use crate::ids::NoticeCode;
use crate::Hash;

fn inp(number: u16) -> Event {
    Event::new(Category::INP, number)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UrlKind {
    /// 問い合わせと断片を除く。
    Account,
    /// 入力のままを残し、ClearURLs の規則で正規の形。
    Repost,
    /// 窓口の URL。
    Venue,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NormalizedUrl {
    pub canonical: String,
    pub as_entered: String,
    pub host_punycode: String,
    pub host_unicode: String,
    pub path: String,
    /// UTS #39。表示に注意を添える。
    pub mixed_script: bool,
}

/// ClearURLs の規則（参照情報の包み。core-ref が読んでこの型にする）。
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct TrackingRules {
    pub providers: Vec<Provider>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Provider {
    pub url_pattern: String,
    pub rules: Vec<String>,
    pub raw_rules: Vec<String>,
    pub exceptions: Vec<String>,
}

/// 正規化（WHATWG URL、UTS #46）。選択は `algo.rs`。短縮 URL は展開しない。
pub trait UrlNormalizer {
    fn normalize(
        &self,
        input: &str,
        kind: UrlKind,
        rules: &TrackingRules,
    ) -> Result<NormalizedUrl, Event>;
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct PlatformId(pub String);

/// punycode のホスト名。先頭の `*.` は下のドメイン全部。
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct HostPattern(pub String);

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PathKind {
    Post,
    Profile,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PathPattern {
    pub kind: PathKind,
    pub glob: String,
}

/// 判定に要る部分だけ（段1設計 4）。行の全部は core-ref が持つ。
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PlatformRule {
    pub id: PlatformId,
    pub hosts: Vec<HostPattern>,
    pub paths: Vec<PathPattern>,
}

pub mod platforms {
    use super::*;

    fn host_matches(pattern: &str, host: &str) -> bool {
        if let Some(rest) = pattern.strip_prefix("*.") {
            host == rest || host.ends_with(&format!(".{rest}"))
        } else {
            host == pattern
        }
    }

    /// glob（`*` は `/` を含まない、`**` は含む）を正規表現に。
    pub(crate) fn glob_to_regex(glob: &str) -> regex::Regex {
        let mut re = String::from("^");
        let mut chars = glob.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '*' if chars.peek() == Some(&'*') => {
                    chars.next();
                    re.push_str(".*");
                }
                '*' => re.push_str("[^/]*"),
                c => re.push_str(&regex::escape(&c.to_string())),
            }
        }
        re.push('$');
        regex::Regex::new(&re).expect("glob の正規表現")
    }

    /// ホストが当たらなければ `None`（一般のサイト）。経路の型が当たらなければ `None` の型（段1設計 16）。表は呼ぶ側が渡す。
    pub fn detect(
        url: &NormalizedUrl,
        table: &[PlatformRule],
    ) -> Option<(PlatformId, Option<PathKind>)> {
        let host = url.host_punycode.to_ascii_lowercase();
        for rule in table {
            if !rule
                .hosts
                .iter()
                .any(|h| host_matches(&h.0.to_ascii_lowercase(), &host))
            {
                continue;
            }
            let kind = rule
                .paths
                .iter()
                .find(|p| glob_to_regex(&p.glob).is_match(&url.path))
                .map(|p| p.kind);
            return Some((rule.id.clone(), kind));
        }
        None
    }
}

/// base64url（詰め無し。RFC 4648 §5）。
pub mod base64url {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

    pub fn encode(bytes: &[u8]) -> String {
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let b = [
                chunk[0],
                *chunk.get(1).unwrap_or(&0),
                *chunk.get(2).unwrap_or(&0),
            ];
            let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
            let syms = [(n >> 18) & 63, (n >> 12) & 63, (n >> 6) & 63, n & 63];
            let count = chunk.len() + 1;
            for s in &syms[..count] {
                out.push(T[*s as usize] as char);
            }
        }
        out
    }

    pub fn decode(text: &str) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        let mut acc: u32 = 0;
        let mut bits = 0;
        for c in text.bytes() {
            let v = T.iter().position(|t| *t == c)? as u32;
            acc = (acc << 6) | v;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push((acc >> bits) as u8);
                acc &= (1 << bits) - 1;
            }
        }
        if bits >= 6 {
            return None;
        }
        Some(out)
    }
}

pub const APP_SCHEME: &str = "c2pa4cosplayer";
const BECH32_CHARSET: &str = "qpzry9x8gf2tvdw0s3jn54khce6mua7l";

/// `c2pa4cosplayer://<種類>?<名前>=<値>`。種類は4つに限る。
#[derive(Clone, PartialEq, Eq)]
pub enum AppUrl {
    /// OS の URL の方式だけ。QR には載せない。
    Import { path: PathBuf },
    Contact {
        code: NoticeCode,
        /// 相手の個人のルートの指紋（公開鍵の SubjectPublicKeyInfo の DER の SHA-256。core-store の `root_fingerprint`。
        /// 同じ鍵で延ばした証明書も同じ値。第1章 10.10、段1設計 決め40）。
        root_sha256: Hash,
        device_pubkey: [u8; 32],
    },
    Link {
        device_pubkey: [u8; 32],
        nonce: [u8; 16],
    },
    /// 回復の鍵。記憶から消し、`Debug` に出さない（段1設計 14）。
    Recovery {
        age_secret_key: zeroize::Zeroizing<String>,
    },
}

impl std::fmt::Debug for AppUrl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AppUrl::Import { path } => f.debug_struct("Import").field("path", path).finish(),
            AppUrl::Contact { code, .. } => f
                .debug_struct("Contact")
                .field("code", code)
                .finish_non_exhaustive(),
            AppUrl::Link { .. } => f.write_str("Link(..)"),
            AppUrl::Recovery { .. } => f.write_str("Recovery(***)"),
        }
    }
}

fn fixed<const N: usize>(text: &str) -> Result<[u8; N], Event> {
    let v = base64url::decode(text).ok_or_else(|| inp(7))?;
    v.try_into().map_err(|_| inp(7))
}

impl AppUrl {
    /// 方式・種類・値の形を確かめる（INP-007）。
    pub fn parse(text: &str) -> Result<AppUrl, Event> {
        let u = Url::parse(text).map_err(|_| inp(7))?;
        if u.scheme() != APP_SCHEME {
            return Err(inp(7));
        }
        let q: HashMap<String, String> = u
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        let get = |k: &str| q.get(k).ok_or_else(|| inp(7));
        match u.host_str().ok_or_else(|| inp(7))? {
            "import" => Ok(AppUrl::Import {
                path: PathBuf::from(get("path")?),
            }),
            "contact" => Ok(AppUrl::Contact {
                code: NoticeCode::parse(get("code")?).map_err(|_| inp(7))?,
                root_sha256: fixed::<32>(get("root")?)?,
                device_pubkey: fixed::<32>(get("dev")?)?,
            }),
            "link" => Ok(AppUrl::Link {
                device_pubkey: fixed::<32>(get("dev")?)?,
                nonce: fixed::<16>(get("nonce")?)?,
            }),
            "recovery" => {
                let key = get("key")?;
                let body = key.strip_prefix("AGE-SECRET-KEY-1").ok_or_else(|| inp(7))?;
                if body.is_empty()
                    || !body
                        .chars()
                        .all(|c| BECH32_CHARSET.contains(c.to_ascii_lowercase()))
                {
                    return Err(inp(7));
                }
                Ok(AppUrl::Recovery {
                    age_secret_key: zeroize::Zeroizing::new(key.clone()),
                })
            }
            _ => Err(inp(7)),
        }
    }

    pub fn to_url(&self) -> String {
        let mut u = Url::parse(&format!("{APP_SCHEME}://x")).expect("固定の方式");
        match self {
            AppUrl::Import { path } => {
                u.set_host(Some("import")).unwrap();
                u.query_pairs_mut()
                    .append_pair("path", &path.to_string_lossy());
            }
            AppUrl::Contact {
                code,
                root_sha256,
                device_pubkey,
            } => {
                u.set_host(Some("contact")).unwrap();
                u.query_pairs_mut()
                    .append_pair("code", &code.display())
                    .append_pair("root", &base64url::encode(root_sha256))
                    .append_pair("dev", &base64url::encode(device_pubkey));
            }
            AppUrl::Link {
                device_pubkey,
                nonce,
            } => {
                u.set_host(Some("link")).unwrap();
                u.query_pairs_mut()
                    .append_pair("dev", &base64url::encode(device_pubkey))
                    .append_pair("nonce", &base64url::encode(nonce));
            }
            AppUrl::Recovery { age_secret_key } => {
                u.set_host(Some("recovery")).unwrap();
                u.query_pairs_mut().append_pair("key", age_secret_key);
            }
        }
        u.to_string()
    }
}
