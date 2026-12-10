// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-221・B-229：包みの形（第8章 3.4、第1章 8.3）。各ファイルの読み方。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use core_common::error::Event;
use core_common::url::{
    HostPattern, PathKind, PathPattern, PlatformId, PlatformRule, Provider, TrackingRules,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::r#ref;

pub(crate) const SCHEMA_INDEX: &str = "nrsd.reference/1";
/// `index.json` の上限（第8章 3.4 の表の1）。
pub(crate) const INDEX_MAX: u64 = 64 * 1024;
/// 各ファイルの上限と既定の予算。
pub(crate) const FILE_MAX: u64 = 1024 * 1024;
/// 合計の上限。
pub(crate) const TOTAL_MAX: u64 = 16 * 1024 * 1024;
/// 期限から何日で窓口の案内の上端にも示すか（第8章 3.4 の表の5。`Store::reference_overdue`）。
/// 委任 `reference` の期限そのもの（120日）は書き手（app-operator）が決めて `Writer::write_bundle` に渡す。
pub(crate) const STALE_GRACE_DAYS: i64 = 30;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Text3 {
    pub ja: String,
    pub zh: String,
    pub en: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    pub path: String,
    pub size_raw: u64,
    pub size_zstd: u64,
    pub budget: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Correction {
    pub file: String,
    /// 誤りを含む最初の版。
    pub since: u32,
    /// 訂正した版（第8章 3.4。行は後の版の目録にも受け継ぐ。段1設計 決め20）。
    pub fixed: u32,
    pub reason: Text3,
}

/// `reference/<版>/index.json`。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Index {
    pub schema: String,
    pub version: u32,
    pub issued_at: String,
    pub files: Vec<FileEntry>,
    pub corrections: Vec<Correction>,
    #[serde(default)]
    pub attestation: Option<String>,
}

impl Index {
    pub(crate) fn total_raw(&self) -> u64 {
        self.files.iter().map(|f| f.size_raw).sum()
    }
    pub fn entry(&self, path: &str) -> Option<&FileEntry> {
        self.files.iter().find(|f| f.path == path)
    }
}

/// ファイルの名前から schema の名前（第1章 8.3）。Markdown は None。
pub fn schema_id_of(path: &str) -> Option<String> {
    if path.starts_with("rdap-bootstrap/") && path.ends_with(".json") {
        return Some("nrsd.ref.rdap-bootstrap/1".to_string());
    }
    let stem = path.strip_suffix(".json")?;
    if stem.contains('/') {
        return None;
    }
    Some(format!("nrsd.ref.{}/1", stem.replace('-', "_")))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Window {
    pub url: Option<String>,
    pub method: String,
    pub jp_art22: bool,
    #[serde(default)]
    pub notes: Option<String>,
    /// 申出の法の国（ISO 3166-1 の2字。第7章 2.1。ひな形の種類と期限の表の国を決める）。
    #[serde(default)]
    pub country: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Windows {
    pub copyright: Option<Window>,
    /// 第22条の方法による窓口（日本の法に基づく申出。第7章 2.1）。任意。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copyright_jp: Option<Window>,
    pub portrait: Option<Window>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathEntry {
    pub kind: String,
    pub glob: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestUrl {
    pub url: String,
    pub kind: String,
}

/// `platforms.json` の1行（第7章 2.1）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlatformRow {
    pub id: String,
    pub name: Text3,
    pub hosts: Vec<String>,
    pub paths: Vec<PathEntry>,
    pub profile_limit: Option<u32>,
    pub c2pa_survives: Option<bool>,
    pub windows: Windows,
    pub sources: Vec<String>,
    pub checked_at: String,
    pub tests: Vec<TestUrl>,
}

impl PlatformRow {
    /// 判定に要る部分だけ（core-common B-007）。
    pub fn rule(&self) -> PlatformRule {
        PlatformRule {
            id: PlatformId(self.id.clone()),
            hosts: self.hosts.iter().map(|h| HostPattern(h.clone())).collect(),
            paths: self
                .paths
                .iter()
                .map(|p| PathPattern {
                    kind: if p.kind == "post" {
                        PathKind::Post
                    } else {
                        PathKind::Profile
                    },
                    glob: p.glob.clone(),
                })
                .collect(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notice {
    pub id: String,
    pub date: String,
    pub kind: String,
    pub title: Text3,
    pub body: Text3,
    pub expires: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Terms {
    pub schema: String,
    pub version: String,
    pub effective_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TsaEntry {
    pub id: String,
    pub name: String,
    pub url: String,
    pub roots: Vec<String>,
    pub kind: String,
    pub auth: String,
    pub order: u32,
    /// 退役した行（第3章 4。2026-10-11）。新しい要求には使わず、過去の時刻証明の検証にだけ使う。
    #[serde(default)]
    pub retired: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Relay {
    pub url: String,
    pub region: String,
    pub operator: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Deadline {
    pub id: String,
    pub country: String,
    pub venue_kind: String,
    pub trigger: String,
    pub days: u32,
    pub unit: String,
    pub basis: String,
    pub text: Text3,
    /// 真なら第22条の方法による窓口から申し出た起点にだけ当てる（第7章 6.3。段1設計 決め19）。
    #[serde(default)]
    pub jp_art22: bool,
    /// `copyright`・`portrait`。無ければ両方（第7章 6.3。段1設計 決め19）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Law {
    pub country: String,
    pub area: String,
    #[serde(rename = "L")]
    pub l: String,
    pub summary: Text3,
    pub note: Option<Text3>,
    pub url: String,
    pub official: bool,
    pub checked_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MinimumVersion {
    pub schema: String,
    pub app: String,
    pub reason: Text3,
    pub date: String,
    /// 「確かめる」頁（`site/<言語>/verify.html`）の SHA-256（第8章 3.3・3.4。2026-10-10 に足した。無い版もある）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verify_page_sha256: Option<Text3>,
}

/// Markdown（前書きと本文）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    pub front: BTreeMap<String, String>,
    pub body: String,
}

/// YAML の前書き（`---` で囲んだ `key: value` の行）を分ける。
pub fn parse_front_matter(text: &str) -> Document {
    let mut front = BTreeMap::new();
    let t = text.strip_prefix('\u{feff}').unwrap_or(text);
    if let Some(rest) = t.strip_prefix("---\n") {
        if let Some(end) = rest.find("\n---\n") {
            for line in rest[..end].lines() {
                if let Some((k, v)) = line.split_once(':') {
                    let v = v.trim().trim_matches('"').trim_matches('\'');
                    front.insert(k.trim().to_string(), v.to_string());
                }
            }
            return Document {
                front,
                body: rest[end + 5..].to_string(),
            };
        }
    }
    Document {
        front,
        body: t.to_string(),
    }
}

#[derive(Deserialize)]
struct Rows<T> {
    rows: Vec<T>,
}

/// 手元に置いた1つの版の包み（展開済み）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefBundle {
    pub index: Index,
    pub dir: PathBuf,
}

impl RefBundle {
    pub fn open(dir: &Path) -> Result<RefBundle, Event> {
        let text = std::fs::read_to_string(dir.join("index.json")).map_err(|_| r#ref(10))?;
        let index: Index = serde_json::from_str(&text).map_err(|_| r#ref(10))?;
        if index.schema != SCHEMA_INDEX {
            return Err(r#ref(10));
        }
        Ok(RefBundle {
            index,
            dir: dir.to_path_buf(),
        })
    }
    pub fn version(&self) -> u32 {
        self.index.version
    }
    pub fn has(&self, path: &str) -> bool {
        self.index.entry(path).is_some() && self.dir.join(path).is_file()
    }
    /// 展開した物。無ければ圧縮の原本（`<path>.zst`）を展開して返す。
    pub fn read(&self, path: &str) -> Option<Vec<u8>> {
        let entry = self.index.entry(path)?;
        if let Ok(b) = std::fs::read(self.dir.join(path)) {
            return Some(b);
        }
        let zst = std::fs::read(self.dir.join(format!("{path}.zst"))).ok()?;
        zstd::bulk::decompress(&zst, (entry.size_raw as usize).max(1)).ok()
    }
    pub fn read_json(&self, path: &str) -> Option<Value> {
        serde_json::from_slice(&self.read(path)?).ok()
    }
    fn table<T: DeserializeOwned>(&self, path: &str) -> Vec<T> {
        self.read(path)
            .and_then(|b| serde_json::from_slice::<Rows<T>>(&b).ok())
            .map(|r| r.rows)
            .unwrap_or_default()
    }
    pub fn platforms(&self) -> Vec<PlatformRow> {
        self.table("platforms.json")
    }
    /// core-common の判定に渡す表（B-007）。
    pub fn platform_rules(&self) -> Vec<PlatformRule> {
        self.platforms().iter().map(PlatformRow::rule).collect()
    }
    pub fn notices(&self) -> Vec<Notice> {
        self.table("notices.json")
    }
    pub fn tsa(&self) -> Vec<TsaEntry> {
        let mut v: Vec<TsaEntry> = self.table("tsa.json");
        v.sort_by_key(|t| t.order);
        v
    }
    pub fn relays(&self) -> Vec<Relay> {
        self.table("relays.json")
    }
    pub fn deadlines(&self) -> Vec<Deadline> {
        self.table("deadlines.json")
    }
    pub fn laws(&self) -> Vec<Law> {
        self.table("laws.json")
    }
    pub fn holidays(&self) -> BTreeMap<String, Vec<String>> {
        #[derive(Deserialize)]
        struct H {
            countries: BTreeMap<String, Vec<String>>,
        }
        self.read("holidays.json")
            .and_then(|b| serde_json::from_slice::<H>(&b).ok())
            .map(|h| h.countries)
            .unwrap_or_default()
    }
    pub fn minimum_version(&self) -> Option<MinimumVersion> {
        serde_json::from_slice(&self.read("minimum-version.json")?).ok()
    }
    pub fn terms(&self) -> Option<Terms> {
        serde_json::from_slice(&self.read("terms.json")?).ok()
    }
    /// ClearURLs の形から core-common の `TrackingRules` へ。
    pub fn clearurls(&self) -> Option<TrackingRules> {
        #[derive(Deserialize)]
        struct P {
            #[serde(rename = "urlPattern")]
            url_pattern: String,
            #[serde(default)]
            rules: Vec<String>,
            #[serde(default, rename = "rawRules")]
            raw_rules: Vec<String>,
            #[serde(default)]
            exceptions: Vec<String>,
        }
        #[derive(Deserialize)]
        struct C {
            providers: BTreeMap<String, P>,
        }
        let c: C = serde_json::from_slice(&self.read("clearurls.json")?).ok()?;
        Some(TrackingRules {
            providers: c
                .providers
                .into_values()
                .map(|p| Provider {
                    url_pattern: p.url_pattern,
                    rules: p.rules,
                    raw_rules: p.raw_rules,
                    exceptions: p.exceptions,
                })
                .collect(),
        })
    }
    /// `dns`・`ipv4`・`ipv6`・`asn`・`object-tags`。
    pub fn rdap_bootstrap(&self, name: &str) -> Option<Value> {
        self.read_json(&format!("rdap-bootstrap/{name}.json"))
    }
    pub fn vex(&self) -> Option<Value> {
        self.read_json("vex.json")
    }
    pub fn document(&self, path: &str) -> Option<Document> {
        let b = self.read(path)?;
        Some(parse_front_matter(&String::from_utf8_lossy(&b)))
    }
    /// `templates/<種類>.<言語>.md`（第7章 3.3）。
    pub fn template(&self, kind: &str, lang: &str) -> Option<Document> {
        self.document(&format!("templates/{kind}.{lang}.md"))
    }
    /// `texts/<名前>.<言語>.md`（第5章 4）。
    pub fn text(&self, name: &str, lang: &str) -> Option<Document> {
        self.document(&format!("texts/{name}.{lang}.md"))
    }
    pub fn terms_text(&self, lang: &str) -> Option<Document> {
        self.document(&format!("terms/{lang}.md"))
    }
}
