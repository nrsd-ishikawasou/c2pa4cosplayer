// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 運営者の特定の手順（第7章 5。B-204）。

use core_case::model::WhoisResult;
use core_ref::bundle::PlatformRow;
use serde::{Deserialize, Serialize};

use crate::venues::{cdn_rows, venues_of_row, Venue, VenueKind};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct WhoisSummary {
    pub ips: Vec<String>,
    pub countries: Vec<String>,
    pub orgs: Vec<String>,
    pub abuse_contacts: Vec<String>,
    pub registrar: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum OperatorStep {
    /// 1：第6章 5 の結果を示す。
    ShowWhois(WhoisSummary),
    /// 2：CDN の事業者の窓口へ（転送されることがある）。
    Cdn { venues: Vec<Venue> },
    /// 3：ICP 備案の照会（利用者が行う）。
    Icp { number: String },
    /// 4：所在が判明しない転載は断念する（D-9-7）。
    GiveUp,
}

pub struct OperatorSteps;

impl OperatorSteps {
    /// B-204。
    pub fn operator_steps(
        whois: Option<&WhoisResult>,
        platforms: &[PlatformRow],
    ) -> Vec<OperatorStep> {
        let mut out = Vec::new();
        let Some(w) = whois else {
            out.push(OperatorStep::GiveUp);
            return out;
        };
        let found = !w.ip_rdap.is_empty() || w.domain_rdap.is_some() || !w.dns.a.is_empty();
        if found {
            out.push(OperatorStep::ShowWhois(WhoisSummary {
                ips: w.dns.a.iter().chain(w.dns.aaaa.iter()).cloned().collect(),
                countries: w.ip_rdap.iter().filter_map(|r| r.country.clone()).collect(),
                orgs: w.ip_rdap.iter().filter_map(|r| r.org.clone()).collect(),
                abuse_contacts: w
                    .ip_rdap
                    .iter()
                    .flat_map(|r| r.abuse_email.clone())
                    .chain(w.domain_rdap.iter().flat_map(|d| d.abuse_email.clone()))
                    .collect(),
                registrar: w.domain_rdap.as_ref().and_then(|d| d.registrar.clone()),
            }));
        }
        let cdn = cdn_rows(w, platforms);
        if !cdn.is_empty() {
            let venues: Vec<Venue> = cdn
                .iter()
                .flat_map(|row| venues_of_row(row, VenueKind::Cdn))
                .collect();
            out.push(OperatorStep::Cdn { venues });
        }
        if let Some(n) = &w.icp {
            out.push(OperatorStep::Icp { number: n.clone() });
        }
        if !found && w.icp.is_none() {
            out.push(OperatorStep::GiveUp);
        }
        out
    }
}
