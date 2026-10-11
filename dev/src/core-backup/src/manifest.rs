// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 控えの目録（`manifest.json`。第8章 5.1）と、入れる物の選び方（第8章 2.1 の「控えに含む」）。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use core_sign::model::WorkView;
use core_store::schema::Schema;
use serde::{Deserialize, Serialize};

use crate::SCHEMA_MANIFEST;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "lowercase")]
pub enum BackupKind {
    Full,
    Diff,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct FileEntry {
    /// ZIP の中の相対（`data/...`・`keys/...`）。
    pub path: String,
    #[cfg_attr(feature = "specta", specta(type = core_common::specta::Num64))]
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Manifest {
    pub schema: String,
    pub created_at: String,
    pub app_version: String,
    pub record_versions: BTreeMap<String, u32>,
    pub notice_code: String,
    pub device: String,
    pub kind: BackupKind,
    pub chain_id: String,
    pub seq: u32,
    #[serde(default)]
    pub parent_sha256: Option<String>,
    #[serde(default)]
    pub include_originals: bool,
    pub files: Vec<FileEntry>,
}

impl Manifest {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        created_at: String,
        app_version: String,
        notice_code: String,
        device: String,
        kind: BackupKind,
        chain_id: String,
        seq: u32,
        parent_sha256: Option<String>,
        include_originals: bool,
    ) -> Manifest {
        Manifest {
            schema: SCHEMA_MANIFEST.into(),
            created_at,
            app_version,
            record_versions: record_versions(),
            notice_code,
            device,
            kind,
            chain_id,
            seq,
            parent_sha256,
            include_originals,
            files: Vec::new(),
        }
    }
    pub fn total_size(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
    pub fn has(&self, path: &str, sha256: &str) -> bool {
        self.files
            .iter()
            .any(|f| f.path == path && f.sha256 == sha256)
    }
}

/// 今のアプリが知る記録の形式の版（`nrsd.x/1` → (`nrsd.x`, 1)）。
pub fn record_versions() -> BTreeMap<String, u32> {
    let mut m = BTreeMap::new();
    for id in Schema::list() {
        if let Some((name, ver)) = id.rsplit_once('/') {
            if let Ok(v) = ver.parse::<u32>() {
                m.insert(name.to_string(), v);
            }
        }
    }
    m
}

/// 自分より新しい版の記録を含むか（第8章 5.3「アプリの更新を促して取り込まない」）。
pub fn newer_than_us(m: &Manifest) -> bool {
    let ours = record_versions();
    m.record_versions
        .iter()
        .any(|(name, v)| ours.get(name).is_none_or(|o| v > o))
}

/// 控えに入れる1つ（ZIP の中の名前と元のファイル）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Planned {
    pub zip_path: String,
    pub source: PathBuf,
}

/// 第8章 2.1 の「含む」の列：`identity/`・`works/`（`index.json` を除く）・`cases/`・`approvals/`・`templates/`・`assets/`・`sessions/`（`lock` を除く）・`reference/<版>/`・`settings.json`・`consent.json`・`peers.json`・`chain-heads.json`。
pub fn plan_data(data_dir: &Path, ref_versions: &[u32]) -> Vec<Planned> {
    let mut out = Vec::new();
    for dir in [
        "identity",
        "works",
        "cases",
        "approvals",
        "templates",
        "assets",
        "sessions",
    ] {
        walk(&data_dir.join(dir), data_dir, &mut out, &|rel| {
            !(rel == "works/index.json" || rel.ends_with("/lock"))
        });
    }
    let refs = data_dir.join("reference");
    if let Ok(rd) = std::fs::read_dir(&refs) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let keep = match name.parse::<u32>() {
                Ok(v) => ref_versions.is_empty() || ref_versions.contains(&v),
                Err(_) => false,
            };
            if keep && e.path().is_dir() {
                walk(&e.path(), data_dir, &mut out, &|_| true);
            }
        }
    }
    for f in [
        "settings.json",
        "consent.json",
        "peers.json",
        "chain-heads.json",
    ] {
        let p = data_dir.join(f);
        if p.is_file() {
            out.push(Planned {
                zip_path: format!("data/{f}"),
                source: p,
            });
        }
    }
    out.sort_by(|a, b| a.zip_path.cmp(&b.zip_path));
    out
}

fn walk(dir: &Path, root: &Path, out: &mut Vec<Planned>, keep: &dyn Fn(&str) -> bool) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, root, out, keep);
        } else if p.is_file() {
            let rel = p
                .strip_prefix(root)
                .map(|r| r.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            if keep(&rel) {
                out.push(Planned {
                    zip_path: format!("data/{rel}"),
                    source: p,
                });
            }
        }
    }
}

/// 原本（第8章 5.5：差分で控える。Cloud には入れない）。`data/originals/<SHA-256>.<拡張子>`。
pub fn plan_originals(works: &[WorkView]) -> Vec<Planned> {
    let mut out: Vec<Planned> = Vec::new();
    for w in works {
        let p = PathBuf::from(&w.data.original.path);
        if !p.is_file() {
            continue;
        }
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_else(|| "bin".into());
        let zip_path = format!("data/originals/{}.{ext}", w.data.original.sha256);
        if out.iter().any(|o| o.zip_path == zip_path) {
            continue;
        }
        out.push(Planned {
            zip_path,
            source: p,
        });
    }
    out
}

/// 作品データが参照する参照情報の版。
pub fn ref_versions_of(works: &[WorkView]) -> Vec<u32> {
    let mut v: Vec<u32> = works.iter().map(|w| w.data.rights.ref_version).collect();
    v.sort();
    v.dedup();
    v
}
