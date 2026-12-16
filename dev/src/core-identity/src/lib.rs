// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! core-identity（業務）。dev/docs/jp/ブロック/core-identity.md の外側。下は core-common と core-store。

pub mod certs;
pub mod draft;
pub mod grants;
pub mod identity;
pub mod keystore;
pub mod osauth;
#[cfg(target_os = "linux")]
pub mod portal_secret;
pub mod signer;
pub mod validator;

use core_common::error::{Category, Event};

pub(crate) fn aut(n: u16) -> Event {
    Event::new(Category::AUT, n)
}
pub(crate) fn sto(n: u16) -> Event {
    Event::new(Category::STO, n)
}

/// 鍵保管の service の既定（本人のアプリ。第2章 7.5）。引き継ぎの窓は `<既定>.successor.<名>`（段1設計 決め20）。
pub const DEFAULT_KEYSTORE_SERVICE: &str = "jp.nrsd.c2pa4cosplayer";
/// 鍵保管の項目の名前（第2章 7.5）。
pub(crate) const ITEM_ROOT_KEY: &str = "root-key";
pub(crate) const ITEM_SIGNING_KEY: &str = "signing-key";
pub(crate) const ITEM_DEVICE_KEY: &str = "device-key";

#[cfg(test)]
mod tests;
