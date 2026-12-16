// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! core-common（基盤）。dev/docs/jp/ブロック/core-common.md の外側。
//! 下に依存するブロックは無い。tauri に依存しない。

pub mod algo;
pub mod atomic;
pub mod clock;
pub mod crash;
pub mod error;
pub mod hash;
pub mod ids;
pub mod logging;
pub mod num;
pub mod progress;
pub mod qr;
pub mod record_check;
pub mod sandbox;
pub mod secret;
#[cfg(feature = "specta")]
pub mod specta;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
pub mod text;
pub mod url;

#[cfg(test)]
mod tests;

/// 32バイトのハッシュ（SHA-256 の値）。
pub type Hash = [u8; 32];
/// UTC の時刻（記録には RFC 3339 で書く。第1章 10.7）。
pub type Rfc3339 = time::OffsetDateTime;
