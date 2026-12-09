// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 作り直しの宣言のたどり（第5章 2.4・3.4、第2章 3.6。段1設計 決め15、段2設計 1〜4）。
//! 宣言は core-identity が作り直しの時に古い鍵で作り、本ブロックは訂正版に添える道を選び、確かめでたどる。

use std::collections::{HashMap, HashSet, VecDeque};

use base64::Engine as _;
use core_common::hash::sha256;
use core_common::ids::NoticeCode;
use core_common::Hash;
use core_store::jws::{self, CertDer, Jws};

/// 宣言の本文の形の名前（第1章 8.3）。
pub(crate) const SCHEMA: &str = "nrsd.root_transition/1";
/// 1つの訂正版がたどる宣言の上限（第5章 3.4）。
pub(crate) const MAX_TRANSITIONS: usize = 16;

/// 作り直しの宣言：本文を `payload` に含めた flattened の JWS（第1章 8.3、RFC 7515 7.2.2）。
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Transition {
    /// 本文（JCS）の base64url。
    pub payload: String,
    pub protected: String,
    pub signature: String,
}

/// 作り直しの理由（`nrsd.root_transition/1` の `reason`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum TransitionReason {
    TwentyYears,
    LostWithoutBackup,
    SuspectedLeak,
}

/// 経た作り直し1つ（G-13 と公開ページの示し方。第5章 3.4）。
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Hop {
    /// 前の個人のルートの告知コード。
    pub old_code: String,
    /// 次の個人のルートの告知コード。
    pub new_code: String,
    pub reason: TransitionReason,
    /// 作り直した日時（RFC 3339）。
    pub at: String,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Body {
    schema: String,
    before: String,
    after: String,
    reason: TransitionReason,
    at: String,
}

fn notice_code_of(cert: &[u8]) -> Option<String> {
    Some(NoticeCode::from_spki_der(&jws::spki_der_of(cert).ok()?).display())
}

/// 1つの宣言の確かめ（段2設計 2）：本文への署名と、署名用の証明書が `x5c[1]` から出たこと（`jws::verify`）、
/// `x5c[1]` と本文の `before` が同じ DER、本文が形に合うこと。戻りは（前のルート、次のルート、Hop）。
fn open(t: &Transition) -> Option<(CertDer, CertDer, Hop)> {
    let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(&t.payload)
        .ok()?;
    let sig = Jws {
        protected: t.protected.clone(),
        signature: t.signature.clone(),
    };
    let header = jws::verify(&sig, &payload).ok()?;
    let x5c = jws::x5c_der(&header).ok()?;
    let body: Body = serde_json::from_slice(&payload).ok()?;
    if body.schema != SCHEMA {
        return None;
    }
    let std = base64::engine::general_purpose::STANDARD;
    let before = std.decode(&body.before).ok()?;
    let after = std.decode(&body.after).ok()?;
    if x5c.get(1) != Some(&before) {
        return None;
    }
    let hop = Hop {
        old_code: notice_code_of(&before)?,
        new_code: notice_code_of(&after)?,
        reason: body.reason,
        at: body.at,
    };
    Some((before, after, hop))
}

/// 第5章 3.4 のたどり（段2設計 3）：画像のルートから宣言を前から順に確かめて進み、`target_root`（訂正版の署名の
/// 連なりの個人のルート）に着けば経た作り直しを返す。理由は `transitions`（数）、`transition <番号>`（宣言の
/// 確かめ）、`transition <番号> root`（たどり中のルートと違う）、`root`（着かない）。
pub(crate) fn follow(
    image_root: &[u8],
    target_root: &[u8],
    transitions: &[serde_json::Value],
) -> Result<Vec<Hop>, String> {
    if transitions.len() > MAX_TRANSITIONS {
        return Err("transitions".to_string());
    }
    let mut cur = image_root.to_vec();
    let mut hops = Vec::new();
    for (i, v) in transitions.iter().enumerate() {
        let opened = serde_json::from_value::<Transition>(v.clone())
            .ok()
            .and_then(|t| open(&t));
        let Some((before, after, hop)) = opened else {
            return Err(format!("transition {i}"));
        };
        if before != cur {
            return Err(format!("transition {i} root"));
        }
        cur = after;
        hops.push(hop);
    }
    if cur == target_root {
        Ok(hops)
    } else {
        Err("root".to_string())
    }
}

/// 訂正版に添える宣言の道（第5章 2.4。段2設計 4）：作品の C2PA署名のルート（SHA-256）から今のルートまでの最短の
/// 道を、確かめの通る宣言だけで幅優先に探す。同じルートなら空の列、道が無いか上限を超えれば `None`。
pub fn transition_path(
    from_root_sha256: &Hash,
    to_root: &CertDer,
    pool: &[Transition],
) -> Option<Vec<Transition>> {
    if sha256(to_root) == *from_root_sha256 {
        return Some(Vec::new());
    }
    let mut edges: HashMap<Hash, Vec<(CertDer, &Transition)>> = HashMap::new();
    for t in pool {
        if let Some((before, after, _)) = open(t) {
            edges.entry(sha256(&before)).or_default().push((after, t));
        }
    }
    let mut queue: VecDeque<(Hash, Vec<&Transition>)> =
        VecDeque::from([(*from_root_sha256, Vec::new())]);
    let mut seen: HashSet<Hash> = HashSet::from([*from_root_sha256]);
    while let Some((cur, path)) = queue.pop_front() {
        if path.len() >= MAX_TRANSITIONS {
            continue;
        }
        for (next, t) in edges.get(&cur).into_iter().flatten() {
            let mut p = path.clone();
            p.push(*t);
            if next == to_root {
                return Some(p.into_iter().cloned().collect());
            }
            let h = sha256(next);
            if seen.insert(h) {
                queue.push_back((h, p));
            }
        }
    }
    None
}
