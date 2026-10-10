// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-128：何に抵触しているかの候補（第5章 2.3、第6章 4.2。段1設計 13）。

use crate::scope::{Addon, PermittedScope};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatformC2paSurvival {
    /// 第3章 10.3 で残ると確かめた投稿先・Cloud。
    Survives,
    Lost,
    Unknown,
}

impl PlatformC2paSurvival {
    /// `platforms.json` の `c2pa_survives`。
    pub fn from_row(c2pa_survives: Option<bool>) -> PlatformC2paSurvival {
        match c2pa_survives {
            Some(true) => PlatformC2paSurvival::Survives,
            Some(false) => PlatformC2paSurvival::Lost,
            None => PlatformC2paSurvival::Unknown,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepostFacts {
    /// 有償の配布・販売（第6章 2.3 の商用の利用の種類）。
    pub paid: bool,
    pub public: bool,
    pub c2pa_missing: bool,
    pub pixels_identical_to_delivery: bool,
    pub survival: PlatformC2paSurvival,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ViolationCandidate {
    /// `a1_check` が真なら、A1 の範囲内（長辺1080以下・権利者の表示）かは利用者が確かめる。
    OutOfScopePublication {
        a1_check: bool,
    },
    CommercialUse,
    RemovedProvenance,
}

pub trait ViolationRules {
    fn violations(&self, scope: &PermittedScope, facts: &RepostFacts) -> Vec<ViolationCandidate>;
}

/// 第5章 2.3 の候補の規則（固定）。
pub struct Chapter5Rules;

impl ViolationRules for Chapter5Rules {
    fn violations(&self, scope: &PermittedScope, facts: &RepostFacts) -> Vec<ViolationCandidate> {
        let mut out = Vec::new();
        if facts.public {
            out.push(ViolationCandidate::OutOfScopePublication {
                a1_check: scope.has(Addon::A1),
            });
        }
        if facts.paid {
            out.push(ViolationCandidate::CommercialUse);
        }
        if facts.c2pa_missing
            && (facts.survival == PlatformC2paSurvival::Survives
                || facts.pixels_identical_to_delivery)
        {
            out.push(ViolationCandidate::RemovedProvenance);
        }
        out
    }
}
