// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 各国法の参照先（第7章 4。B-203）と、利用者の任意の登録（第12章 3.2）。

use core_ref::bundle::Law;
use serde::{Deserialize, Serialize};

/// 第12章 3.2 の表の1行（文は文言ファイル。鍵だけ持つ）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Registration {
    pub id: &'static str,
    pub country: &'static str,
    /// 法務調査の番号（`L-22` 等。米国は法務調査 3）。
    pub basis: &'static str,
    pub summary_key: &'static str,
    pub note_key: Option<&'static str>,
}

/// 第12章 3.2 の表（順のまま）。
pub const REGISTRATIONS: [Registration; 4] = [
    Registration {
        id: "jp_first_publication",
        country: "JP",
        basis: "L-22",
        summary_key: "guidance.further.jp_first_publication.summary",
        note_key: None,
    },
    Registration {
        id: "jp_real_name",
        country: "JP",
        basis: "L-22",
        summary_key: "guidance.further.jp_real_name.summary",
        note_key: Some("guidance.further.jp_real_name.note"),
    },
    Registration {
        id: "cn_registration",
        country: "CN",
        basis: "L-23",
        summary_key: "guidance.further.cn_registration.summary",
        note_key: Some("guidance.further.cn_registration.note"),
    },
    Registration {
        id: "us_registration",
        country: "US",
        basis: "legal-3",
        summary_key: "guidance.further.us_registration.summary",
        note_key: Some("guidance.further.us_registration.note"),
    },
];

pub struct LawRefs;

impl LawRefs {
    /// B-203：国で絞る（公式の出典を先に）。国が無ければ全部。
    pub fn references(country: Option<&str>, laws: &[Law]) -> Vec<Law> {
        let mut out: Vec<Law> = laws
            .iter()
            .filter(|l| country.is_none_or(|c| l.country.eq_ignore_ascii_case(c)))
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

    /// B-203：「さらに備えるには」（第12章 3.2）。国が無ければ全部。
    pub fn further_steps(country: Option<&str>) -> Vec<Registration> {
        REGISTRATIONS
            .iter()
            .filter(|r| country.is_none_or(|c| r.country.eq_ignore_ascii_case(c)))
            .cloned()
            .collect()
    }
}
