// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! WP-10（第1章 14.1、試験設計書 T-P-01）：起動の直列（`Startup::run` まで）が目安の10秒に収まる（この機械の値を記録する）。

use app_client::startup::Startup;
use app_client::testing::*;

#[test]
fn startup_within_budget() {
    let f = fx();
    let t0 = std::time::Instant::now();
    Startup::run(&f.app).unwrap();
    let secs = t0.elapsed().as_secs_f64();
    eprintln!("startup_serial_secs={secs:.3}");
    // CI の runner の赤は目安の1.5倍（試験の設計書 01 の DT-1-6、03 の T-P-01。段1設計 決め164）
    assert!(
        secs < 15.0,
        "起動の直列 {secs:.1}s（CI の上限 15s、目安 10s）"
    );
    cleanup(f);
}
