// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-221・B-224・B-225・B-227：手元の包みの置き場（段1設計 2）。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_common::error::Event;
use core_store::schema::Schema;
use serde::{Deserialize, Serialize};

use crate::bundle::{schema_id_of, Correction, Index, RefBundle, SCHEMA_INDEX};
use crate::r#ref;
use crate::tuf::{TufSet, Verdict};

/// `reference/latest.json`（手元）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Latest {
    pub version: u32,
    pub index_sha256: String,
    /// 同期・ファイルから受けた時の確かめの日付（第8章 3.4）。網から取れたら消える。
    #[serde(default)]
    pub stale_check: Option<String>,
    /// 委任 `reference` の期限（120日。切れは G-21 の知らせ）。
    #[serde(default)]
    pub reference_expiry: Option<String>,
}

/// 検証に通った包み（取り込む前の形）。
pub struct VerifiedBundle {
    pub version: u32,
    pub index_bytes: Vec<u8>,
    pub index: Index,
    /// (path, 圧縮の原本, 展開した物)
    pub files: Vec<(String, Vec<u8>, Vec<u8>)>,
    pub tuf: TufSet,
    pub verdict: Verdict,
}

pub struct Store {
    root: PathBuf,
    tuf_dir: PathBuf,
    bundled: Option<PathBuf>,
    schema: Arc<Schema>,
}

impl Store {
    /// `bundled` は同梱の包み（P-8。`reference/<版>/` と `tuf/` を持つ場所）。
    pub fn open(data_dir: &Path, bundled: Option<&Path>, schema: Arc<Schema>) -> Store {
        Store {
            root: data_dir.join("reference"),
            tuf_dir: data_dir.join("tuf"),
            bundled: bundled.map(Path::to_path_buf),
            schema,
        }
    }
    pub fn tuf_dir(&self) -> &Path {
        &self.tuf_dir
    }

    fn latest(&self) -> Option<Latest> {
        serde_json::from_str(&std::fs::read_to_string(self.root.join("latest.json")).ok()?).ok()
    }
    fn write_latest(&self, l: &Latest) -> Result<(), Event> {
        std::fs::create_dir_all(&self.root).map_err(|_| r#ref(10))?;
        core_common::atomic::replace_file(
            &self.root.join("latest.json"),
            &serde_json::to_vec_pretty(l).map_err(|_| r#ref(10))?,
        )
        .map_err(|_| r#ref(10))
    }

    fn bundled_latest(&self) -> Option<(u32, PathBuf)> {
        let b = self.bundled.as_ref()?;
        let rd = std::fs::read_dir(b.join("reference")).ok()?;
        rd.flatten()
            .filter_map(|e| {
                e.file_name()
                    .to_str()?
                    .parse::<u32>()
                    .ok()
                    .map(|v| (v, e.path()))
            })
            .max_by_key(|(v, _)| *v)
    }

    /// 同梱の包みの版（P-8。無ければ0）。
    pub fn bundled_version(&self) -> u32 {
        self.bundled_latest().map(|(v, _)| v).unwrap_or(0)
    }

    /// 手元の最新（取得した物。無ければ同梱）。
    pub fn current(&self) -> Option<RefBundle> {
        if let Some(l) = self.latest() {
            if let Ok(b) = RefBundle::open(&self.root.join(l.version.to_string())) {
                return Some(b);
            }
        }
        self.bundled_latest()
            .and_then(|(_, dir)| RefBundle::open(&dir).ok())
    }
    pub fn current_version(&self) -> u32 {
        self.current().map(|b| b.version()).unwrap_or(0)
    }
    pub fn stale_check(&self) -> Option<String> {
        self.latest().and_then(|l| l.stale_check)
    }
    pub fn reference_expiry(&self) -> Option<String> {
        self.latest().and_then(|l| l.reference_expiry)
    }
    /// 委任 `reference` の期限を過ぎたか（第8章 3.4 の表の5。REF-006 の印）。
    pub fn reference_expired(&self) -> bool {
        self.reference_expiry()
            .and_then(|s| s.parse::<jiff::Timestamp>().ok())
            .is_some_and(|t| t < jiff::Timestamp::now())
    }
    pub fn set_stale_check(&self, date: Option<String>) -> Result<(), Event> {
        if let Some(mut l) = self.latest() {
            l.stale_check = date;
            self.write_latest(&l)?;
        }
        Ok(())
    }

    /// 作品が固定した版（第5章 4）。取得した物、次に同梱。
    pub fn pinned(&self, version: u32) -> Option<RefBundle> {
        RefBundle::open(&self.root.join(version.to_string()))
            .ok()
            .or_else(|| {
                let b = self.bundled.as_ref()?;
                RefBundle::open(&b.join("reference").join(version.to_string())).ok()
            })
    }
    pub fn versions(&self) -> Vec<u32> {
        let mut v: Vec<u32> = std::fs::read_dir(&self.root)
            .map(|rd| {
                rd.flatten()
                    .filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok())
                    .collect()
            })
            .unwrap_or_default();
        v.sort_unstable();
        v
    }

    /// 版 `since` 以降に出た訂正（第5章 2.4）。
    pub fn corrections_since(&self, since: u32) -> Vec<Correction> {
        self.current()
            .map(|b| {
                b.index
                    .corrections
                    .into_iter()
                    .filter(|c| c.since >= since)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// 参照情報の `minimum-version.json` と更新の案内（委任 `release` の custom）の大きい方（第9章 4.2）。
    pub fn minimum_version(&self, release_min: Option<semver::Version>) -> Option<semver::Version> {
        let from_ref = self
            .current()
            .and_then(|b| b.minimum_version())
            .and_then(|m| semver::Version::parse(&m.app).ok());
        match (from_ref, release_min) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        }
    }

    /// 各 JSON を schema に通す（第8章 3.4。読み書きのたびに検証）。
    pub fn validate_files(
        &self,
        index: &Index,
        files: &[(String, Vec<u8>, Vec<u8>)],
    ) -> Result<(), Event> {
        let v: serde_json::Value =
            serde_json::from_slice(&serde_json::to_vec(index).map_err(|_| r#ref(10))?)
                .map_err(|_| r#ref(10))?;
        self.schema
            .validate(SCHEMA_INDEX, &v)
            .map_err(|_| r#ref(10))?;
        for (path, _, raw) in files {
            if let Some(id) = schema_id_of(path) {
                let v: serde_json::Value = serde_json::from_slice(raw).map_err(|_| r#ref(10))?;
                if self.schema.validate(&id, &v).is_err() {
                    tracing::warn!(path, schema = id, "reference file does not match schema");
                    return Err(r#ref(10));
                }
            } else if path.ends_with(".md") && std::str::from_utf8(raw).is_err() {
                return Err(r#ref(10));
            }
        }
        Ok(())
    }

    /// 一時の場所に書き切ってから置き換える（DD-1-9）。`stale_check` は同期・ファイルからの時だけ。
    pub fn install(&self, b: &VerifiedBundle, stale_check: Option<String>) -> Result<(), Event> {
        if b.version <= self.current_version() {
            return Err(r#ref(4));
        }
        self.validate_files(&b.index, &b.files)?;
        let tmp = self.root.join(format!("{}.tmp", b.version));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).map_err(|_| r#ref(10))?;
        std::fs::write(tmp.join("index.json"), &b.index_bytes).map_err(|_| r#ref(10))?;
        for (path, zst, raw) in &b.files {
            let p = tmp.join(path);
            if let Some(parent) = p.parent() {
                std::fs::create_dir_all(parent).map_err(|_| r#ref(10))?;
            }
            std::fs::write(&p, raw).map_err(|_| r#ref(10))?;
            std::fs::write(tmp.join(format!("{path}.zst")), zst).map_err(|_| r#ref(10))?;
        }
        let dest = self.root.join(b.version.to_string());
        let _ = std::fs::remove_dir_all(&dest);
        std::fs::rename(&tmp, &dest).map_err(|_| r#ref(10))?;
        std::fs::create_dir_all(&self.tuf_dir).map_err(|_| r#ref(10))?;
        for (name, bytes) in &b.tuf {
            core_common::atomic::replace_file(&self.tuf_dir.join(name), bytes)
                .map_err(|_| r#ref(10))?;
        }
        self.write_latest(&Latest {
            version: b.version,
            index_sha256: crate::sha256_hex(&b.index_bytes),
            stale_check,
            reference_expiry: b.verdict.reference_expiry.clone(),
        })
    }

    /// 手元の TUF のメタデータ（同梱を含む）。
    pub fn tuf_set(&self) -> TufSet {
        let mut set = TufSet::new();
        for dir in [
            self.bundled.as_ref().map(|b| b.join("tuf")),
            Some(self.tuf_dir.clone()),
        ]
        .into_iter()
        .flatten()
        {
            if let Ok(rd) = std::fs::read_dir(&dir) {
                for e in rd.flatten() {
                    if let (Some(name), Ok(bytes)) = (
                        e.file_name().to_str().map(str::to_string),
                        std::fs::read(e.path()),
                    ) {
                        set.insert(name, bytes);
                    }
                }
            }
        }
        set
    }

    /// 手元で最も新しい root（版の番号が最大の `N.root.json`）。無ければ None。
    pub fn newest_root(&self) -> Option<Vec<u8>> {
        let set = self.tuf_set();
        set.iter()
            .filter_map(|(n, b)| {
                let v: u64 = n.strip_suffix(".root.json")?.parse().ok()?;
                Some((v, b))
            })
            .max_by_key(|(v, _)| *v)
            .map(|(_, b)| b.clone())
    }

    pub fn dir_of(&self, version: u32) -> PathBuf {
        self.root.join(version.to_string())
    }
}
