// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-081・B-093：入力の確かめ（第2章 2.3）。UTS #39 の restriction level と skeleton。

use core_common::error::{Category, Event};
use core_common::url::{
    platforms, NormalizedUrl, PathKind, PlatformId, PlatformRule, TrackingRules, UrlKind,
    UrlNormalizer,
};
use unicode_normalization::UnicodeNormalization;
use unicode_security::{
    skeleton as uts39_skeleton, GeneralSecurityProfile, RestrictionLevel, RestrictionLevelDetection,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Cosplayer,
    Photographer,
    Authorized,
}

/// 利用者の入力（第2章 2.1 の3つ）。
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IdentityInput {
    pub handle: String,
    pub role: Option<Role>,
    pub accounts: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Account {
    pub url: NormalizedUrl,
    /// 主な投稿先なら印（第2章 2.3）。
    pub platform: Option<PlatformId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Normalized {
    pub handle: String,
    pub role: Role,
    pub accounts: Vec<Account>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Handle,
    Role,
    Account(usize),
    /// 告知先アカウントの一覧の誤り（数の上限。欄ごとの誤りと分ける。段1設計 決め39）。
    Accounts,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FieldError {
    pub field: Field,
    pub reason: Event,
}

pub(crate) const HANDLE_MAX_CHARS: usize = 50;
pub(crate) const ACCOUNT_MAX_CHARS: usize = 500;
pub(crate) const ACCOUNTS_MAX: usize = 10;

fn inp(n: u16) -> Event {
    Event::new(Category::INP, n)
}

fn forbidden_char(c: char) -> bool {
    let u = c as u32;
    (u <= 0x1F)
        || (0x7F..=0x9F).contains(&u)
        || (0x202A..=0x202E).contains(&u)
        || (0x2066..=0x2069).contains(&u)
        || u == 0x200E
        || u == 0x200F
        || (0x200B..=0x200D).contains(&u)
        || u == 0xFEFF
}

pub struct Validator;

impl Validator {
    /// ハンドルネーム：NFC、前後の空白を除く、1〜50文字、禁じる文字、Highly Restrictive まで（INP-010）。
    pub(crate) fn normalize_handle(raw: &str) -> Result<String, Event> {
        let h: String = raw.nfc().collect::<String>().trim().to_string();
        let n = h.chars().count();
        if n == 0 || n > HANDLE_MAX_CHARS || h.chars().any(forbidden_char) {
            return Err(inp(10));
        }
        // 空白や記号は文字の体系を持たない（UTS #39 の識別子の集合の外）ので、混在の判定は字（識別子に使える文字）だけで行う。
        let letters: String = h
            .chars()
            .filter(|c| GeneralSecurityProfile::identifier_allowed(*c))
            .collect();
        if !letters
            .as_str()
            .check_restriction_level(RestrictionLevel::HighlyRestrictive)
        {
            return Err(inp(10));
        }
        Ok(h)
    }

    /// 告知先アカウント：`https://`、500文字まで、正規化（第1章 10.10）、投稿先の判定（INP-011）。
    pub(crate) fn normalize_account(
        raw: &str,
        normalizer: &dyn UrlNormalizer,
        platforms_table: &[PlatformRule],
    ) -> Result<Account, Event> {
        let t = raw.trim();
        if !t.starts_with("https://") || t.chars().count() > ACCOUNT_MAX_CHARS {
            return Err(inp(11));
        }
        let url = normalizer
            .normalize(t, UrlKind::Account, &TrackingRules::default())
            .map_err(|_| inp(11))?;
        let platform = match platforms::detect(&url, platforms_table) {
            Some((id, Some(PathKind::Profile))) => Some(id),
            // 主な投稿先のホストで、道がアカウントの形でない（投稿の URL 等）：例を添えて受けない（第2章 2.3。決め39）
            Some((id, _)) => {
                let mut e = inp(11);
                if let Some(x) = Self::account_example(platforms_table, &id, &url.host_punycode) {
                    e.args.push(core_common::error::Arg::Text(x));
                }
                return Err(e);
            }
            None => None,
        };
        Ok(Account { url, platform })
    }

    /// 主な投稿先のアカウントの URL の例：打ったホストと、`profile` の道のうち `*` を含む最初の物（無ければ最初の物）。
    fn account_example(
        platforms_table: &[PlatformRule],
        id: &PlatformId,
        host: &str,
    ) -> Option<String> {
        let rule = platforms_table.iter().find(|r| &r.id == id)?;
        let profiles: Vec<&str> = rule
            .paths
            .iter()
            .filter(|p| p.kind == PathKind::Profile)
            .map(|p| p.glob.as_str())
            .collect();
        let glob = profiles
            .iter()
            .find(|g| g.contains('*'))
            .or(profiles.first())?;
        Some(format!("https://{host}{}", glob.replace('*', "…")))
    }

    /// 受け付けるが主な投稿先でない告知先アカウントの、入力の並びの番号（画面が確かめの一言を出す。第2章 2.3）。
    pub fn unknown_hosts(
        input: &IdentityInput,
        normalizer: &dyn UrlNormalizer,
        platforms_table: &[PlatformRule],
    ) -> Vec<usize> {
        input
            .accounts
            .iter()
            .enumerate()
            .filter(|(_, a)| {
                Self::normalize_account(a, normalizer, platforms_table)
                    .is_ok_and(|acc| acc.platform.is_none())
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// 3つの入力をまとめて確かめる。通らない欄を全部返す。同じ URL は1つにまとめる。
    pub fn validate_input(
        input: &IdentityInput,
        normalizer: &dyn UrlNormalizer,
        platforms_table: &[PlatformRule],
    ) -> Result<Normalized, Vec<FieldError>> {
        let mut errors = Vec::new();
        let handle = match Self::normalize_handle(&input.handle) {
            Ok(h) => h,
            Err(e) => {
                errors.push(FieldError {
                    field: Field::Handle,
                    reason: e,
                });
                String::new()
            }
        };
        let role = match input.role {
            Some(r) => r,
            None => {
                errors.push(FieldError {
                    field: Field::Role,
                    reason: inp(10),
                });
                Role::Cosplayer
            }
        };
        let mut accounts: Vec<Account> = Vec::new();
        for (i, a) in input.accounts.iter().enumerate() {
            match Self::normalize_account(a, normalizer, platforms_table) {
                Ok(acc) => {
                    if !accounts
                        .iter()
                        .any(|x| x.url.canonical == acc.url.canonical)
                    {
                        accounts.push(acc);
                    }
                }
                Err(e) => errors.push(FieldError {
                    field: Field::Account(i),
                    reason: e,
                }),
            }
        }
        if accounts.len() > ACCOUNTS_MAX {
            errors.push(FieldError {
                field: Field::Accounts,
                reason: inp(11),
            });
        }
        if errors.is_empty() {
            Ok(Normalized {
                handle,
                role,
                accounts,
            })
        } else {
            Err(errors)
        }
    }

    /// UTS #39 の skeleton（見分けにくい文字を代表の文字に。第2章 4.1）。
    pub fn skeleton(name: &str) -> String {
        uts39_skeleton(name).collect()
    }
}
