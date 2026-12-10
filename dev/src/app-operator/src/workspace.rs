// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 公開リポジトリの手元の写し（第1章 19、段1設計 2）。原稿は `reference/src/`、出力は `site/`。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use core_common::error::Event;
use core_ref::bundle::schema_id_of;
use serde_json::Value;

use crate::{r#ref, SITE_DIR, SRC_DIR};

/// 表の原稿（1表1ファイル。`<名前>.yaml` → 包みの `<名前>.json`）。
pub const TABLES: &[&str] = &[
    "platforms",
    "notices",
    "laws",
    "deadlines",
    "tsa",
    "relays",
    "holidays",
    "minimum-version",
    "terms",
];
/// そのままの形式で置く JSON。
pub const RAW_JSON: &[&str] = &["clearurls.json", "vex.json"];
/// Markdown の置き場。
pub const MD_DIRS: &[&str] = &["templates", "texts", "terms"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sources {
    /// 包みに入れる (path, 中身)。表は JSON にしてある。
    pub files: Vec<(String, Vec<u8>)>,
    /// 表（名前 → JSON）。
    pub tables: BTreeMap<String, Value>,
    /// Markdown（相対パス, 本文）。
    pub documents: Vec<(String, String)>,
}

#[derive(Debug)]
pub struct Workspace {
    clone: PathBuf,
}

impl Workspace {
    /// `reference/src/` が無ければ REF-014。
    pub fn open(clone: &Path) -> Result<Workspace, Event> {
        if !clone.join(SRC_DIR).is_dir() {
            return Err(r#ref(14));
        }
        Ok(Workspace {
            clone: clone.to_path_buf(),
        })
    }

    /// 原稿と出力の場所を作って開く（新しい写し、試験）。
    pub fn init(clone: &Path) -> Result<Workspace, Event> {
        for d in [clone.join(SRC_DIR), clone.join(SITE_DIR)] {
            std::fs::create_dir_all(d).map_err(|_| r#ref(14))?;
        }
        Self::open(clone)
    }

    pub fn root(&self) -> &Path {
        &self.clone
    }
    pub fn src(&self) -> PathBuf {
        self.clone.join(SRC_DIR)
    }
    /// 原稿の下のファイル（段1設計 決め22）。成分が全部ふつうの名前の相対パスだけを受け、空・絶対・`..`・`.`・接頭は
    /// REF-013（画面と CLI から受けた名前で原稿の外に書かない）。
    pub fn src_file(&self, rel: &str) -> Result<PathBuf, Event> {
        let p = Path::new(rel);
        let normal = p
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)));
        if rel.is_empty() || !normal {
            return Err(r#ref(13));
        }
        Ok(self.src().join(p))
    }
    pub fn site(&self) -> PathBuf {
        self.clone.join(SITE_DIR)
    }
    pub fn tuf_dir(&self) -> PathBuf {
        self.site().join("tuf")
    }
    pub fn reference_dir(&self) -> PathBuf {
        self.site().join("reference")
    }
    pub fn update_dir(&self) -> PathBuf {
        self.site().join("update")
    }

    /// 原稿を読む。知らないファイルがあれば REF-013（`validate` が場所を示す）。
    pub fn sources(&self) -> Result<Sources, Event> {
        let src = self.src();
        let mut out = Sources::default();
        for rel in list_files(&src) {
            match classify(&rel) {
                Kind::Table(stem) => {
                    let bytes = std::fs::read(src.join(&rel)).map_err(|_| r#ref(13))?;
                    let json = yaml_to_json(&bytes, &stem)?;
                    out.files.push((
                        format!("{stem}.json"),
                        serde_json::to_vec_pretty(&json).map_err(|_| r#ref(13))?,
                    ));
                    out.tables.insert(stem, json);
                }
                Kind::Raw => {
                    out.files.push((
                        rel.clone(),
                        std::fs::read(src.join(&rel)).map_err(|_| r#ref(13))?,
                    ));
                }
                Kind::Markdown => {
                    let text = std::fs::read_to_string(src.join(&rel)).map_err(|_| r#ref(13))?;
                    out.files.push((rel.clone(), text.as_bytes().to_vec()));
                    out.documents.push((rel, text));
                }
                Kind::Skip => {}
                Kind::Unknown => {
                    tracing::warn!(file = %rel, "unknown source file");
                    return Err(r#ref(13));
                }
            }
        }
        out.files.sort();
        Ok(out)
    }
}

pub(crate) enum Kind {
    Table(String),
    Raw,
    Markdown,
    Skip,
    Unknown,
}

pub(crate) fn classify(rel: &str) -> Kind {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    if name.starts_with('.') || name.eq_ignore_ascii_case("README.md") {
        return Kind::Skip;
    }
    if !rel.contains('/') {
        if let Some(stem) = rel.strip_suffix(".yaml") {
            if TABLES.contains(&stem) {
                return Kind::Table(stem.to_string());
            }
            return Kind::Unknown;
        }
        if RAW_JSON.contains(&rel) {
            return Kind::Raw;
        }
        return Kind::Unknown;
    }
    if rel.starts_with("rdap-bootstrap/") && rel.ends_with(".json") && rel.matches('/').count() == 1
    {
        return Kind::Raw;
    }
    if rel.ends_with(".md") && MD_DIRS.iter().any(|d| rel.starts_with(&format!("{d}/"))) {
        return Kind::Markdown;
    }
    Kind::Unknown
}

/// YAML を包みの JSON に。`schema` が無ければファイル名から補う（core-ref の `schema_id_of`）。
pub fn yaml_to_json(bytes: &[u8], stem: &str) -> Result<Value, Event> {
    let y: serde_yaml::Value = serde_yaml::from_slice(bytes).map_err(|_| r#ref(13))?;
    let mut v: Value = serde_json::to_value(y).map_err(|_| r#ref(13))?;
    if let Value::Object(m) = &mut v {
        if !m.contains_key("schema") {
            if let Some(id) = schema_id_of(&format!("{stem}.json")) {
                m.shift_insert(0, "schema".to_string(), Value::String(id));
            }
        }
    } else {
        return Err(r#ref(13));
    }
    Ok(v)
}

/// 相対パス（`/` 区切り）を並べ替えて返す。
pub fn list_files(dir: &Path) -> Vec<String> {
    fn walk(base: &Path, d: &Path, out: &mut Vec<String>) {
        if let Ok(rd) = std::fs::read_dir(d) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(base, &p, out);
                } else if let Ok(rel) = p.strip_prefix(base) {
                    out.push(rel.to_string_lossy().replace('\\', "/"));
                }
            }
        }
    }
    let mut v = Vec::new();
    walk(dir, dir, &mut v);
    v.sort();
    v
}

/// `reference/src` を持つ最も近い親（リポジトリの根）。無ければ REF-014。
pub fn find_repo_root(start: &Path) -> Result<PathBuf, Event> {
    let mut d = Some(start);
    while let Some(p) = d {
        if p.join(SRC_DIR).is_dir() {
            return Ok(p.to_path_buf());
        }
        d = p.parent();
    }
    Err(r#ref(14))
}
