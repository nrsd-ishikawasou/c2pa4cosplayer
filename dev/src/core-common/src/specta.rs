// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 境界の型の生成（全体実装設計書 第17稿 5）。feature `specta` の下だけ。
//! - `Num64`：64ビットの整数の欄に `#[specta(type = Num64)]` で指定し、TypeScript では `number`（JSON の整数は 2^53 まで）。
//! - `Unknown`：`serde_json::Value` の欄に指定し、TypeScript では `unknown`。
//! - 識別番号・告知コード・端末の番号は serde と同じく文字（`string`）に写す（ids.rs の `text_serde!`）。

use specta::{datatype::DataType, Type, Types};

pub use specta_typescript::Unknown;

/// 64ビットの整数の欄の写し先（TypeScript の `number`）。
pub struct Num64;

impl Type for Num64 {
    fn definition(types: &mut Types) -> DataType {
        <specta_typescript::Number as Type>::definition(types)
    }
}

macro_rules! text_type {
    ($t:ty) => {
        impl Type for $t {
            fn definition(types: &mut Types) -> DataType {
                <String as Type>::definition(types)
            }
        }
    };
}
text_type!(crate::ids::WorkId);
text_type!(crate::ids::NoticeCode);
text_type!(crate::ids::DeviceId);
