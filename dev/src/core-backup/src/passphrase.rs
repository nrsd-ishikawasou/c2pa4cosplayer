// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 合言葉の強さ（第8章 5.2 の1。B-245）。長さ、同梱の一覧、zxcvbn の方式。

use std::collections::HashSet;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// 単一の要素の下限（NIST SP 800-63B-4）と、緊急キットを印刷した人（多要素）の下限。
pub const MIN_LEN: usize = 15;
pub const MIN_LEN_WITH_KIT: usize = 8;
/// zxcvbn の score がこれ未満なら弱い（0〜4）。
pub const MIN_SCORE: u8 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    TooShort,
    Common,
    Weak,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Strength {
    pub accepted: bool,
    pub reasons: Vec<Reason>,
    /// zxcvbn の score（0〜4）。
    pub score: u8,
    /// 解読の時間の目安（秒。offline_slow_hashing_1e4_per_second）。
    #[cfg_attr(feature = "specta", specta(type = core_common::specta::Num64))]
    pub crack_time_secs: u64,
}

pub trait PassphrasePolicy: Send + Sync {
    fn check(&self, passphrase: &str, has_kit: bool) -> Strength;
}

/// 同梱の一覧（`assets/passwords/common.txt`。1行1つ。無ければ空）。
pub struct StandardPolicy {
    common: HashSet<String>,
}

impl StandardPolicy {
    pub fn load(assets_dir: &Path) -> StandardPolicy {
        let p = assets_dir.join("passwords").join("common.txt");
        let common: HashSet<String> = std::fs::read_to_string(&p)
            .map(|s| {
                s.lines()
                    .map(|l| l.trim().to_lowercase())
                    .filter(|l| !l.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        if common.is_empty() {
            tracing::warn!(path = %p.display(), "common passphrase list is missing or empty");
        }
        StandardPolicy { common }
    }
    pub fn with_list(list: &[&str]) -> StandardPolicy {
        StandardPolicy {
            common: list.iter().map(|s| s.to_lowercase()).collect(),
        }
    }
}

impl PassphrasePolicy for StandardPolicy {
    fn check(&self, passphrase: &str, has_kit: bool) -> Strength {
        let mut reasons = Vec::new();
        let min = if has_kit { MIN_LEN_WITH_KIT } else { MIN_LEN };
        if passphrase.chars().count() < min {
            reasons.push(Reason::TooShort);
        }
        if self.common.contains(&passphrase.trim().to_lowercase()) {
            reasons.push(Reason::Common);
        }
        let e = zxcvbn::zxcvbn(passphrase, &[]);
        let score: u8 = e.score().into();
        if score < MIN_SCORE {
            reasons.push(Reason::Weak);
        }
        let secs: std::time::Duration =
            e.crack_times().offline_slow_hashing_1e4_per_second().into();
        Strength {
            accepted: reasons.is_empty(),
            reasons,
            score,
            crack_time_secs: secs.as_secs(),
        }
    }
}
