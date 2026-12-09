// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-167・B-169：作品データ（第3章 7.2、第2章 4.2。段1設計 1・15）。連鎖は `works/<年>/<一括処理の番号>`。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_common::error::Event;
use core_store::chain::Chain;
use core_store::work_index::{IndexEntry, Location, WorkIndex};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::*;
use crate::timestamps::TsResponse;
use crate::{now, rfc3339, sto, APP_NAME};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IssueKind {
    Missing,
    Changed,
    Unreadable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OriginalIssue {
    pub work_id: String,
    pub kind: IssueKind,
    pub recorded_path: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Query {
    pub work_id: Option<String>,
    pub original_sha256: Option<String>,
    pub shoot: Option<String>,
    /// `created_at` の範囲（RFC 3339、両端を含む）。
    pub from: Option<String>,
    pub to: Option<String>,
}

pub struct Works {
    chain: Arc<Chain>,
    index: Arc<WorkIndex>,
    data_dir: PathBuf,
}

/// 現像前の RAW の拡張子（第2章 4.2）。
pub const RAW_EXTENSIONS: [&str; 9] = [
    "cr2", "cr3", "nef", "arw", "raf", "orf", "rw2", "dng", "pef",
];

impl Works {
    pub fn new(chain: Arc<Chain>, index: Arc<WorkIndex>, data_dir: &Path) -> Works {
        Works {
            chain,
            index,
            data_dir: data_dir.to_path_buf(),
        }
    }

    pub fn stream_of(year: i32, batch_id: &str) -> String {
        format!("works/{year}/{batch_id}")
    }

    /// `works/<年>/*.jsonl` の stream の名前。
    pub fn streams(&self) -> Vec<String> {
        let mut out = Vec::new();
        let root = self.data_dir.join("works");
        let Ok(years) = std::fs::read_dir(&root) else {
            return out;
        };
        for y in years.flatten() {
            if !y.path().is_dir() {
                continue;
            }
            let Ok(files) = std::fs::read_dir(y.path()) else {
                continue;
            };
            for f in files.flatten() {
                let name = f.file_name().to_string_lossy().to_string();
                if let Some(stem) = name.strip_suffix(".jsonl") {
                    out.push(format!("works/{}/{stem}", y.file_name().to_string_lossy()));
                }
            }
        }
        out.sort();
        out
    }

    /// 作品の行を追記し、索引に加える。
    pub fn append_work(&self, data: &WorkData, year: i32) -> Result<(String, u64), Event> {
        let stream = Self::stream_of(year, &data.batch_id);
        let body =
            serde_json::to_value(WorkRow::Work(Box::new(data.clone()))).map_err(|_| sto(2))?;
        let row = self.chain.append(&stream, body)?;
        self.index.add(IndexEntry {
            work_id: data.id.work_id().ok_or_else(|| sto(2))?,
            location: Location {
                file: stream.clone(),
                line: row.seq,
            },
            original_sha256: data.original.sha256.clone(),
            output_sha256: data.output.sha256.clone(),
            text_sha256: data
                .rights
                .text_file_hashes
                .iter()
                .map(|(_, h)| h.clone())
                .collect(),
        })?;
        Ok((stream, row.seq))
    }

    fn rows_of(&self, stream: &str) -> Vec<(u64, WorkRow)> {
        let Ok(read) = self.chain.read(stream) else {
            return Vec::new();
        };
        read.rows
            .into_iter()
            .filter_map(|r| {
                serde_json::from_value::<WorkRow>(r.body)
                    .ok()
                    .map(|w| (r.seq, w))
            })
            .collect()
    }

    /// 1本の stream を畳む。
    fn views_of(&self, stream: &str) -> Vec<WorkView> {
        let mut views: Vec<WorkView> = Vec::new();
        for (seq, row) in self.rows_of(stream) {
            match row {
                WorkRow::Work(w) => views.push(WorkView {
                    data: *w,
                    corrections: Vec::new(),
                    published: Vec::new(),
                    stream: stream.to_string(),
                    seq,
                }),
                WorkRow::Correction {
                    work_id,
                    correction,
                    ..
                } => {
                    if let Some(v) = views.iter_mut().find(|v| v.data.id.display == work_id) {
                        v.corrections.push(correction);
                    }
                }
                WorkRow::Published {
                    work_id, published, ..
                } => {
                    if let Some(v) = views.iter_mut().find(|v| v.data.id.display == work_id) {
                        v.published.push(published);
                    }
                }
                WorkRow::Timestamp { work_id, tsa, .. } => {
                    // 同じ識別番号の行（同じ写真の重複。第3章 9）は全部に効く（2026-10-12 L1 で露見：片方が保留のまま残った）
                    for v in views.iter_mut().filter(|v| v.data.id.display == work_id) {
                        v.data.tsa = tsa.clone();
                    }
                }
                WorkRow::OriginalVersion {
                    work_id, version, ..
                } => {
                    if let Some(v) = views.iter_mut().find(|v| v.data.id.display == work_id) {
                        v.data.original.versions.push(version);
                    }
                }
            }
        }
        views
    }

    /// B-167：検索。
    pub fn works(&self, q: &Query) -> Vec<WorkView> {
        let mut out = Vec::new();
        for s in self.streams() {
            for v in self.views_of(&s) {
                if q.work_id
                    .as_ref()
                    .is_some_and(|id| *id != v.data.id.display && *id != v.data.id.hex)
                {
                    continue;
                }
                if q.original_sha256
                    .as_ref()
                    .is_some_and(|h| *h != v.data.original.sha256)
                {
                    continue;
                }
                if q.shoot
                    .as_ref()
                    .is_some_and(|s| v.data.shoot.as_deref() != Some(s.as_str()))
                {
                    continue;
                }
                if q.from.as_ref().is_some_and(|f| v.data.created_at < *f)
                    || q.to.as_ref().is_some_and(|t| v.data.created_at > *t)
                {
                    continue;
                }
                out.push(v);
            }
        }
        out
    }

    pub fn work(&self, id: &str) -> Option<WorkView> {
        // 索引で stream を引く。無ければ全部を見る。
        let wid = core_common::ids::WorkId::parse(id).ok();
        if let Some(Ok(Some(loc))) = wid.map(|w| self.index.lookup(w)) {
            if let Some(v) = self
                .views_of(&loc.file)
                .into_iter()
                .find(|v| v.data.id.display == id)
            {
                return Some(v);
            }
        }
        self.works(&Query {
            work_id: Some(id.to_string()),
            ..Default::default()
        })
        .into_iter()
        .next()
    }

    fn append_to(&self, view: &WorkView, row: WorkRow) -> Result<(), Event> {
        let body = serde_json::to_value(row).map_err(|_| sto(2))?;
        self.chain.append(&view.stream, body).map(|_| ())
    }

    /// B-167：表示の訂正（`kind: correction`）。元の行は変えない。
    pub fn correct(&self, id: &str, changed: Vec<Changed>, app_version: &str) -> Result<(), Event> {
        let v = self.work(id).ok_or_else(|| sto(2))?;
        self.append_to(
            &v,
            WorkRow::Correction {
                schema: SCHEMA_WORK.to_string(),
                work_id: id.to_string(),
                correction: Correction {
                    action: "edited".into(),
                    when: rfc3339(now()),
                    software_agent: format!("{APP_NAME}/{app_version}"),
                    changed,
                },
            },
        )
    }

    pub fn record_published(&self, id: &str, published: Published) -> Result<(), Event> {
        let v = self.work(id).ok_or_else(|| sto(2))?;
        self.append_to(
            &v,
            WorkRow::Published {
                schema: SCHEMA_WORK.to_string(),
                work_id: id.to_string(),
                published,
            },
        )
    }

    /// 保留の時刻証明を付ける（`kind: timestamp`）。
    pub fn record_timestamps(&self, id: &str, responses: &[TsResponse]) -> Result<(), Event> {
        let v = self.work(id).ok_or_else(|| sto(2))?;
        let mut tsa = v.data.tsa.clone();
        tsa.state = TsaState::Attached;
        use base64::Engine as _;
        for r in responses {
            tsa.responses.push(TsResponseRecord {
                tsa_id: r.tsa_id.clone(),
                gen_time: rfc3339(r.info.gen_time),
                response_b64: base64::engine::general_purpose::STANDARD.encode(&r.response_der),
                root_sha256: Some(r.root_sha256.clone()),
            });
        }
        self.append_to(
            &v,
            WorkRow::Timestamp {
                schema: SCHEMA_WORK.to_string(),
                work_id: id.to_string(),
                tsa,
            },
        )
    }

    pub fn pending_timestamps_count(&self) -> u32 {
        self.works(&Query::default())
            .iter()
            .filter(|v| v.data.tsa.state == TsaState::Pending)
            .count() as u32
    }

    /// 保留の作品（識別番号と出力の SHA-256）。
    pub fn pending(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        for v in self.works(&Query::default()) {
            if v.data.tsa.state == TsaState::Pending
                && !out.iter().any(|(id, _)| *id == v.data.id.display)
            {
                out.push((v.data.id.display, v.data.output.sha256));
            }
        }
        out
    }

    /// B-169：原本の新しい版（現像し直し・RAW）。
    pub fn record_original_version(
        &self,
        id: &str,
        sha256: &str,
        path: &Path,
        kind: &str,
    ) -> Result<(), Event> {
        let v = self.work(id).ok_or_else(|| sto(2))?;
        self.append_to(
            &v,
            WorkRow::OriginalVersion {
                schema: SCHEMA_WORK.to_string(),
                work_id: id.to_string(),
                version: OriginalVersion {
                    sha256: sha256.to_string(),
                    path: path.to_string_lossy().to_string(),
                    kind: kind.to_string(),
                    at: rfc3339(now()),
                },
            },
        )
    }

    /// B-167：原本を結び付ける（SHA-256 が記録と一致する時だけ）。合わなければ STO-015。
    pub fn link_original(&self, id: &str, path: &Path) -> Result<(), Event> {
        let v = self.work(id).ok_or_else(|| sto(2))?;
        let h = core_common::hash::sha256_file(path).map_err(|_| sto(15))?;
        let hex = core_common::hash::hex(&h);
        if hex == v.data.original.sha256 || v.data.original.versions.iter().any(|x| x.sha256 == hex)
        {
            self.record_original_version(id, &hex, path, "relinked")
        } else {
            Err(sto(15))
        }
    }

    /// B-169：原本の存在と SHA-256 を確かめる（起動の時と控えの時）。
    pub fn verify_originals(&self) -> Vec<OriginalIssue> {
        let mut out = Vec::new();
        for v in self.works(&Query::default()) {
            // 結び付け直した場所（`relinked` の最新）があればそこを見る（第2章 4.2。2026-10-12 L1 で露見）
            let current = v
                .data
                .original
                .versions
                .iter()
                .rev()
                .find(|x| x.kind == "relinked")
                .map(|x| x.path.clone())
                .unwrap_or_else(|| v.data.original.path.clone());
            let p = Path::new(&current);
            if !p.exists() {
                out.push(OriginalIssue {
                    work_id: v.data.id.display.clone(),
                    kind: IssueKind::Missing,
                    recorded_path: v.data.original.path.clone(),
                });
                continue;
            }
            match core_common::hash::sha256_file(p) {
                Ok(h) if core_common::hash::hex(&h) == v.data.original.sha256 => {}
                Ok(_) => out.push(OriginalIssue {
                    work_id: v.data.id.display.clone(),
                    kind: IssueKind::Changed,
                    recorded_path: v.data.original.path.clone(),
                }),
                Err(_) => out.push(OriginalIssue {
                    work_id: v.data.id.display.clone(),
                    kind: IssueKind::Unreadable,
                    recorded_path: v.data.original.path.clone(),
                }),
            }
        }
        out
    }

    /// B-169：同じ SHA-256 のファイルを探す（再帰）。
    pub fn find_original(sha256_hex: &str, roots: &[PathBuf]) -> Option<PathBuf> {
        for r in roots {
            if let Some(p) = find_in(r, sha256_hex) {
                return Some(p);
            }
        }
        None
    }

    /// 同じフォルダーの同じ基底の名前の RAW（第2章 4.2）。
    pub fn paired_raw(photo: &Path) -> Option<PathBuf> {
        let stem = photo.file_stem()?.to_str()?;
        let dir = photo.parent()?;
        let rd = std::fs::read_dir(dir).ok()?;
        rd.flatten().map(|e| e.path()).find(|p| {
            p.file_stem().and_then(|s| s.to_str()) == Some(stem)
                && p.extension()
                    .and_then(|e| e.to_str())
                    .map(|e| RAW_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
                    .unwrap_or(false)
        })
    }

    pub fn chain(&self) -> &Chain {
        &self.chain
    }

    pub fn to_json(v: &WorkView) -> Value {
        serde_json::to_value(&v.data).unwrap_or_default()
    }
}

fn find_in(dir: &Path, sha256_hex: &str) -> Option<PathBuf> {
    let rd = std::fs::read_dir(dir).ok()?;
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if let Some(f) = find_in(&p, sha256_hex) {
                return Some(f);
            }
        } else if let Ok(h) = core_common::hash::sha256_file(&p) {
            if core_common::hash::hex(&h) == sha256_hex {
                return Some(p);
            }
        }
    }
    None
}
