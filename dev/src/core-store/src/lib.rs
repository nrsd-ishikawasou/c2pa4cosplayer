// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! core-store（基盤）。dev/docs/jp/ブロック/core-store.md の外側。下は core-common だけ。

pub mod archive;
pub mod atomic;
pub mod chain;
pub mod defaults;
pub mod jcs;
pub mod jws;
pub mod minisign;
pub mod paths;
pub mod retention;
pub mod run_marker;
pub mod schema;
pub mod session_lock;
pub mod settings;
pub mod snapshot;
pub mod space;
pub mod startup;
pub mod transition;
pub mod work_index;

pub use core_common::{Hash, Rfc3339};

#[cfg(test)]
mod tests;
