// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! core-net（基盤）。dev/docs/jp/ブロック/core-net.md の外側。下は core-common だけ。

pub mod dns;
pub mod headers;
pub mod http;
pub mod limits;
pub mod reach;
pub mod retry;
pub mod scheduler;
pub mod sources;

pub use core_common::Rfc3339;

#[cfg(test)]
mod tests;
