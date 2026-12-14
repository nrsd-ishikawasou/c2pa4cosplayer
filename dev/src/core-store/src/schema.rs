// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-024：JSON Schema の検証、記録の読み口・書き口、形式の版の移行（第1章 8.3、10.9、第9章 4.4。
//! 段1設計 17〜19・25〜30、段2設計 2026-12-09）。

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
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
    /// 古い版の形に合わず `.bad` に退けた記録（退けた先。段1設計 30）。
    pub set_aside: Vec<PathBuf>,
    /// 途中で落ちた移行の写しから元の場所へ戻したファイルの数（段1設計 19）。
    pub restored: u32,
    /// この回の写しの場所。移す物が無ければ None。
    pub backup_dir: Option<PathBuf>,
}

/// 記録の読み口の戻り（段1設計 17）。
#[derive(Clone, Debug, PartialEq)]
pub struct RecordRead {
    /// 最新の版の形の値（`newer` の時は読んだまま）。
    pub value: Value,
    /// 読んだ時の版。
    pub from: u32,
    /// 自分より新しい版。形を確かめていない。読むだけにし、書き口はその上に書かない（第1章 8.3）。
    pub newer: bool,
}

pub struct Schema {
    migrations: Mutex<BTreeMap<(String, u32), (u32, Migration)>>,
    /// 移行の失敗の後の読み取り専用（第9章 4.4。段1設計 19）。
    read_only: AtomicBool,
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

/// 移行の対象のフォルダーから外すもの（第9章 4.4：写し、参照情報、落ちた時の報告、素材。`state/` は対象。段1設計 18）。
const SKIP_ROOT_DIRS: &[&str] = &["migration-backup", "reference", "crashes", "assets"];
const SKIP_ANY_DIRS: &[&str] = &["evidence", "quarantine", "conflict"];
/// 1回の写しの済みの印（段1設計 19）。
const DONE: &str = "done";
/// 移行を終えた最後のアプリの版（`state/last-version`。段1設計 19）。
const LAST_VERSION: &str = "last-version";

/// `nrsd.work/1` を（名、版）に。
fn parse_id(schema_id: &str) -> Option<(&str, u32)> {
    let (name, ver) = schema_id.rsplit_once('/')?;
    Some((name, ver.parse().ok()?))
}

/// 写しの名前に使う版の文字列（英数字と `.+-_` 以外は `_`）。
fn label_of(s: &str) -> String {
    let l: String = s
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || ".+-_".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    if l.is_empty() || l == "." || l == ".." {
        "unknown".to_string()
    } else {
        l
    }
}

impl Schema {
    pub fn new() -> Schema {
        // 本ブロックの3つの記録（設定・索引・起動の検証の進み）の移行の関数はここで登録する（今は無い）。
        Schema {
            migrations: Mutex::new(BTreeMap::new()),
            read_only: AtomicBool::new(false),
            #[cfg(test)]
            extra: Mutex::new(HashMap::new()),
        }
    }

    /// 書いてよいか（偽は移行の失敗の後の読み取り専用）。
    pub fn writable(&self) -> bool {
        !self.read_only.load(Ordering::SeqCst)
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

    /// 形の名（`nrsd.settings/1` の形）と版の組の全部（埋め込みと、試験の時は足した形）。
    fn known_ids(&self) -> Vec<String> {
        #[allow(unused_mut)]
        let mut ids: Vec<String> = validators().keys().map(|k| k.to_string()).collect();
        #[cfg(test)]
        ids.extend(self.extra.lock().unwrap().keys().cloned());
        ids
    }

    /// `schema` の欄（例 `nrsd.work/1`）から名前と版。
    pub fn version_of(json: &Value) -> Option<(String, u32)> {
        let s = json.get("schema")?.as_str()?;
        let (name, ver) = parse_id(s)?;
        Some((name.to_string(), ver))
    }

    /// 本文を定めるブロックが登録する（第9章 4.4。core-store より下の持ち主の分は app-client が登録する）。
    pub fn register_migration(&self, schema: &str, from: u32, to: u32, f: Migration) {
        self.migrations
            .lock()
            .unwrap()
            .insert((schema.to_string(), from), (to, f));
    }

    /// 名ごとに知っている最新の版（埋め込みの形と登録された移行の先）。
    pub(crate) fn latest_known(&self, name: &str) -> Option<u32> {
        let embedded_max = self
            .known_ids()
            .iter()
            .filter_map(|k| parse_id(k))
            .filter(|(n, _)| *n == name)
            .map(|(_, v)| v)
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

    /// `from` から登録をたどって届く版。
    fn reach(&self, name: &str, from: u32) -> u32 {
        let migs = self.migrations.lock().unwrap();
        let mut cur = from;
        let mut steps = 0;
        while let Some((to, _)) = migs.get(&(name.to_string(), cur)) {
            cur = *to;
            steps += 1;
            if steps > 1000 {
                break;
            }
        }
        cur
    }

    /// 埋め込んだ形の各名について、最新より下の版から登録をたどって最新に届かない（名、版）（段1設計 28）。
    /// app-client の試験が、起動と同じ登録の後にこれが空であることを見る。
    pub fn missing_migrations(&self) -> Vec<(String, u32)> {
        let mut by_name: BTreeMap<String, Vec<u32>> = BTreeMap::new();
        for id in self.known_ids() {
            if let Some((n, v)) = parse_id(&id) {
                by_name.entry(n.to_string()).or_default().push(v);
            }
        }
        let mut out = Vec::new();
        for (name, mut vers) in by_name {
            let Some(latest) = self.latest_known(&name) else {
                continue;
            };
            vers.sort();
            for v in vers {
                if v < latest && self.reach(&name, v) != latest {
                    out.push((name.clone(), v));
                }
            }
        }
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

    /// 読めない記録を `.bad` に退ける（第1章 8.3。段1設計 17・25）。読み取り専用の間は移さない。
    fn set_aside_record(&self, path: &Path, why: &str) {
        if !self.writable() {
            tracing::warn!(error_number = "STO-002", path = %path.display(), why, "unreadable record; not set aside while read-only");
            return;
        }
        match core_common::atomic::set_aside(path) {
            Ok(to) => {
                tracing::warn!(error_number = "STO-002", path = %path.display(), to = %to.display(), why, "set aside an unreadable record");
            }
            Err(e) => {
                tracing::warn!(error_number = "STO-002", path = %path.display(), error = %e, why, "cannot set aside an unreadable record");
            }
        }
    }

    /// 記録の読み口（段1設計 17・25。段2設計 2026-12-09）。無ければ None。
    pub fn read_record(&self, path: &Path, name: &str) -> Result<Option<RecordRead>, Event> {
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => {
                tracing::warn!(path = %path.display(), error = %e, "cannot read the record (not set aside)");
                return Err(sto(6));
            }
        };
        let latest = self.latest_known(name).ok_or_else(|| sto(2))?;
        let unreadable = |why: &str| {
            self.set_aside_record(path, why);
            Err(sto(2))
        };
        let value: Value = match serde_json::from_slice(&bytes) {
            Ok(v) => v,
            Err(_) => return unreadable("not JSON"),
        };
        let from = match value.get("schema") {
            // `schema` の欄を持たない形（rdap-bootstrap）は最新の版として確かめる
            None => latest,
            Some(_) => match Schema::version_of(&value) {
                Some((n, v)) if n == name => v,
                _ => return unreadable("different schema name"),
            },
        };
        if from > latest {
            tracing::warn!(error_number = "STO-005", path = %path.display(), version = from, "newer version than this app; read only");
            return Ok(Some(RecordRead {
                value,
                from,
                newer: true,
            }));
        }
        let value = if from < latest {
            let old_id = format!("{name}/{from}");
            if self.validate(&old_id, &value).is_err() {
                return unreadable("does not match the old version's shape");
            }
            match self.migrate_value(value) {
                Ok(Some((nv, (_, _, to)))) if to == latest => nv,
                _ => {
                    tracing::warn!(path = %path.display(), name, from, latest, "a migration function refused or did not reach the latest version");
                    return Err(sto(13));
                }
            }
        } else {
            value
        };
        if self.validate(&format!("{name}/{latest}"), &value).is_err() {
            return unreadable("shape mismatch");
        }
        Ok(Some(RecordRead {
            value,
            from,
            newer: false,
        }))
    }

    /// 記録の書き口（段1設計 17・25。段2設計 2026-12-09）。
    pub fn write_record(&self, path: &Path, schema_id: &str, value: &Value) -> Result<(), Event> {
        if !self.writable() {
            return Err(sto(13));
        }
        let (name, ver) = parse_id(schema_id).ok_or_else(|| sto(2))?;
        if self.latest_known(name) != Some(ver) {
            return Err(sto(2));
        }
        if let Some(s) = value.get("schema") {
            if s.as_str() != Some(schema_id) {
                return Err(sto(2));
            }
        }
        self.validate(schema_id, value)?;
        match std::fs::read(path) {
            Ok(old) => match serde_json::from_slice::<Value>(&old) {
                Ok(old) => {
                    if let Some((n, v)) = Schema::version_of(&old) {
                        if n == name && v > ver {
                            return Err(sto(5));
                        }
                    }
                }
                Err(_) => {
                    let to = core_common::atomic::set_aside(path).map_err(|_| sto(6))?;
                    tracing::warn!(error_number = "STO-002", path = %path.display(), to = %to.display(), "destination is not JSON; set aside before writing");
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(sto(6)),
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|_| sto(6))?;
        }
        let bytes = serde_json::to_vec_pretty(value).map_err(|_| sto(2))?;
        core_common::atomic::replace_file(path, &bytes).map_err(|_| sto(6))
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

    /// 第9章 4.4 の移行（段1設計 18・19・30、段2設計 2026-12-09 の⓪〜⑧）。失敗したら以後は読み取り専用。
    pub fn migrate_all(&self, paths: &Paths, app_version: &str) -> Result<MigrationReport, Event> {
        self.migrate_with(paths, app_version, &|| {
            crate::space::free_space(paths.data_dir())
        })
    }

    /// 試験用：空きのバイト数を固定して（④：移す物の2倍が要る）。
    #[cfg(test)]
    pub(crate) fn migrate_all_with(
        &self,
        paths: &Paths,
        app_version: &str,
        free: u64,
    ) -> Result<MigrationReport, Event> {
        self.migrate_with(paths, app_version, &|| Ok(free))
    }

    fn migrate_with(
        &self,
        paths: &Paths,
        app_version: &str,
        free: &dyn Fn() -> std::io::Result<u64>,
    ) -> Result<MigrationReport, Event> {
        let r = self.migrate_inner(paths, app_version, free);
        if r.is_err() {
            self.read_only.store(true, Ordering::SeqCst);
        }
        r
    }

    fn migrate_inner(
        &self,
        paths: &Paths,
        app_version: &str,
        free: &dyn Fn() -> std::io::Result<u64>,
    ) -> Result<MigrationReport, Event> {
        let root = paths.data_dir();
        let mut report = MigrationReport {
            // ⓪ 途中で落ちた移行（済みの印の無い写し）を戻す
            restored: self.restore_interrupted(paths)?,
            ..Default::default()
        };
        // ① 仕分け（まだ何も書かない）
        let mut to_move: Vec<(PathBuf, Vec<u8>, Value, String, u32, u32)> = Vec::new();
        let mut invalid_old: Vec<PathBuf> = Vec::new();
        let mut missing: Vec<(String, u32, PathBuf)> = Vec::new();
        for p in Schema::target_files(root) {
            let Ok(bytes) = std::fs::read(&p) else {
                continue;
            };
            // JSON でない・`schema` の無い物は触らない（持ち主の読み口が退ける）
            let Ok(v) = serde_json::from_slice::<Value>(&bytes) else {
                continue;
            };
            // 中に署名を持つ記録は書き換えない（読む時に上げる。段1設計 27）
            if v.get("signatures").is_some() {
                continue;
            }
            let Some((name, from)) = Schema::version_of(&v) else {
                continue;
            };
            let Some(latest) = self.latest_known(&name) else {
                continue;
            };
            if from > latest {
                report.newer.push(p);
                continue;
            }
            if from == latest {
                continue;
            }
            if self.reach(&name, from) != latest {
                missing.push((name, from, p));
                continue;
            }
            if self.validate(&format!("{name}/{from}"), &v).is_err() {
                invalid_old.push(p);
                continue;
            }
            to_move.push((p, bytes, v, name, from, latest));
        }
        // ② 登録の漏れ：何も写さずに止める
        if !missing.is_empty() {
            for (name, from, p) in &missing {
                tracing::warn!(error_number = "STO-013", name, from, path = %p.display(), "the registered migrations do not reach the latest version");
            }
            return Err(sto(13));
        }
        // ③ 古い版の形に合わない記録は移さずに退ける（段1設計 30）
        for p in invalid_old {
            let to = core_common::atomic::set_aside(&p).map_err(|_| sto(6))?;
            tracing::warn!(error_number = "STO-002", path = %p.display(), to = %to.display(), "set aside a record that does not match its old version's shape");
            report.set_aside.push(to);
        }
        if to_move.is_empty() {
            self.write_last_version(paths, app_version);
            return Ok(report);
        }
        // ④ 空き（移す物がある時だけ測る）
        let total: u64 = to_move.iter().map(|t| t.1.len() as u64).sum();
        if free().map_err(|_| sto(6))? < total.saturating_mul(2) {
            return Err(sto(6));
        }
        // ⑤ この回の写しの場所
        let dir = self.new_backup_dir(paths)?;
        std::fs::create_dir_all(&dir).map_err(|_| sto(6))?;
        report.backup_dir = Some(dir.clone());
        // ⑥ 写す
        for (p, bytes, ..) in &to_move {
            let rel = p.strip_prefix(root).unwrap_or(p);
            let dest = dir.join(rel);
            let copied = dest
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|_| core_common::atomic::replace_file(&dest, bytes));
            if copied.is_err() {
                self.rollback_run(paths, &dir)?;
                return Err(sto(6));
            }
        }
        // ⑥ 移す
        let mut written: Vec<(PathBuf, String)> = Vec::new();
        for (p, _, v, name, from, latest) in to_move {
            let nv = match self.migrate_value(v) {
                Ok(Some((nv, (_, _, to)))) if to == latest => nv,
                _ => {
                    tracing::warn!(error_number = "STO-013", name, from, path = %p.display(), "a migration function refused or did not reach the latest version");
                    self.rollback_run(paths, &dir)?;
                    return Err(sto(13));
                }
            };
            let out = serde_json::to_vec_pretty(&nv).map_err(|_| sto(2))?;
            if core_common::atomic::replace_file(&p, &out).is_err() {
                self.rollback_run(paths, &dir)?;
                return Err(sto(6));
            }
            written.push((p, format!("{name}/{latest}")));
            report.files += 1;
            let info = (name, from, latest);
            if !report.migrated.contains(&info) {
                report.migrated.push(info);
            }
        }
        // ⑥ 移行の後の検証：形と版（第9章 4.4 の③）
        for (p, schema_id) in &written {
            let ok = std::fs::read(p)
                .ok()
                .and_then(|t| serde_json::from_slice::<Value>(&t).ok())
                .filter(|v| {
                    Schema::version_of(v).map(|(n, ver)| format!("{n}/{ver}"))
                        == Some(schema_id.clone())
                })
                .is_some_and(|v| self.validate(schema_id, &v).is_ok());
            if !ok {
                tracing::warn!(error_number = "STO-013", path = %p.display(), "the record does not pass validation after migration");
                self.rollback_run(paths, &dir)?;
                return Err(sto(13));
            }
        }
        // ⑦ 済みの印。置けなければその回を戻す（印の無い写しは次の起動で戻されるので、今戻して揃える）
        if core_common::atomic::replace_file(&dir.join(DONE), b"").is_err() {
            self.rollback_run(paths, &dir)?;
            return Err(sto(6));
        }
        // ⑧
        self.write_last_version(paths, app_version);
        Ok(report)
    }

    /// 移行を終えた最後のアプリの版（無い・空は None）。新しい版の初回の起動の見分けに使う（第9章 4.1 の段6。
    /// app-client の段1設計 決め140）。
    pub fn read_last_version(paths: &Paths) -> Option<String> {
        let s = std::fs::read_to_string(paths.state_dir().join(LAST_VERSION)).ok()?;
        let s = s.trim();
        (!s.is_empty()).then(|| s.to_string())
    }

    /// 移行を終えた最後のアプリの版を残す。書けなくても移行は済んでいる（次の写しの名前が古い版のままになるだけ）。
    fn write_last_version(&self, paths: &Paths, app_version: &str) {
        let r = std::fs::create_dir_all(paths.state_dir()).and_then(|_| {
            core_common::atomic::replace_file(
                &paths.state_dir().join(LAST_VERSION),
                app_version.as_bytes(),
            )
        });
        if let Err(e) = r {
            tracing::warn!(error = %e, "cannot write state/last-version");
        }
    }

    /// `migration-backup/<元の版>/`（済みの同じ名前があれば `-2`、`-3`…）。
    fn new_backup_dir(&self, paths: &Paths) -> Result<PathBuf, Event> {
        let label = std::fs::read_to_string(paths.state_dir().join(LAST_VERSION))
            .map(|s| label_of(&s))
            .unwrap_or_else(|_| "unknown".to_string());
        let base = Schema::migration_backup(paths);
        for n in 1..=1000u32 {
            let name = if n == 1 {
                label.clone()
            } else {
                format!("{label}-{n}")
            };
            let d = base.join(name);
            if !d.exists() {
                return Ok(d);
            }
        }
        Err(sto(6))
    }

    /// 写しの下のファイル（済みの印を除く）を data の同じ相対の場所へ戻す。戻した数。
    fn restore_dir(&self, paths: &Paths, dir: &Path) -> Result<u32, Event> {
        let mut n = 0;
        let mut stack = vec![dir.to_path_buf()];
        while let Some(d) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else {
                continue;
            };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                if p.parent() == Some(dir) && e.file_name() == DONE {
                    continue;
                }
                let rel = p.strip_prefix(dir).map_err(|_| sto(6))?;
                let dest = paths.data_dir().join(rel);
                let bytes = std::fs::read(&p).map_err(|_| sto(6))?;
                if let Some(parent) = dest.parent() {
                    std::fs::create_dir_all(parent).map_err(|_| sto(6))?;
                }
                core_common::atomic::replace_file(&dest, &bytes).map_err(|_| sto(6))?;
                n += 1;
            }
        }
        Ok(n)
    }

    /// 失敗の時。その回の写しだけを戻して消す（30日残す前の回の写しは戻さない。段1設計 19）。
    fn rollback_run(&self, paths: &Paths, dir: &Path) -> Result<(), Event> {
        self.restore_dir(paths, dir)?;
        std::fs::remove_dir_all(dir).map_err(|_| sto(6))
    }

    /// ⓪ 済みの印の無い写し（途中で落ちた移行）を戻して消す。戻した数。
    fn restore_interrupted(&self, paths: &Paths) -> Result<u32, Event> {
        let Ok(rd) = std::fs::read_dir(Schema::migration_backup(paths)) else {
            return Ok(0);
        };
        let mut n = 0;
        for e in rd.flatten() {
            let d = e.path();
            if !d.is_dir() || d.join(DONE).exists() {
                continue;
            }
            tracing::warn!(dir = %d.display(), "restore the copy of an interrupted migration");
            n += self.restore_dir(paths, &d)?;
            std::fs::remove_dir_all(&d).map_err(|_| sto(6))?;
        }
        Ok(n)
    }

    pub(crate) fn migration_backup(paths: &Paths) -> PathBuf {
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
        self.latest_known(name)
    }
    fn writable(&self) -> bool {
        Schema::writable(self)
    }
}
