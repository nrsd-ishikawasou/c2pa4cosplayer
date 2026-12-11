// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 控えの目録（`manifest.json`。第8章 5.1）と、入れる物の選び方（第8章 2.1 の「控えに含む」）。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use core_sign::model::OriginalFile;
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
    /// 連なりの次の控えが `parent_sha256` に書く値（書いた目録の `to_vec_pretty` の SHA-256）。
    pub fn sha256(&self) -> String {
        crate::sha256_hex(&serde_json::to_vec_pretty(self).unwrap_or_default())
    }
}

/// 今のアプリが知る記録の形式の版（`nrsd.x/1` → (`nrsd.x`, 1)。同じ名は最も新しい版）。
pub fn record_versions() -> BTreeMap<String, u32> {
    let mut m: BTreeMap<String, u32> = BTreeMap::new();
    for id in Schema::list() {
        if let Some((name, ver)) = id.rsplit_once('/') {
            if let Ok(v) = ver.parse::<u32>() {
                let e = m.entry(name.to_string()).or_insert(v);
                *e = (*e).max(v);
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

/// 第8章 2.1 の「含む」のフォルダー。
const DIRS: [&str; 7] = [
    "identity",
    "works",
    "cases",
    "approvals",
    "templates",
    "assets",
    "sessions",
];
/// 第8章 2.1 の「含む」のファイル（データの置き場の直下）。
const FILES: [&str; 4] = [
    "settings.json",
    "consent.json",
    "peers.json",
    "chain-heads.json",
];

/// 第8章 2.1 の「含む」：`identity/`・`works/`（`index.json` を除く）・`cases/`・`approvals/`・`templates/`・
/// `assets/`・`sessions/`（どれも使用中の印 `lock` を除く）・`reference/<版>/`（作品データが参照する版。参照が
/// 無ければ全部）・`settings.json`・`consent.json`・`peers.json`・`chain-heads.json`。`rel` はデータの置き場からの相対。
pub fn selects(rel: &str, ref_versions: &[u32]) -> bool {
    if FILES.contains(&rel) {
        return true;
    }
    if let Some(rest) = rel.strip_prefix("reference/") {
        let Some((v, _)) = rest.split_once('/') else {
            return false;
        };
        return v
            .parse::<u32>()
            .map(|v| ref_versions.is_empty() || ref_versions.contains(&v))
            .unwrap_or(false);
    }
    let Some((top, _)) = rel.split_once('/') else {
        return false;
    };
    DIRS.contains(&top) && rel != "works/index.json" && !rel.ends_with("/lock") && rel != "lock"
}

/// 生きている置き場で「含む」に当たるファイル（相対の道、道、metadata）。`state/` 等は歩かない。
pub fn walk_selected(
    data_dir: &Path,
    ref_versions: &[u32],
) -> Vec<(String, PathBuf, std::fs::Metadata)> {
    let mut out = Vec::new();
    for f in FILES {
        let p = data_dir.join(f);
        if let Ok(m) = std::fs::symlink_metadata(&p) {
            if m.is_file() {
                out.push((f.to_string(), p, m));
            }
        }
    }
    let mut stack: Vec<PathBuf> = DIRS.iter().map(|d| data_dir.join(d)).collect();
    stack.push(data_dir.join("reference"));
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            let Ok(m) = std::fs::symlink_metadata(&p) else {
                continue;
            };
            if m.is_dir() {
                stack.push(p);
                continue;
            }
            if !m.is_file() {
                continue;
            }
            let Ok(rel) = p.strip_prefix(data_dir) else {
                continue;
            };
            let rel = rel.to_string_lossy().replace('\\', "/");
            if selects(&rel, ref_versions) {
                out.push((rel, p, m));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// 原本の1つ（第8章 5.5：差分で控える。Cloud には入れない）。ZIP の中の名は `data/originals/<SHA-256>.<拡張子>`。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedOriginal {
    pub zip_path: String,
    pub source: PathBuf,
    /// 作品データの原本の SHA-256（今のファイルがこれと同じ時だけ入れる。段1設計 決め27）。
    pub sha256: String,
    /// 作品の識別番号の表示。
    pub work: String,
}

/// 作品データの原本（ファイルが有る物。同じ SHA-256 は1つ）。
/// 控えに入れる原本（第8章 5.5「原本そのもの（RAW・現像前）を控えに含める」。段1設計 決め47）：自分の端末が今の場所を
/// 記録した原本のファイル（本体と RAW・現像し直しの版。今の場所は結び付け直しの後。core-sign の `own_original_files`）
/// を SHA-256 ごとに1つ。今の場所に無いファイルは入れない（原本の確かめが知らせる）。
pub fn plan_originals(files: &[(OriginalFile, Vec<String>)]) -> Vec<PlannedOriginal> {
    let mut out: Vec<PlannedOriginal> = Vec::new();
    for (f, ids) in files {
        let p = PathBuf::from(&f.path);
        if !p.is_file() {
            continue;
        }
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_else(|| "bin".into());
        let zip_path = format!("data/originals/{}.{ext}", f.sha256);
        if out.iter().any(|o| o.zip_path == zip_path) {
            continue;
        }
        out.push(PlannedOriginal {
            zip_path,
            source: p,
            sha256: f.sha256.clone(),
            work: ids.first().cloned().unwrap_or_default(),
        });
    }
    out
}
