// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 各国法の参照先（第7章 4。B-203）と、利用者の任意の登録（第12章 3.2）。どちらも `laws.json` の行で、登録は
//! `area` が `registration` の行（要旨・注意・公式の窓口。第7章 4 の `note` の列が第12章 3.2 の表の列を受ける）。

use core_ref::bundle::Law;

/// 第12章 3.2 の登録の行の領域。
const REGISTRATION: &str = "registration";

pub struct LawRefs;

/// 国で絞り（国が無ければ全部）、公式の出典を先に、国・領域の順に並べる。
fn pick(country: Option<&str>, laws: &[Law], keep: impl Fn(&Law) -> bool) -> Vec<Law> {
    let mut out: Vec<Law> = laws
        .iter()
        .filter(|l| country.is_none_or(|c| l.country.eq_ignore_ascii_case(c)) && keep(l))
        .cloned()
        .collect();
    out.sort_by(|a, b| {
        b.official
            .cmp(&a.official)
            .then(a.country.cmp(&b.country))
            .then(a.area.cmp(&b.area))
    });
    out
}

impl LawRefs {
    /// B-203：各国法の参照先。登録の行は「さらに備えるには」に出すので除く（段1設計 決め25）。
    pub fn references(country: Option<&str>, laws: &[Law]) -> Vec<Law> {
        pick(country, laws, |l| l.area != REGISTRATION)
    }

    /// B-203：「さらに備えるには」（第12章 3.2）。`laws.json` の登録の行。
    pub fn further_steps(country: Option<&str>, laws: &[Law]) -> Vec<Law> {
        pick(country, laws, |l| l.area == REGISTRATION)
    }
}
