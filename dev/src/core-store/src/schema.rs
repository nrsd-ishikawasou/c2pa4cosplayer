// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-024：JSON Schema の検証と形式の版の移行（第1章 8.3、10.9、第9章 4.4）。

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use core_common::error::{Category, Event};
use serde_json::Value;

use crate::paths::Paths;

mod embedded {
    include!(concat!(env!("OUT_DIR"), "/schemas.rs"));
}

/// `nrsd.work/1` の形の名前。
pub type SchemaId = String;

pub type Migration = Box<dyn Fn(Value) -> Result<Value, Event> + Send + Sync>;

/// （名前、元の版、移した版）。
pub type Migrated = (SchemaId, u32, u32);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MigrationReport {
    pub migrated: Vec<Migrated>,
    pub files: u32,
    /// 自分より新しい版（読むだけ。STO-005）。
    pub newer: Vec<PathBuf>,
}

pub struct Schema {
    migrations: Mutex<BTreeMap<(String, u32), (u32, Migration)>>,
    /// 試験だけが足す形（本番の形は全部 `dev/schemas/` の埋め込み）。
    #[cfg(test)]
    extra: Mutex<HashMap<String, jsonschema::Validator>>,
}

fn sto(n: u16) -> Event {
    Event::new(Category::STO, n)
}

fn validators() -> &'static HashMap<&'static str, jsonschema::Validator> {
    static V: OnceLock<HashMap<&'static str, jsonschema::Validator>> = OnceLock::new();
    V.get_or_init(|| {
        let mut m = HashMap::new();
        for (name, text) in embedded::SCHEMAS {
            let value: Value =
                serde_json::from_str(text).unwrap_or_else(|e| panic!("schema {name}: {e}"));
            let v = jsonschema::options()
                .should_validate_formats(true)
                .build(&value)
                .unwrap_or_else(|e| panic!("schema {name}: {e}"));
            m.insert(*name, v);
        }
        m
    })
}

/// 移行の対象のフォルダーから外すもの（第9章 4.4：証拠、参照情報、`state/`、写し、落ちた時の報告）。
const SKIP_ROOT_DIRS: &[&str] = &[
    "state",
    "migration-backup",
    "reference",
    "crashes",
    "assets",
];
const SKIP_ANY_DIRS: &[&str] = &["evidence", "quarantine", "conflict"];

impl Schema {
    pub fn new() -> Schema {
        Schema {
            migrations: Mutex::new(BTreeMap::new()),
            #[cfg(test)]
            extra: Mutex::new(HashMap::new()),
        }
    }
    pub fn validate(&self, schema_id: &str, json: &Value) -> Result<(), Event> {
        #[cfg(test)]
        if let Some(v) = self.extra.lock().unwrap().get(schema_id) {
            return v.validate(json).map_err(|_| sto(2));
        }
        let v = validators().get(schema_id).ok_or_else(|| sto(2))?;
        v.validate(json).map_err(|e| {
            tracing::warn!(schema = schema_id, error = %e, "schema");
            #[cfg(test)]
            eprintln!("schema {schema_id}: {e}");
            sto(2)
        })
    }
    #[cfg(test)]
    pub fn register_extra(&self, schema_id: &str, schema: &Value) {
        let v = jsonschema::options()
            .should_validate_formats(true)
            .build(schema)
            .expect("test schema");
        self.extra.lock().unwrap().insert(schema_id.to_string(), v);
    }
    /// `schema` の欄（例 `nrsd.work/1`）から名前と版。
    pub fn version_of(json: &Value) -> Option<(String, u32)> {
        let s = json.get("schema")?.as_str()?;
        let (name, ver) = s.rsplit_once('/')?;
        Some((name.to_string(), ver.parse().ok()?))
    }
    /// 本文を定めるブロックが登録する（段1設計 9）。
    pub fn register_migration(&self, schema: &str, from: u32, to: u32, f: Migration) {
        self.migrations
            .lock()
            .unwrap()
            .insert((schema.to_string(), from), (to, f));
    }
    /// 名前ごとに知っている最新の版（埋め込みの形と登録された移行の先）。
    fn latest_known(&self, name: &str) -> Option<u32> {
        let embedded_max = validators()
            .keys()
            .filter_map(|k| k.rsplit_once('/'))
            .filter(|(n, _)| *n == name)
            .filter_map(|(_, v)| v.parse().ok())
            .max();
        let migration_max = self
            .migrations
            .lock()
            .unwrap()
            .iter()
            .filter(|((n, _), _)| n == name)
            .map(|(_, (to, _))| *to)
            .max();
        embedded_max.into_iter().chain(migration_max).max()
    }

    /// 署名のない JSON（`.json`）だけ（第9章 4.4。`.jsonl` の行は読む時に直す）。
    fn target_files(root: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        let mut stack = vec![root.to_path_buf()];
        while let Some(d) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else {
                continue;
            };
            for e in rd.flatten() {
                let p = e.path();
                let name = e.file_name().to_string_lossy().into_owned();
                if p.is_dir() {
                    if p.parent() == Some(root) && SKIP_ROOT_DIRS.contains(&name.as_str()) {
                        continue;
                    }
                    if SKIP_ANY_DIRS.contains(&name.as_str()) {
                        continue;
                    }
                    stack.push(p);
                } else if name.ends_with(".json") {
                    out.push(p);
                }
            }
        }
        out.sort();
        out
    }

    /// 1つの JSON を登録の連なりで最新の版まで上げる。変わらなければ None。
    pub(crate) fn migrate_value(&self, mut v: Value) -> Result<Option<(Value, Migrated)>, Event> {
        let Some((name, from)) = Schema::version_of(&v) else {
            return Ok(None);
        };
        let mut cur = from;
        let migs = self.migrations.lock().unwrap();
        while let Some((to, f)) = migs.get(&(name.clone(), cur)) {
            v = f(v)?;
            cur = *to;
        }
        if cur == from {
            return Ok(None);
        }
        Ok(Some((v, (name, from, cur))))
    }

    /// 第9章 4.4 の①〜④。③で通らなければ写しに戻して STO-013。
    pub fn migrate_all(&self, paths: &Paths) -> Result<MigrationReport, Event> {
        let free = crate::space::free_space(paths.data_dir()).map_err(|_| sto(6))?;
        self.migrate_all_with(paths, free)
    }

    /// `free` は空きのバイト数（①：対象の2倍が要る）。
    pub(crate) fn migrate_all_with(
        &self,
        paths: &Paths,
        free: u64,
    ) -> Result<MigrationReport, Event> {
        let root = paths.data_dir();
        let files = Schema::target_files(root);
        let total: u64 = files
            .iter()
            .filter_map(|p| std::fs::metadata(p).ok())
            .map(|m| m.len())
            .sum();
        if free < total * 2 {
            return Err(sto(6));
        }
        let backup = Schema::migration_backup(paths);
        let mut report = MigrationReport::default();
        let mut written: Vec<(PathBuf, String)> = Vec::new();
        for p in &files {
            let text = match std::fs::read_to_string(p) {
                Ok(t) => t,
                Err(_) => continue,
            };
            let Ok(v) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            let Some((name, from)) = Schema::version_of(&v) else {
                continue;
            };
            if self.latest_known(&name).is_some_and(|latest| from > latest) {
                report.newer.push(p.clone());
                continue;
            }
            let Some((nv, info)) = self.migrate_value(v)? else {
                continue;
            };
            let rel = p.strip_prefix(root).unwrap_or(p);
            let dest = backup.join(from.to_string()).join(rel);
            std::fs::create_dir_all(dest.parent().unwrap()).map_err(|_| sto(6))?;
            std::fs::copy(p, &dest).map_err(|_| sto(6))?;
            let out = serde_json::to_vec_pretty(&nv).map_err(|_| sto(2))?;
            crate::atomic::atomic_write(p, &out).map_err(|_| sto(6))?;
            written.push((p.clone(), format!("{}/{}", info.0, info.2)));
            report.files += 1;
            if !report.migrated.contains(&info) {
                report.migrated.push(info);
            }
        }
        // ③ 移行の後の検証：形と版
        for (p, schema_id) in &written {
            let ok = std::fs::read_to_string(p)
                .ok()
                .and_then(|t| serde_json::from_str::<Value>(&t).ok())
                .filter(|v| {
                    Schema::version_of(v).map(|(n, ver)| format!("{n}/{ver}"))
                        == Some(schema_id.clone())
                })
                .is_some_and(|v| self.validate(schema_id, &v).is_ok());
            if !ok {
                self.rollback(paths)?;
                return Err(sto(13));
            }
        }
        Ok(report)
    }

    /// 失敗の時。写しに戻す。以後は読み取り専用（app-client の状態）。
    pub fn rollback(&self, paths: &Paths) -> Result<(), Event> {
        let backup = Schema::migration_backup(paths);
        let Ok(rd) = std::fs::read_dir(&backup) else {
            return Ok(());
        };
        for ver in rd.flatten() {
            let base = ver.path();
            let mut stack = vec![base.clone()];
            while let Some(d) = stack.pop() {
                let Ok(rd) = std::fs::read_dir(&d) else {
                    continue;
                };
                for e in rd.flatten() {
                    let p = e.path();
                    if p.is_dir() {
                        stack.push(p);
                    } else {
                        let rel = p.strip_prefix(&base).unwrap();
                        let dest = paths.data_dir().join(rel);
                        let bytes = std::fs::read(&p).map_err(|_| sto(6))?;
                        crate::atomic::atomic_write(&dest, &bytes).map_err(|_| sto(6))?;
                    }
                }
            }
        }
        Ok(())
    }
    pub fn migration_backup(paths: &Paths) -> PathBuf {
        paths.data_dir().join("migration-backup")
    }
    pub fn schema_json(schema_id: &str) -> Option<&'static str> {
        embedded::SCHEMAS
            .iter()
            .find(|(n, _)| *n == schema_id)
            .map(|(_, s)| *s)
    }
    pub fn list() -> Vec<&'static str> {
        embedded::SCHEMAS.iter().map(|(n, _)| *n).collect()
    }
}

impl Default for Schema {
    fn default() -> Self {
        Schema::new()
    }
}

/// core-common の B-018（記録の検証の受け口。依存の逆転）の実装。core-store より下で書く記録
/// （core-common の `state/clock.json` 等）を、埋め込んだ形で確かめる（全体実装設計書 4.2。2026-12-09）。
impl core_common::record_check::RecordCheck for Schema {
    fn validate(&self, schema_id: &str, json: &Value) -> Result<(), Event> {
        Schema::validate(self, schema_id, json)
    }
    fn latest(&self, name: &str) -> Option<u32> {
        embedded::SCHEMAS
            .iter()
            .filter_map(|(n, _)| n.rsplit_once('/'))
            .filter(|(n, _)| *n == name)
            .filter_map(|(_, v)| v.parse::<u32>().ok())
            .max()
    }
}
