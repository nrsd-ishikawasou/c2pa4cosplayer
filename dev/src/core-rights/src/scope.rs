// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-120・B-127：許可範囲（第5章 2.1）。短い表記は `P2+A1+A2` の形（段1設計 1）。

use std::collections::BTreeSet;

use core_common::error::Event;

use crate::inp;

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum Base {
    P1,
    P2,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum Addon {
    A1,
    A2,
    A3,
}

impl Base {
    pub fn id(self) -> &'static str {
        match self {
            Base::P1 => "P1",
            Base::P2 => "P2",
        }
    }
}

impl Addon {
    pub fn id(self) -> &'static str {
        match self {
            Addon::A1 => "A1",
            Addon::A2 => "A2",
            Addon::A3 => "A3",
        }
    }
    pub const ALL: [Addon; 3] = [Addon::A1, Addon::A2, Addon::A3];
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PermittedScope {
    pub base: Base,
    pub addons: BTreeSet<Addon>,
}

impl PermittedScope {
    pub fn new(base: Base, addons: &[Addon]) -> PermittedScope {
        PermittedScope {
            base,
            addons: addons.iter().copied().collect(),
        }
    }

    /// SNS 用の既定（第5章 2.1 の常に含む条件の末尾、第3章 8.2）。
    pub fn sns_default() -> PermittedScope {
        PermittedScope::new(Base::P1, &[])
    }

    pub fn has(&self, a: Addon) -> bool {
        self.addons.contains(&a)
    }

    /// 短い表記（第4章 3.1 の `{license}`、第5章 2.1）。
    pub fn short(&self) -> String {
        let mut s = self.base.id().to_string();
        for a in &self.addons {
            s.push('+');
            s.push_str(a.id());
        }
        s
    }

    /// 短い表記を読む。順不同で受ける。読めなければ INP-013。
    pub fn parse(text: &str) -> Result<PermittedScope, Event> {
        let mut base = None;
        let mut addons = BTreeSet::new();
        for part in text.trim().split('+') {
            match part.trim() {
                "P1" if base.is_none() => base = Some(Base::P1),
                "P2" if base.is_none() => base = Some(Base::P2),
                "A1" => {
                    addons.insert(Addon::A1);
                }
                "A2" => {
                    addons.insert(Addon::A2);
                }
                "A3" => {
                    addons.insert(Addon::A3);
                }
                _ => return Err(inp(13)),
            }
        }
        Ok(PermittedScope {
            base: base.ok_or_else(|| inp(13))?,
            addons,
        })
    }

    /// 常に含む条件の鍵（`scope.<言語>.md` の節。段1設計 3）。
    pub fn always_included() -> [&'static str; 4] {
        [
            "cond.commercial",
            "cond.transfer",
            "cond.rights",
            "cond.provenance",
        ]
    }

    /// 選んだ P と A の鍵の列。
    pub fn selected_keys(&self) -> Vec<&'static str> {
        let mut v = vec![self.base.id()];
        v.extend(self.addons.iter().map(|a| a.id()));
        v
    }
}
