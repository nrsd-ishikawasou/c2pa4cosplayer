// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-044：再試行の時機（第1章 4.2 末尾。AWS の exponential backoff と同じ3回、以後は回線の復帰と1時間ごと）。

use std::time::Duration;

use crate::limits::Target;

pub(crate) trait RetryPolicy: Send + Sync {
    /// 再び試すまでの待ちの並び。空なら再び試さない。
    fn delays(&self, target: Target) -> Vec<Duration>;
    /// 並びを使い切った後の刻み（回線の復帰の事象とは別に）。
    fn long_interval(&self) -> Duration;
    /// 並びを使い切った後も回線の復帰と刻みで続けるか（参照情報・更新は続ける。転載ページは1回で終わり）。
    fn keeps_waiting(&self, target: Target) -> bool;
}

/// 初期値：1・4・16秒に ±25% の揺らぎ、以後1時間ごと。TSA は次の TSA へ（再試行なし）、転載ページは1回だけ。
pub(crate) struct DefaultRetry;

fn jitter(base: Duration) -> Duration {
    let r = getrandom::u32().unwrap_or(0) % 51; // 0〜50 → −25%〜+25%
    let factor = 0.75 + (r as f64) / 100.0;
    Duration::from_secs_f64(base.as_secs_f64() * factor)
}

impl RetryPolicy for DefaultRetry {
    fn delays(&self, target: Target) -> Vec<Duration> {
        match target {
            Target::Tsa | Target::Dns | Target::Rdap | Target::Direct | Target::Dht => Vec::new(),
            Target::RepostPage => vec![jitter(Duration::from_secs(1))],
            Target::Manifest | Target::Reference | Target::Distributable => [1u64, 4, 16]
                .iter()
                .map(|s| jitter(Duration::from_secs(*s)))
                .collect(),
        }
    }
    fn long_interval(&self) -> Duration {
        Duration::from_secs(60 * 60)
    }
    fn keeps_waiting(&self, target: Target) -> bool {
        matches!(
            target,
            Target::Manifest | Target::Reference | Target::Distributable
        )
    }
}
