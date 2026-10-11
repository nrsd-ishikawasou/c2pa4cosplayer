// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! T-L2-02（失敗の形。全体実装設計書 5.3、第1章 10.3）：失敗は線上で `{number, args}` の形。

use app_client::commands::AppError;
use core_common::error::{Arg, Category, Event};

#[test]
fn failures_cross_the_wire_as_number_and_args() {
    let mut ev = Event::new(Category::INP, 22);
    ev.args = vec![Arg::Text("x".into())];
    let e = AppError::from(ev);
    let v = serde_json::to_value(&e).unwrap();
    assert_eq!(v["number"], "INP-022");
    assert!(v["args"].is_array());
    assert_eq!(v.as_object().unwrap().len(), 2, "number と args だけ");
}
