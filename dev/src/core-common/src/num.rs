// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 境界に出る64ビットの整数の値の型（第17稿 5）。命令の引数・戻りに直接 `u64` を置けない（specta-typescript が禁じる）ので、
//! 欄は `#[specta(type = Num64)]`、引数・戻りはこの包みを使う。serde は中身そのまま（transparent）。

/// 64ビットの整数（JSON の整数。TypeScript では `number`。2^53 まで）。
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(transparent)]
pub struct U64(pub u64);

#[cfg(feature = "specta")]
impl specta::Type for U64 {
    fn definition(types: &mut specta::Types) -> specta::datatype::DataType {
        <crate::specta::Num64 as specta::Type>::definition(types)
    }
}
