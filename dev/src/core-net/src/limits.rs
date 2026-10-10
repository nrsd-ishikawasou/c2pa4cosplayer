// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-046：相手ごとの時間切れと上限（第1章 4.2 の表。本ブロックの定数。1か所）。

use std::time::Duration;

/// 中身で分ける（段1設計 1）。取得先（公開ページ・ミラー）は `Source`。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    /// 更新の案内（JSON）。
    Manifest,
    /// 参照情報の包み。
    Reference,
    /// 配布物。
    Distributable,
    Tsa,
    Rdap,
    Dns,
    RepostPage,
    /// 直接の接続（core-sync の iroh。時間切れだけ使う）。
    Direct,
    /// 公開の DHT（pkarr。同上）。
    Dht,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub connect: Duration,
    pub total: Duration,
    /// 応答の本文の上限。0 は本文を持たない相手。
    pub max_bytes: u64,
    /// TSA の POST は 0。
    pub max_redirects: u8,
}

const MB: u64 = 1024 * 1024;

impl Limits {
    pub const fn for_target(t: Target) -> Limits {
        let s = Duration::from_secs;
        match t {
            Target::Manifest => Limits {
                connect: s(10),
                total: s(120),
                max_bytes: MB,
                max_redirects: 5,
            },
            Target::Reference => Limits {
                connect: s(10),
                total: s(120),
                max_bytes: 16 * MB,
                max_redirects: 5,
            },
            Target::Distributable => Limits {
                connect: s(10),
                total: s(30 * 60),
                max_bytes: 500 * MB,
                max_redirects: 5,
            },
            Target::Tsa => Limits {
                connect: s(10),
                total: s(30),
                max_bytes: MB,
                max_redirects: 0,
            },
            Target::Rdap => Limits {
                connect: s(10),
                total: s(30),
                max_bytes: MB,
                max_redirects: 5,
            },
            Target::Dns => Limits {
                connect: s(5),
                total: s(10),
                max_bytes: 0,
                max_redirects: 0,
            },
            Target::RepostPage => Limits {
                connect: s(10),
                total: s(60),
                max_bytes: 50 * MB,
                max_redirects: 5,
            },
            Target::Direct => Limits {
                connect: s(10),
                total: s(0),
                max_bytes: 0,
                max_redirects: 0,
            },
            Target::Dht => Limits {
                connect: s(10),
                total: s(30),
                max_bytes: 0,
                max_redirects: 0,
            },
        }
    }
}
