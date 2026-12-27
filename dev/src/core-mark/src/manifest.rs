// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 素材の目録（第11章 6）。`REUSE.toml` の `[[annotations]]` のうち `nrsd-kind` を持つ表。ビルドの時に実行物へ埋める（段1設計 4）。

use serde::Deserialize;

pub(crate) const REUSE_TOML: &str =
    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../REUSE.toml"));
/// REUSE.toml の schema の版（REUSE Specification 3.3）。
pub(crate) const REUSE_VERSION: u64 = 1;
const ASSETS_PREFIX: &str = "assets/";

#[derive(Deserialize)]
struct Reuse {
    version: u64,
    #[serde(default)]
    annotations: Vec<Annotation>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum OneOrMany {
    One(String),
    Many(Vec<String>),
}

impl OneOrMany {
    fn first(&self) -> Option<&str> {
        match self {
            OneOrMany::One(s) => Some(s),
            OneOrMany::Many(v) => v.first().map(String::as_str),
        }
    }
    fn joined(&self) -> String {
        match self {
            OneOrMany::One(s) => s.clone(),
            OneOrMany::Many(v) => v.join(" AND "),
        }
    }
}

#[derive(Deserialize)]
struct Annotation {
    path: OneOrMany,
    #[serde(rename = "SPDX-License-Identifier")]
    license: Option<OneOrMany>,
    #[serde(rename = "nrsd-kind")]
    kind: Option<String>,
    #[serde(rename = "nrsd-name")]
    name: Option<String>,
    #[serde(rename = "nrsd-target")]
    target: Option<String>,
    #[serde(rename = "nrsd-source")]
    source: Option<String>,
    #[serde(rename = "nrsd-version")]
    version: Option<String>,
    #[serde(rename = "nrsd-sha256")]
    sha256: Option<String>,
    #[serde(rename = "nrsd-sha256-content")]
    sha256_content: Option<String>,
    #[serde(rename = "nrsd-size")]
    size: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub version: u64,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub name: String,
    pub kind: String,
    pub target: Option<String>,
    /// `assets/` からの相対（REUSE.toml の `path` の最初の要素から接頭辞を除いたもの）。
    pub path: String,
    pub source: String,
    pub version: String,
    pub sha256: String,
    /// 署名し直す macOS のランタイムの、署名の区画を除いた中身の SHA-256（第11章 DD-11-14。段1設計 決め26）。
    pub sha256_content: Option<String>,
    pub size: Option<u64>,
    /// SPDX の式（`SPDX-License-Identifier`）。
    pub license: String,
}

impl Manifest {
    pub fn embedded() -> Manifest {
        Manifest::parse(REUSE_TOML).expect("REUSE.toml")
    }

    /// `nrsd-kind` を持つ表だけを素材とし、必要な鍵が欠けていれば誤りにする。
    pub fn parse(text: &str) -> Result<Manifest, String> {
        let r: Reuse = toml::from_str(text).map_err(|e| e.to_string())?;
        if r.version != REUSE_VERSION {
            return Err(format!("REUSE.toml version {}", r.version));
        }
        let mut items = Vec::new();
        for a in r.annotations {
            let Some(kind) = a.kind else { continue };
            let first = a.path.first().unwrap_or_default();
            let path = first
                .strip_prefix(ASSETS_PREFIX)
                .ok_or_else(|| format!("asset path outside assets/: {first}"))?
                .to_string();
            let need =
                |v: Option<String>, key: &str| v.ok_or_else(|| format!("{first}: missing {key}"));
            items.push(Item {
                name: need(a.name, "nrsd-name")?,
                kind,
                target: a.target,
                path,
                source: need(a.source, "nrsd-source")?,
                version: need(a.version, "nrsd-version")?,
                sha256: need(a.sha256, "nrsd-sha256")?.to_ascii_lowercase(),
                sha256_content: a.sha256_content.map(|s| s.to_ascii_lowercase()),
                size: a.size,
                license: a
                    .license
                    .map(|l| l.joined())
                    .ok_or_else(|| format!("{first}: missing SPDX-License-Identifier"))?,
            });
        }
        Ok(Manifest {
            version: r.version,
            items,
        })
    }

    pub fn model(&self, name: &str) -> Option<&Item> {
        self.items
            .iter()
            .find(|i| i.kind == "model" && i.name == name)
    }
    pub fn runtime(&self, target: &str) -> Option<&Item> {
        self.items
            .iter()
            .find(|i| i.kind == "runtime" && i.target.as_deref() == Some(target))
    }
}

/// 今の OS と CPU の target triple（第11章 3.1 の4つ）。
pub(crate) fn target_triple() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => "x86_64-unknown-linux-gnu",
        ("windows", "x86_64") => "x86_64-pc-windows-msvc",
        ("windows", "aarch64") => "aarch64-pc-windows-msvc",
        ("macos", "aarch64") => "aarch64-apple-darwin",
        _ => "unsupported",
    }
}
