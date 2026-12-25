// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 源の読み込み：`site/src/`（文言・頁の文・OpenACR・security・verify.js・css）、`reference/src/`（各国法・お知らせ・規約・VEX・許可範囲の文言）、
//! `dev/schemas/`（JSON Schema）、`site/reference/latest.json`（参照情報の版。有れば）、`site/src/scorecard.json`（有れば）。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;

use crate::{Result, LANGS};

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Text3 {
    pub ja: String,
    pub zh: String,
    pub en: String,
}

impl Text3 {
    pub fn get(&self, lang: &str) -> &str {
        match lang {
            "ja" => &self.ja,
            "zh" => &self.zh,
            _ => &self.en,
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct Law {
    pub country: String,
    pub area: String,
    #[serde(rename = "L")]
    pub l: String,
    pub summary: Text3,
    #[serde(default)]
    pub note: Option<Text3>,
    pub url: String,
    pub official: bool,
    pub checked_at: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Notice {
    pub id: String,
    pub date: String,
    pub kind: String,
    pub title: Text3,
    pub body: Text3,
    #[serde(default)]
    pub expires: Option<String>,
}

#[derive(Deserialize)]
struct Rows<T> {
    rows: Vec<T>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct TermsMeta {
    pub version: String,
    pub effective_date: String,
}

/// `site/src/security.yaml`（RFC 9116 の欄）。
#[derive(Clone, Debug, Deserialize)]
pub struct SecurityCfg {
    /// 指摘の電子メールアドレス（`mailto:` を付けずに）。未決の間は【未記入】の印。
    pub contact_email: String,
    /// RFC 3339。1年以内に保つ（四半期の手順で先へ送る）。
    pub expires: String,
    /// OpenPGP の鍵の URL（`/.well-known/openpgp-key.txt`）。
    pub encryption_url: String,
    pub preferred_languages: String,
}

/// Markdown（前書きと本文）。
#[derive(Clone, Debug, Default)]
pub struct Doc {
    pub front: BTreeMap<String, String>,
    pub body: String,
}

pub struct Sources {
    pub root: PathBuf,
    pub strings: BTreeMap<String, Text3>,
    /// 頁の名前 → 言語 → 文書。
    pub pages: BTreeMap<String, BTreeMap<String, Doc>>,
    pub laws: Vec<Law>,
    pub notices: Vec<Notice>,
    pub terms_meta: TermsMeta,
    pub terms: BTreeMap<String, Doc>,
    /// `reference/src/vex.json`（勧告がある時だけ置く。無ければ None。第11章 5.3。P-6 の段1設計 決め17）。
    pub vex: Option<Value>,
    /// 言語 → `scope.<言語>.md` の全文。
    pub scope_md: BTreeMap<String, String>,
    pub openacr: Value,
    pub openacr22: Value,
    pub catalog: Value,
    pub security: SecurityCfg,
    /// `site/src/security.txt.asc`：NRSD が security.txt の本文に付けた OpenPGP の電子署名（平文の署名の形。第8章 3.3 の表、
    /// RFC 9116 の 2.3。P-6 の段1設計 決め31）。無ければ None。
    pub security_signed: Option<String>,
    pub scorecard: Option<Value>,
    pub latest: Option<Value>,
    /// ファイル名 → JSON の文。
    pub schemas: BTreeMap<String, String>,
    pub verify_js: String,
    pub verify_ui_js: String,
    pub css: String,
    /// 本システムの ODRL の profile（Turtle。`site/src/ns/odrl-profile.ttl`。core-rights の段1設計 決め22）。
    pub odrl_profile: String,
    pub repo_url: String,
}

fn read(p: &Path) -> Result<String> {
    std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))
}

fn yaml<T: serde::de::DeserializeOwned>(p: &Path) -> Result<T> {
    serde_yaml::from_str(&read(p)?).map_err(|e| format!("{}: {e}", p.display()))
}

/// 前書き（`---`）を分ける。core-ref の parse_front_matter と同じ形。
pub fn front_matter(text: &str) -> Doc {
    let d = core_ref::bundle::parse_front_matter(text);
    Doc {
        front: d.front,
        body: d.body,
    }
}

impl Sources {
    pub fn load(root: &Path) -> Result<Sources> {
        let ss = root.join("site/src");
        let rs = root.join("reference/src");
        let strings: BTreeMap<String, Text3> = yaml(&ss.join("strings.yaml"))?;
        let mut pages: BTreeMap<String, BTreeMap<String, Doc>> = BTreeMap::new();
        for e in std::fs::read_dir(ss.join("pages")).map_err(|e| format!("site/src/pages: {e}"))? {
            let p = e.map_err(|e| e.to_string())?.path();
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            let Some(stem) = name.strip_suffix(".md") else {
                continue;
            };
            let Some((page, lang)) = stem.rsplit_once('.') else {
                continue;
            };
            if !LANGS.contains(&lang) {
                return Err(format!("site/src/pages/{name}: unknown language"));
            }
            pages
                .entry(page.to_string())
                .or_default()
                .insert(lang.to_string(), front_matter(&read(&p)?));
        }
        for (page, by_lang) in &pages {
            for l in LANGS {
                if !by_lang.contains_key(l) {
                    return Err(format!("site/src/pages/{page}.{l}.md is missing"));
                }
            }
        }
        let laws: Rows<Law> = yaml(&rs.join("laws.yaml"))?;
        let notices: Rows<Notice> = yaml(&rs.join("notices.yaml"))?;
        let terms_meta: TermsMeta = yaml(&rs.join("terms.yaml"))?;
        let mut terms = BTreeMap::new();
        let mut scope_md = BTreeMap::new();
        for l in LANGS {
            terms.insert(
                l.to_string(),
                front_matter(&read(&rs.join(format!("terms/{l}.md")))?),
            );
            scope_md.insert(
                l.to_string(),
                read(&rs.join(format!("texts/scope.{l}.md")))?,
            );
        }
        let vex_path = rs.join("vex.json");
        let vex: Option<Value> = if vex_path.exists() {
            Some(serde_json::from_str(&read(&vex_path)?).map_err(|e| format!("vex.json: {e}"))?)
        } else {
            None
        };
        let openacr: Value = yaml(&ss.join("openacr.yaml"))?;
        let openacr22: Value = yaml(&ss.join("openacr-wcag22.yaml"))?;
        let catalog: Value = yaml(&ss.join("wcag-catalog.yaml"))?;
        let security: SecurityCfg = yaml(&ss.join("security.yaml"))?;
        let signed_path = ss.join("security.txt.asc");
        let security_signed = if signed_path.exists() {
            Some(read(&signed_path)?)
        } else {
            None
        };
        let scorecard = match std::fs::read_to_string(ss.join("scorecard.json")) {
            Ok(t) => Some(serde_json::from_str(&t).map_err(|e| format!("scorecard.json: {e}"))?),
            Err(_) => None,
        };
        let latest = match std::fs::read_to_string(root.join("site/reference/latest.json")) {
            Ok(t) => Some(
                serde_json::from_str(&t).map_err(|e| format!("site/reference/latest.json: {e}"))?,
            ),
            Err(_) => None,
        };
        let mut schemas = BTreeMap::new();
        for e in
            std::fs::read_dir(root.join("dev/schemas")).map_err(|e| format!("dev/schemas: {e}"))?
        {
            let p = e.map_err(|e| e.to_string())?.path();
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            if name.ends_with(".json") {
                schemas.insert(name, read(&p)?);
            }
        }
        let repo_url = strings
            .get("repo.url")
            .map(|t| t.en.clone())
            .ok_or("strings.yaml: repo.url")?;
        Ok(Sources {
            root: root.to_path_buf(),
            strings,
            pages,
            laws: laws.rows,
            notices: notices.rows,
            terms_meta,
            terms,
            vex,
            scope_md,
            openacr,
            openacr22,
            catalog,
            security,
            security_signed,
            scorecard,
            latest,
            schemas,
            verify_js: read(&ss.join("verify/verify.js"))?,
            verify_ui_js: read(&ss.join("verify/ui.js"))?,
            css: read(&ss.join("style.css"))?,
            odrl_profile: read(&ss.join("ns/odrl-profile.ttl"))?,
            repo_url,
        })
    }

    /// 文言（無ければ鍵をそのまま。試験で全部の鍵が有ることを確かめる）。
    pub fn string(&self, key: &str, lang: &str) -> String {
        match self.strings.get(key) {
            Some(t) => t.get(lang).to_string(),
            None => format!("[{key}]"),
        }
    }

    pub fn page(&self, name: &str, lang: &str) -> Result<&Doc> {
        self.pages
            .get(name)
            .and_then(|m| m.get(lang))
            .ok_or_else(|| format!("site/src/pages/{name}.{lang}.md is missing"))
    }
}
