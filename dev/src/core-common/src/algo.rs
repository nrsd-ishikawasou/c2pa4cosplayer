// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 算法の選択（全体実装設計書 2.1。この1か所で選ぶ）。

use time::Duration;
use unicode_security::MixedScript;
use url::Url;

use crate::clock::{Round, SkewEstimator};
use crate::error::{Category, Event};
use crate::url::{NormalizedUrl, TrackingRules, UrlKind, UrlNormalizer};

/// 第1章 10.7 のずれ（段1設計 9、ページの算法の表）：1回の要求の応答ごとの正しさの区間に
/// RFC 5905 11.2.1 の選択を当てて外れを捨て、残りの genTime の中央値から要求の時刻を引く。
pub struct NtpSelection;

/// accuracy の無い応答の精度（RFC 3161 2.4.2 は「TSAPolicyId 等の他の手段」とし、RFC 3628 の基本の方針は1秒以内）。
const DEFAULT_ACCURACY: Duration = Duration::SECOND;

/// 区間（下の端、中点、上の端）。ずれ ＝ 真の時刻 − 端末の時計。
type Interval = (Duration, Duration, Duration);

/// RFC 5905 11.2.1 の手順1〜6（本文）。成功なら交わり [l, u]。
/// 付録 A.5.5.1 の擬似コードは `n` を端の数にも使い本文と食い違うので、本文（候補の数 m、c ≥ m − f）に従う。
pub(crate) fn ntp_select(iv: &[Interval]) -> Option<(Duration, Duration)> {
    let m = iv.len();
    // 手順1・2：端を並べる。同じ値なら下の端、中点、上の端の順（種類 −1、0、+1）。
    let mut tuples: Vec<(Duration, i64)> = Vec::with_capacity(3 * m);
    for &(lo, mid, hi) in iv {
        tuples.push((lo, -1));
        tuples.push((mid, 0));
        tuples.push((hi, 1));
    }
    tuples.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut f = 0usize;
    while 2 * f < m {
        let need = (m - f) as i64;
        // 手順3：低い方から。下の端で +1、上の端で −1。
        let (mut c, mut d, mut low) = (0i64, 0usize, None);
        for &(edge, ty) in &tuples {
            c -= ty;
            if c >= need {
                low = Some(edge);
                break;
            }
            if ty == 0 {
                d += 1;
            }
        }
        // 手順4：高い方から。上の端で +1、下の端で −1。
        c = 0;
        let mut high = None;
        for &(edge, ty) in tuples.iter().rev() {
            c += ty;
            if c >= need {
                high = Some(edge);
                break;
            }
            if ty == 0 {
                d += 1;
            }
        }
        // 手順5：交わりの外の中点が偽の数を超えなければ、空でない交わりで成功（5A）。でなければ偽を1つ増やす（5B）。
        if d <= f {
            if let (Some(l), Some(u)) = (low, high) {
                if l < u {
                    return Some((l, u));
                }
            }
        }
        f += 1;
    }
    // 手順6：過半が無い。
    None
}

impl SkewEstimator for NtpSelection {
    fn estimate(&self, round: &Round) -> Option<Duration> {
        if round.responses.is_empty() {
            return None;
        }
        // 区間：真の時刻はトークンの作られた時 ∈ [genTime − accuracy, genTime + accuracy]（RFC 3161 2.4.2）で、
        // それは要求と受けた時の間（端末の時計で）。ずれ ∈ [genTime − a − 受けた時刻, genTime + a − 要求の時刻]。
        let iv: Vec<Interval> = round
            .responses
            .iter()
            .map(|r| {
                let a = r.accuracy.unwrap_or(DEFAULT_ACCURACY);
                let lo = (r.gen_time - a) - round.received_at;
                let hi = (r.gen_time + a) - round.requested_at;
                (lo, (lo + hi) / 2, hi)
            })
            .collect();
        let (l, u) = ntp_select(&iv)?;
        let mut kept: Vec<time::OffsetDateTime> = round
            .responses
            .iter()
            .zip(&iv)
            .filter(|(_, (_, mid, _))| *mid >= l && *mid <= u)
            .map(|(r, _)| r.gen_time)
            .collect();
        if kept.is_empty() {
            return None;
        }
        kept.sort();
        let n = kept.len();
        let median = if n % 2 == 1 {
            kept[n / 2]
        } else {
            kept[n / 2 - 1] + (kept[n / 2] - kept[n / 2 - 1]) / 2
        };
        // 第1章 10.7 の字句どおり：genTime の中央値と要求の時刻の差。
        Some(median - round.requested_at)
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
    NtpSelection
}

pub fn url_normalizer() -> impl UrlNormalizer {
    WhatwgNormalizer
}
