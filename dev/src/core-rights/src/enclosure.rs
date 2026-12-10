// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-121・B-126：同封文書の生成・再生成・訂正版（第5章 2.4、3、4。段1設計 5〜10）。

use std::collections::BTreeMap;

use core_common::error::Event;
use core_common::ids::{NoticeCode, WorkId};
use core_common::text::fill;
use core_common::Hash;
use core_ref::bundle::Correction;
use core_ref::RefBundle;
use core_store::jws::{Jws, RecordSigner};
use uuid::Uuid;

use crate::scope::PermittedScope;
use crate::texts::{self, crlf, TextFile};
use crate::{inp, odrl, BASE_URL, LANGS};
use core_store::transition::Transition;

pub const README: &str = "00_RIGHTS_README.txt";
pub const ODRL_FILE: &str = "00_RIGHTS.json";
pub const PREFIX: &str = "00_RIGHTS";

/// 訂正版の名（第5章 2.4・3.4：作った時の参照情報の版ごと。前の訂正版を上書きしない。署名は名に `.sig` を足した
/// ファイル。段1設計 決め20）。確かめ（verify.rs、公開ページ）は `00_RIGHTS_ERRATA` で始まる `.txt` を全部見る。
pub fn errata_name(version: u32) -> String {
    format!("00_RIGHTS_ERRATA_{version}.txt")
}

/// 参照情報の訂正の行が作品に効くか（第5章 2.4：誤りを含む版から訂正の前の版までで書き出し、その文言のファイルを
/// 使った作品。段1設計 決め19）。`used` は作品データの `text_file_hashes`（使った原稿のパス（`texts::text_path` の形）
/// と SHA-256）。
pub fn errata_applies(work_ref_version: u32, used: &[(String, String)], c: &Correction) -> bool {
    c.since <= work_ref_version
        && work_ref_version < c.fixed
        && used.iter().any(|(path, _)| *path == c.file)
}
/// 言語の区切り（段1設計 5）。
const SEPARATOR: &str = "\n\n----------\n\n";

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Party {
    pub handle: String,
    /// 表示の形（`NRSD-…`）。
    pub notice_code: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Holder {
    pub handle: String,
    pub notice_code: NoticeCode,
    pub accounts: Vec<url::Url>,
    /// 承認を受けた者の出力の主たる権利者。
    pub grantor: Option<Party>,
    pub co_rights_holder: Option<Party>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnclosureFile {
    pub name: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Enclosure {
    pub files: Vec<EnclosureFile>,
    /// 名前と SHA-256（マニフェストの `jp.nrsd.rights` へ。DD-5-4）。
    pub hashes: Vec<(String, Hash)>,
    /// 使った文言のファイル（第5章 4 の固定と再現）。
    pub text_file_hashes: Vec<(String, Hash)>,
    pub ref_version: u32,
    pub scope_version: u32,
}

/// 作品データの `rights` から再生成に要る欄（段1設計 9）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RightsRecord {
    pub scope: PermittedScope,
    pub countries: Vec<String>,
    pub holder: Holder,
    pub batch_id: Uuid,
    pub work_ids: Vec<WorkId>,
    pub ref_version: u32,
    pub enclosure_hashes: Vec<(String, Hash)>,
}

impl RightsRecord {
    /// `00_RIGHTS_<国>.txt` の名前から国を取り出す。
    pub fn countries_of(hashes: &[(String, Hash)]) -> Vec<String> {
        hashes
            .iter()
            .filter_map(|(n, _)| {
                n.strip_prefix("00_RIGHTS_")
                    .and_then(|r| r.strip_suffix(".txt"))
                    .filter(|c| *c != "README" && !c.starts_with("ERRATA"))
                    .map(|c| c.to_string())
            })
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Regenerated {
    pub enclosure: Enclosure,
    /// 記録のハッシュと違った名前（第5章 4：当時の版のまま再び作れるはず。違えば利用者に示す）。
    pub differs: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Errata {
    /// 訂正版の名（`errata_name(新しい包みの版)`）。署名は名に `.sig` を足したファイル。
    pub name: String,
    /// 訂正版の中身（CRLF）。
    pub text: Vec<u8>,
    /// 署名のファイルの中身（JWS detached の JSON。作り直しを経た時は `transitions` も）。
    pub sig: Vec<u8>,
    pub changed: Vec<String>,
}

/// 訂正版の署名のファイル（訂正版の名に `.sig`）の形（第5章 3.4。段2設計 5）：JWS の `protected`・`signature` と、画像のルートから
/// 署名のルートまでの作り直しの宣言の列（RFC 7515 7.2.1 の、定めの無い member。空なら書かない）。
#[derive(serde::Serialize)]
pub(crate) struct ErrataSig {
    #[serde(flatten)]
    pub jws: Jws,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub transitions: Vec<Transition>,
}

/// 確かめる側の読み：`transitions` が配列でなければ `.sig` ごと読めない（理由 `signature`）。要素はたどる時に
/// 1つずつ確かめる（壊れた要素は `transition <番号>`。公開ページの JS と同じ理由。実装の監査 I1）。
#[derive(serde::Deserialize)]
pub(crate) struct ErrataSigIn {
    #[serde(flatten)]
    pub jws: Jws,
    #[serde(default)]
    pub transitions: Vec<serde_json::Value>,
}

pub struct EnclosureBuilder;

fn country_ok(c: &str) -> bool {
    c.len() == 2 && c.bytes().all(|b| b.is_ascii_uppercase())
}

/// 差し込みの値（第5章 4。無い物は行を落とす）。
fn values(holder: &Holder, scope_text: &str, lang: &str) -> BTreeMap<String, Option<String>> {
    let mut v = BTreeMap::new();
    v.insert("handle".to_string(), Some(holder.handle.clone()));
    let accounts: Vec<String> = holder.accounts.iter().map(|u| u.to_string()).collect();
    v.insert(
        "account".to_string(),
        (!accounts.is_empty()).then(|| accounts.join("、")),
    );
    v.insert("scope".to_string(), Some(scope_text.to_string()));
    v.insert("url".to_string(), Some(format!("{BASE_URL}{lang}/rights/")));
    v.insert(
        "coholder".to_string(),
        holder.co_rights_holder.as_ref().map(|p| p.handle.clone()),
    );
    v.insert(
        "grantor".to_string(),
        holder.grantor.as_ref().map(|p| p.handle.clone()),
    );
    v
}

/// `{scope}`：選んだ P・A の名前と説明、常に含む条件（段1設計 3）。
pub fn scope_text(scope: &PermittedScope, scope_doc: &TextFile) -> String {
    let secs = texts::sections(&scope_doc.doc.body);
    let mut lines = Vec::new();
    for key in scope.selected_keys() {
        if let Some(s) = secs.get(key) {
            let (name, body) = texts::name_and_body(s);
            lines.push(format!("{key} {name}"));
            if !body.is_empty() {
                lines.push(body);
            }
        }
    }
    for key in PermittedScope::always_included() {
        if let Some(s) = secs.get(key) {
            lines.push(s.trim().to_string());
        }
    }
    lines.join("\n")
}

impl EnclosureBuilder {
    /// B-121。`countries` は ISO 3166-1 の2字（第5章 3.8、5）。
    pub fn build(
        scope: &PermittedScope,
        countries: &[String],
        holder: &Holder,
        batch_id: &Uuid,
        work_ids: &[WorkId],
        bundle: &RefBundle,
    ) -> Result<Enclosure, Event> {
        for c in countries {
            if !country_ok(c) {
                return Err(inp(14));
            }
        }
        let mut used: Vec<TextFile> = Vec::new();
        let mut scope_docs: BTreeMap<&str, TextFile> = BTreeMap::new();
        for lang in LANGS {
            scope_docs.insert(lang, texts::load(bundle, "scope", lang)?);
        }
        let scope_version = texts::version_of(&scope_docs["ja"].doc);

        // 共通部：ja・zh・en を1ファイルに。
        let mut parts = Vec::new();
        for lang in LANGS {
            let common = texts::load(bundle, "common", lang)?;
            let st = scope_text(scope, &scope_docs[lang]);
            let filled = fill(&common.doc.body, &values(holder, &st, lang));
            parts.push(filled.text.trim_end().to_string());
            used.push(common);
        }
        let mut files = vec![EnclosureFile {
            name: README.to_string(),
            bytes: crlf(&(parts.join(SEPARATOR) + "\n")).into_bytes(),
        }];

        // 国別部：en 以外を先に、en を最後に（段1設計 5）。
        for c in countries {
            let name = format!("country.{c}");
            let mut langs: Vec<&str> = LANGS
                .iter()
                .copied()
                .filter(|l| *l != "en" && texts::exists(bundle, &name, l))
                .collect();
            if texts::exists(bundle, &name, "en") {
                langs.push("en");
            }
            if langs.is_empty() {
                let mut e = crate::r#ref(12);
                e.args
                    .push(core_common::error::Arg::Text(texts::text_path(&name, "*")));
                return Err(e);
            }
            let mut parts = Vec::new();
            for lang in langs {
                let doc = texts::load(bundle, &name, lang)?;
                let st = scope_text(scope, &scope_docs[lang]);
                let filled = fill(&doc.doc.body, &values(holder, &st, lang));
                parts.push(filled.text.trim_end().to_string());
                used.push(doc);
            }
            files.push(EnclosureFile {
                name: format!("00_RIGHTS_{c}.txt"),
                bytes: crlf(&(parts.join(SEPARATOR) + "\n")).into_bytes(),
            });
        }

        let offer = odrl::offer(scope, batch_id, holder, work_ids);
        files.push(EnclosureFile {
            name: ODRL_FILE.to_string(),
            bytes: odrl::render(&offer).into_bytes(),
        });
        for (_, d) in scope_docs {
            used.push(d);
        }

        let hashes = files
            .iter()
            .map(|f| (f.name.clone(), core_common::hash::sha256(&f.bytes)))
            .collect();
        let mut text_file_hashes: Vec<(String, Hash)> =
            used.into_iter().map(|t| (t.path, t.sha256)).collect();
        text_file_hashes.sort();
        text_file_hashes.dedup();
        Ok(Enclosure {
            files,
            hashes,
            text_file_hashes,
            ref_version: bundle.version(),
            scope_version,
        })
    }

    /// B-126：当時の版（`pinned`）で作り直し、記録のハッシュと突き合わせる（段1設計 9）。
    pub fn regenerate(record: &RightsRecord, pinned: &RefBundle) -> Result<Regenerated, Event> {
        let enclosure = Self::build(
            &record.scope,
            &record.countries,
            &record.holder,
            &record.batch_id,
            &record.work_ids,
            pinned,
        )?;
        let differs = enclosure
            .hashes
            .iter()
            .filter(|(n, h)| {
                record
                    .enclosure_hashes
                    .iter()
                    .find(|(rn, _)| rn == n)
                    .is_none_or(|(_, rh)| rh != h)
            })
            .map(|(n, _)| n.clone())
            .collect();
        Ok(Regenerated { enclosure, differs })
    }

    /// B-126：訂正版（第5章 2.4、3.4。段1設計 10）。変わった同封ファイルが無ければ `None`。`transitions` は作品の
    /// C2PA署名のルートから `signer` のルートまでの作り直しの宣言（`transition_path` の戻り。無ければ空）。
    pub fn errata(
        record: &RightsRecord,
        old: &RefBundle,
        new: &RefBundle,
        corrections: &[Correction],
        signer: &dyn RecordSigner,
        transitions: &[Transition],
    ) -> Result<Option<Errata>, Event> {
        let before = Self::regenerate(record, old)?.enclosure;
        let after = Self::build(
            &record.scope,
            &record.countries,
            &record.holder,
            &record.batch_id,
            &record.work_ids,
            new,
        )?;
        let mut out = String::new();
        out.push_str("c2pa4cosplayer errata\n");
        out.push_str(&format!(
            "reference: {} -> {}\n",
            old.version(),
            new.version()
        ));
        // 当てはまる訂正の理由を全部（訂正の版・ファイルの順。段1設計 決め20：作品ごとに1回に1つ）
        let mut rows: Vec<&Correction> = corrections.iter().collect();
        rows.sort_by(|a, b| (a.fixed, &a.file).cmp(&(b.fixed, &b.file)));
        for c in rows {
            out.push_str(&format!(
                "reason: {} / {} / {}\n",
                c.reason.ja, c.reason.zh, c.reason.en
            ));
        }
        let mut changed = Vec::new();
        for f in &after.files {
            let Some(o) = before.files.iter().find(|b| b.name == f.name) else {
                continue;
            };
            if o.bytes == f.bytes {
                continue;
            }
            changed.push(f.name.clone());
            out.push('\n');
            out.push_str(&format!("file: {}\n", f.name));
            out.push_str(&format!(
                "original-sha256: {}\n",
                core_common::hash::hex(&core_common::hash::sha256(&o.bytes))
            ));
            out.push_str(&format!(
                "corrected-sha256: {}\n",
                core_common::hash::hex(&core_common::hash::sha256(&f.bytes))
            ));
            let a = String::from_utf8_lossy(&o.bytes);
            let b = String::from_utf8_lossy(&f.bytes);
            for l in line_diff(&a, &b) {
                out.push_str(&l);
                out.push('\n');
            }
        }
        if changed.is_empty() {
            return Ok(None);
        }
        let text = crlf(&out).into_bytes();
        let jws: Jws = signer.sign(&text)?;
        let sig = serde_json::to_vec_pretty(&ErrataSig {
            jws,
            transitions: transitions.to_vec(),
        })
        .expect("jws");
        Ok(Some(Errata {
            name: errata_name(new.version()),
            text,
            sig,
            changed,
        }))
    }
}

/// 行の差分（LCS）。` ` 同じ、`-` 元、`+` 訂正。
pub fn line_diff(a: &str, b: &str) -> Vec<String> {
    let al: Vec<&str> = a.lines().collect();
    let bl: Vec<&str> = b.lines().collect();
    let (n, m) = (al.len(), bl.len());
    let mut dp = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if al[i] == bl[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::new();
    while i < n && j < m {
        if al[i] == bl[j] {
            out.push(format!(" {}", al[i]));
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            out.push(format!("-{}", al[i]));
            i += 1;
        } else {
            out.push(format!("+{}", bl[j]));
            j += 1;
        }
    }
    while i < n {
        out.push(format!("-{}", al[i]));
        i += 1;
    }
    while j < m {
        out.push(format!("+{}", bl[j]));
        j += 1;
    }
    out
}

/// 訂正版の本文の読み（確かめ側。段1設計 11）。
pub struct ErrataHeader {
    pub originals: Vec<(String, String)>,
    pub corrected: Vec<(String, String)>,
}

pub fn parse_errata(text: &str) -> ErrataHeader {
    let mut originals = Vec::new();
    let mut corrected = Vec::new();
    let mut file = String::new();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if let Some(f) = line.strip_prefix("file: ") {
            file = f.trim().to_string();
        } else if let Some(h) = line.strip_prefix("original-sha256: ") {
            originals.push((file.clone(), h.trim().to_string()));
        } else if let Some(h) = line.strip_prefix("corrected-sha256: ") {
            corrected.push((file.clone(), h.trim().to_string()));
        }
    }
    ErrataHeader {
        originals,
        corrected,
    }
}
