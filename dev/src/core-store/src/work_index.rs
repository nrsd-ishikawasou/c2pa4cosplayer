// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-029：作品データの索引 `works/index.json`（`nrsd.work_index/1`。第8章 2.1）。連鎖から作り直せる。
//! 読み書きは B-024 の読み口・書き口（段1設計 17）。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use core_common::error::{Category, Event};
use core_common::ids::WorkId;

use crate::chain::Chain;
use crate::paths::Paths;
use crate::schema::Schema;

pub const SCHEMA: &str = "nrsd.work_index/1";
const NAME: &str = "nrsd.work_index";

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Location {
    /// `works/<年>/<一括処理の番号>`（stream の名前）。
    pub file: String,
    pub line: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexEntry {
    pub work_id: WorkId,
    pub location: Location,
    pub original_sha256: String,
    pub output_sha256: String,
    /// 使った文言のファイルの SHA-256（第5章 2.4 の訂正版の列挙）。
    pub text_sha256: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct File {
    schema: String,
    by_work_id: BTreeMap<String, Location>,
    by_sha256: BTreeMap<String, Vec<String>>,
    by_text_sha256: BTreeMap<String, Vec<String>>,
}

pub struct WorkIndex {
    paths: Paths,
    schema: Arc<Schema>,
    lock: Mutex<()>,
}

/// 索引と連鎖の照合の結果（第8章 4。全体実装設計書 第17稿 4.1）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IndexReport {
    /// 索引の行の数（照らした数）。
    pub checked: u64,
    /// 索引が指す行に同じ識別番号が無い（stream, line, 識別番号）。
    pub missing: Vec<(String, u64, String)>,
    /// 連鎖にあって索引に無い識別番号。
    pub stale: Vec<String>,
    /// 合わない物があって作り直した。
    pub rebuilt: bool,
}

fn sto(n: u16) -> Event {
    Event::new(Category::STO, n)
}

impl WorkIndex {
    pub fn open(paths: Paths, schema: Arc<Schema>) -> WorkIndex {
        WorkIndex {
            paths,
            schema,
            lock: Mutex::new(()),
        }
    }
    fn path(&self) -> PathBuf {
        self.paths.data_dir().join("works").join("index.json")
    }
    /// 無い・読めない（`.bad` に退いた）なら空（連鎖から作り直せる。全件の検証の時に照らして作り直す）。
    /// 新しい版は読めれば読み、書き口が断る。
    fn load(&self) -> Result<File, Event> {
        let empty = || File {
            schema: SCHEMA.to_string(),
            ..Default::default()
        };
        match self.schema.read_record(&self.path(), NAME) {
            Ok(Some(r)) => Ok(serde_json::from_value(r.value).unwrap_or_else(|_| empty())),
            Ok(None) => Ok(empty()),
            Err(e) if e.category == Category::STO && e.number == 2 => Ok(empty()),
            Err(e) => Err(e),
        }
    }
    fn save(&self, f: &File) -> Result<(), Event> {
        let value = serde_json::to_value(f).map_err(|_| sto(2))?;
        self.schema.write_record(&self.path(), SCHEMA, &value)
    }
    fn parse_ids(v: Option<&Vec<String>>) -> Vec<WorkId> {
        v.map(|l| l.iter().filter_map(|s| WorkId::parse(s).ok()).collect())
            .unwrap_or_default()
    }
    pub fn lookup(&self, work_id: WorkId) -> Result<Option<Location>, Event> {
        Ok(self
            .load()?
            .by_work_id
            .get(&work_id.display_compact())
            .cloned())
    }
    pub fn lookup_by_hash(&self, sha256: &str) -> Result<Vec<WorkId>, Event> {
        Ok(Self::parse_ids(self.load()?.by_sha256.get(sha256)))
    }
    pub fn lookup_by_text_hash(&self, sha256: &str) -> Result<Vec<WorkId>, Event> {
        Ok(Self::parse_ids(self.load()?.by_text_sha256.get(sha256)))
    }
    fn insert(f: &mut File, e: &IndexEntry) {
        let id = e.work_id.display_compact();
        f.by_work_id.insert(id.clone(), e.location.clone());
        for h in [&e.original_sha256, &e.output_sha256] {
            let l = f.by_sha256.entry(h.clone()).or_default();
            if !l.contains(&id) {
                l.push(id.clone());
            }
        }
        for h in &e.text_sha256 {
            let l = f.by_text_sha256.entry(h.clone()).or_default();
            if !l.contains(&id) {
                l.push(id.clone());
            }
        }
    }
    /// 作品データを1行足した時に core-sign が呼ぶ（段1設計 11）。
    pub fn add(&self, entry: IndexEntry) -> Result<(), Event> {
        let _g = self.lock.lock().unwrap();
        let mut f = self.load()?;
        Self::insert(&mut f, &entry);
        self.save(&f)
    }
    /// 作品データの行（core-sign の `WorkData` の欄）から索引の行を作る。
    fn entry_of(body: &serde_json::Value, file: &str, line: u64) -> Option<IndexEntry> {
        let id = WorkId::parse(body.get("id")?.as_str()?).ok()?;
        let original = body.pointer("/original/sha256")?.as_str()?.to_string();
        let output = body.pointer("/output/sha256")?.as_str()?.to_string();
        let text = body
            .pointer("/rights/text_file_hashes")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.get(1).and_then(|h| h.as_str()).map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        Some(IndexEntry {
            work_id: id,
            location: Location {
                file: file.to_string(),
                line,
            },
            original_sha256: original,
            output_sha256: output,
            text_sha256: text,
        })
    }
    fn streams_under(root: &Path, dir: &Path, out: &mut Vec<String>) {
        for e in std::fs::read_dir(dir)
            .map(|rd| rd.flatten().collect::<Vec<_>>())
            .unwrap_or_default()
        {
            let p = e.path();
            if p.is_dir() {
                Self::streams_under(root, &p, out);
            } else if p.extension().map(|x| x == "jsonl").unwrap_or(false) {
                let rel = p.strip_prefix(root).unwrap().with_extension("");
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    /// 索引の各行が連鎖の行を指すか、連鎖にあって索引に無い識別番号が無いかを照らし、合わなければ作り直す（第8章 4。起動の全件の検証の時）。
    pub fn verify(&self, chain: &Chain) -> Result<IndexReport, Event> {
        let f = self.load()?;
        let mut rep = IndexReport::default();
        let root = self.paths.data_dir();
        let mut streams = Vec::new();
        Self::streams_under(root, &root.join("works"), &mut streams);
        // 連鎖の側：stream → (行の番号 → 識別番号)
        let mut in_chain: BTreeMap<String, BTreeMap<u64, String>> = BTreeMap::new();
        for s in &streams {
            let rows = chain.read(s)?.rows;
            for (i, row) in rows.iter().enumerate() {
                if let Some(id) = row.body.get("id").and_then(|v| v.as_str()) {
                    if row
                        .body
                        .get("kind")
                        .and_then(|v| v.as_str())
                        .unwrap_or("work")
                        == "work"
                    {
                        in_chain
                            .entry(s.clone())
                            .or_default()
                            .insert(i as u64 + 1, id.to_string());
                    }
                }
            }
        }
        for (id, loc) in &f.by_work_id {
            rep.checked += 1;
            let hit = in_chain
                .get(&loc.file)
                .and_then(|m| m.get(&loc.line))
                .map(|x| x == id)
                .unwrap_or(false);
            if !hit {
                rep.missing.push((loc.file.clone(), loc.line, id.clone()));
            }
        }
        for m in in_chain.values() {
            for id in m.values() {
                if !f.by_work_id.contains_key(id) && !rep.stale.contains(id) {
                    rep.stale.push(id.clone());
                }
            }
        }
        if !rep.missing.is_empty() || !rep.stale.is_empty() {
            self.rebuild(chain)?;
            rep.rebuilt = true;
        }
        Ok(rep)
    }
    /// 全連鎖から作り直す。戻りは行の数。
    pub fn rebuild(&self, chain: &Chain) -> Result<u64, Event> {
        let _g = self.lock.lock().unwrap();
        let root = self.paths.data_dir();
        let mut streams = Vec::new();
        Self::streams_under(root, &root.join("works"), &mut streams);
        let mut f = File {
            schema: SCHEMA.to_string(),
            ..Default::default()
        };
        let mut n = 0;
        for s in streams {
            for (i, row) in chain.read(&s)?.rows.iter().enumerate() {
                if let Some(e) = Self::entry_of(&row.body, &s, i as u64 + 1) {
                    Self::insert(&mut f, &e);
                    n += 1;
                }
            }
        }
        self.save(&f)?;
        Ok(n)
    }
}
