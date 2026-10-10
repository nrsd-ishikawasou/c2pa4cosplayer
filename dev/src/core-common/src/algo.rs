// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 算法の選択（全体実装設計書 2.1。この1か所で選ぶ）。

use time::Duration;
use unicode_security::MixedScript;
use url::Url;

use crate::clock::SkewEstimator;
use crate::error::{Category, Event};
use crate::url::{NormalizedUrl, TrackingRules, UrlKind, UrlNormalizer};

/// 中央値、外れ値の除外（第1章 10.7）。中央値から OUTLIER を超えて離れた標本を除いてもう一度中央値。
/// しきい値は段9の試験で見直す（段1設計 9）。
pub struct MedianSkew;

const OUTLIER: Duration = Duration::seconds(30);

fn median(mut v: Vec<Duration>) -> Option<Duration> {
    if v.is_empty() {
        return None;
    }
    v.sort();
    let n = v.len();
    Some(if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2
    })
}

impl SkewEstimator for MedianSkew {
    fn estimate(&self, samples: &[Duration]) -> Option<Duration> {
        let m = median(samples.to_vec())?;
        let kept: Vec<Duration> = samples
            .iter()
            .copied()
            .filter(|d| (*d - m).abs() <= OUTLIER)
            .collect();
        median(kept)
    }
}

/// WHATWG URL（url）、UTS #46（idna、nontransitional）、ClearURLs の規則。
pub struct WhatwgNormalizer;

impl WhatwgNormalizer {
    fn apply_clearurls(u: &mut Url, rules: &TrackingRules) {
        let whole = u.to_string();
        for p in &rules.providers {
            let Ok(pat) = regex::Regex::new(&p.url_pattern) else {
                continue;
            };
            if !pat.is_match(&whole) {
                continue;
            }
            if p.exceptions.iter().any(|e| {
                regex::Regex::new(e)
                    .map(|r| r.is_match(&whole))
                    .unwrap_or(false)
            }) {
                continue;
            }
            let name_rules: Vec<regex::Regex> = p
                .rules
                .iter()
                .filter_map(|r| regex::Regex::new(&format!("(?i)^(?:{r})$")).ok())
                .collect();
            let kept: Vec<(String, String)> = u
                .query_pairs()
                .filter(|(k, _)| !name_rules.iter().any(|r| r.is_match(k)))
                .map(|(k, v)| (k.into_owned(), v.into_owned()))
                .collect();
            if kept.is_empty() {
                u.set_query(None);
            } else {
                u.query_pairs_mut().clear().extend_pairs(kept);
            }
            let mut s = u.to_string();
            for raw in &p.raw_rules {
                if let Ok(r) = regex::Regex::new(raw) {
                    s = r.replace_all(&s, "").into_owned();
                }
            }
            if let Ok(nu) = Url::parse(&s) {
                *u = nu;
            }
        }
    }
}

impl UrlNormalizer for WhatwgNormalizer {
    fn normalize(
        &self,
        input: &str,
        kind: UrlKind,
        rules: &TrackingRules,
    ) -> Result<NormalizedUrl, Event> {
        let mut u = Url::parse(input.trim()).map_err(|_| Event::new(Category::INP, 6))?;
        let host_punycode = u
            .host_str()
            .ok_or_else(|| Event::new(Category::INP, 6))?
            .to_ascii_lowercase();
        let (host_unicode, _) = idna::domain_to_unicode(&host_punycode);
        let mixed_script = !host_unicode.as_str().is_single_script();
        match kind {
            UrlKind::Account => {
                u.set_query(None);
                u.set_fragment(None);
            }
            UrlKind::Repost => Self::apply_clearurls(&mut u, rules),
            UrlKind::Venue => {}
        }
        Ok(NormalizedUrl {
            canonical: u.to_string(),
            as_entered: input.to_string(),
            host_punycode,
            host_unicode,
            path: u.path().to_string(),
            mixed_script,
        })
    }
}

pub fn skew_estimator() -> impl SkewEstimator {
    MedianSkew
}

pub fn url_normalizer() -> impl UrlNormalizer {
    WhatwgNormalizer
}
