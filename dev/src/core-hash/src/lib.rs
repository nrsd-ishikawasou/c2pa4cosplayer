// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! core-hash（業務）。dev/docs/jp/ブロック/core-hash.md の外側。下は core-common だけ。
//! PDQ と ISCC（第3章 6）。SHA-256 とその16進は core-common の B-003（第11章 7.1。段1設計 決め11）。
//! PDQ と ISCC は切り替えず両方を計算し、しきい値と判定は core-case が持つので、本ブロックに算法の選択は無い
//! （全体実装設計書 9.1。段1設計 決め12）。

pub mod iscc;
pub mod pdq;

#[cfg(test)]
mod tests;
