// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 自動の控え・月1の確かめ・まとめ直し（第8章 5.5・5.6。B-240・B-246）。

use std::path::PathBuf;

use core_common::error::Event;
use core_store::chain::{Chain, ClockSource};
use core_store::paths::Paths;
use core_store::space::free_space;
use core_store::work_index::WorkIndex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::container::{self, Secret};
use crate::destinations::{list_backups, Dest, Destinations};
use crate::manifest::BackupKind;
use crate::recovery::RecoveryKey;
use crate::writer::{dest_state, save_dest_state, BackupFile, Writer};
use crate::{bak, keys, now, parse_rfc3339, rfc3339, sto, BackupEnv, INTERVAL_SECS, MONTHLY_DAYS};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifyReport {
    pub dest_id: String,
    pub files: Vec<PathBuf>,
    pub ok: bool,
    pub rows_checked: u64,
    pub error: Option<String>,
}

pub struct Scheduler<'a> {
    pub env: &'a BackupEnv,
}

impl<'a> Scheduler<'a> {
    pub fn new(env: &'a BackupEnv) -> Scheduler<'a> {
        Scheduler { env }
    }

    /// B-240：自動の控えは切れない（第10章 10）。`on` が偽でも入のまま。
    pub fn schedule(&self, on: bool) -> bool {
        let _ = on;
        true
    }

    fn last_backup_at(&self) -> Option<time::OffsetDateTime> {
        self.env
            .settings
            .get(keys::LAST_BACKUP_AT)
            .and_then(|v| v.as_str().and_then(parse_rfc3339))
    }

    /// 1時間（初期値）経ったか。
    pub fn is_due(&self, now_at: time::OffsetDateTime) -> bool {
        match self.last_backup_at() {
            None => true,
            Some(t) => (now_at - t).whole_seconds() >= INTERVAL_SECS,
        }
    }

    /// B-240：`changed` が真で期限が来ていれば、届く置き場ごとに差分を作る。届かない置き場は飛ばす。
    pub fn run_due(
        &self,
        now_at: time::OffsetDateTime,
        changed: bool,
    ) -> Result<Vec<BackupFile>, Event> {
        let mut out = Vec::new();
        if !changed || !self.is_due(now_at) {
            return Ok(out);
        }
        let dests = Destinations::new(self.env).all();
        let mut any_reachable = false;
        for d in dests {
            if !d.reachable() {
                continue;
            }
            any_reachable = true;
            match Writer::new(self.env).create(&d, BackupKind::Diff) {
                Ok(f) => out.push(f),
                Err(e) => {
                    tracing::warn!(dest = %d.id, error = %e.number_text(), "auto backup failed")
                }
            }
        }
        if any_reachable {
            self.env
                .settings
                .set(keys::LAST_REACHABLE_AT, Value::String(rfc3339(now_at)))?;
        }
        Ok(out)
    }

    /// 置き場が1つも届かない日数（設定の `last_reachable_at` から。7日で知らせるのは呼ぶ側）。
    pub fn unreachable_days(&self, now_at: time::OffsetDateTime) -> i64 {
        let dests = Destinations::new(self.env).all();
        if dests.is_empty() {
            return 0;
        }
        if dests.iter().any(|d| d.reachable()) {
            return 0;
        }
        let last = self
            .env
            .settings
            .get(keys::LAST_REACHABLE_AT)
            .and_then(|v| v.as_str().and_then(parse_rfc3339));
        match last {
            Some(t) => (now_at - t).whole_days().max(0),
            None => 0,
        }
    }

    /// 置き場の最新の連なり（自分が書いた `full` 以後）。
    fn latest_chain(&self, d: &Dest) -> Vec<PathBuf> {
        let st = dest_state(self.env, &d.id);
        let written: Vec<PathBuf> = st
            .written
            .iter()
            .map(PathBuf::from)
            .filter(|p| p.is_file())
            .collect();
        if !written.is_empty() {
            return written;
        }
        list_backups(&d.path).into_iter().map(|b| b.path).collect()
    }

    /// B-246：月1の戻しの確かめ。一時の場所に控えの2倍の空きが無ければ BAK-008。通らなければ BAK-011。
    pub fn verify_monthly(&self, now_at: time::OffsetDateTime) -> Vec<VerifyReport> {
        let mut out = Vec::new();
        let secret = match RecoveryKey::secret(self.env) {
            Ok(s) => s,
            Err(e) => {
                return vec![VerifyReport {
                    dest_id: String::new(),
                    files: vec![],
                    ok: false,
                    rows_checked: 0,
                    error: Some(e.number_text()),
                }]
            }
        };
        let mut verified: serde_json::Map<String, Value> = self
            .env
            .settings
            .get(keys::LAST_VERIFIED)
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        for d in Destinations::new(self.env).all() {
            if !d.reachable() {
                continue;
            }
            let files = self.latest_chain(&d);
            if files.is_empty() {
                continue;
            }
            let total: u64 = files
                .iter()
                .filter_map(|f| std::fs::metadata(f).ok())
                .map(|m| m.len())
                .sum();
            let work = self.env.work_dir();
            let _ = std::fs::create_dir_all(&work);
            if free_space(&work).map(|f| f < total * 2).unwrap_or(false) {
                out.push(VerifyReport {
                    dest_id: d.id.clone(),
                    files,
                    ok: false,
                    rows_checked: 0,
                    error: Some(bak(8).number_text()),
                });
                continue;
            }
            let r = self.verify_chain_in_temp(&files, &secret);
            match r {
                Ok(rows) => {
                    verified.insert(d.id.clone(), Value::String(rfc3339(now_at)));
                    out.push(VerifyReport {
                        dest_id: d.id.clone(),
                        files,
                        ok: true,
                        rows_checked: rows,
                        error: None,
                    });
                }
                Err(_) => out.push(VerifyReport {
                    dest_id: d.id.clone(),
                    files,
                    ok: false,
                    rows_checked: 0,
                    error: Some(bak(11).number_text()),
                }),
            }
        }
        let _ = self
            .env
            .settings
            .set(keys::LAST_VERIFIED, Value::Object(verified));
        out
    }

    /// 一時の場所に戻し、全記録の連鎖を確かめる（core-store の起動の検証）。
    fn verify_chain_in_temp(&self, files: &[PathBuf], secret: &str) -> Result<u64, Event> {
        let root = self
            .env
            .work_dir()
            .join(format!("monthly-{}", uuid::Uuid::now_v7()));
        let data = root.join("data");
        std::fs::create_dir_all(&data).map_err(|_| sto(6))?;
        let r = (|| {
            let mut sorted: Vec<(u32, PathBuf)> = Vec::new();
            for f in files {
                let inner = root.join(format!("{}.inner.zip", sorted.len()));
                container::decrypt_payload(f, secret, &inner)?;
                let m = container::read_manifest(&inner)?;
                sorted.push((m.seq, inner));
            }
            sorted.sort();
            for (_, inner) in &sorted {
                let m = container::read_manifest(inner)?;
                let x = root.join("x");
                container::extract_inner_zip(inner, &x, &m)?;
                // data/ を重ねる（後の差分が上書き）
                let mut files_in: Vec<(String, PathBuf)> = Vec::new();
                walk_rel(&x.join("data"), &x.join("data"), &mut files_in);
                for (rel, p) in files_in {
                    let dest = data.join(&rel);
                    if let Some(pp) = dest.parent() {
                        std::fs::create_dir_all(pp).map_err(|_| sto(6))?;
                    }
                    std::fs::copy(&p, &dest).map_err(|_| sto(6))?;
                }
                let _ = std::fs::remove_dir_all(&x);
            }
            let paths = Paths::new(&data, &root.join("cache"), &root.join("log"));
            let chain = std::sync::Arc::new(Chain::with_clock(
                paths.clone(),
                self.env.identity.signer(),
                self.env.schema.clone(),
                // 控えを一時のフォルダーに戻して確かめる使い捨ての写しの時計（アプリの state/seq とは別）。
                ClockSource::Own(core_common::clock::Clock::open(
                    &paths.state_dir(),
                    self.env.schema.clone(),
                    Box::new(core_common::clock::OsMonotonic),
                )),
            ));
            // 索引も使い捨ての写しの物（アプリの索引の記憶に触れない。core-store の段1設計 決め45）
            let index = WorkIndex::open(chain.clone());
            let report = core_store::startup::verify_all_on_startup(&paths, &chain, &index)?;
            let report = report.chains;
            if !report.quarantined.is_empty() || !report.head_mismatch.is_empty() {
                return Err(bak(11));
            }
            Ok(report.rows_checked)
        })();
        let _ = std::fs::remove_dir_all(&root);
        r
    }

    /// B-246：まとめ直し。置き場ごとに `full` を作り、前の連なりの自分の差分を消す。素材の掃除はその前に（core-work → core-store）。
    pub fn consolidate(
        &self,
        unreferenced_assets: &[core_common::Hash],
    ) -> Result<Vec<BackupFile>, Event> {
        let _ = core_store::retention::sweep_assets(&self.env.paths, unreferenced_assets);
        let mut out = Vec::new();
        for d in Destinations::new(self.env).all() {
            if !d.reachable() {
                continue;
            }
            let before = dest_state(self.env, &d.id);
            let old_diffs: Vec<PathBuf> = before
                .written
                .iter()
                .map(PathBuf::from)
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .and_then(crate::destinations::parse_backup_name)
                        .is_some_and(|(_, seq)| seq > 1)
                })
                .collect();
            let f = Writer::new(self.env).create(&d, BackupKind::Full)?;
            for p in old_diffs {
                let _ = std::fs::remove_file(&p);
            }
            let mut st = dest_state(self.env, &d.id);
            st.written.retain(|w| PathBuf::from(w).is_file());
            save_dest_state(self.env, &d.id, &st)?;
            out.push(f);
        }
        self.env
            .settings
            .set(keys::LAST_CONSOLIDATED, Value::String(rfc3339(now())))?;
        Ok(out)
    }

    /// 月1（初期値）の期限。
    pub fn consolidate_due(&self, now_at: time::OffsetDateTime) -> bool {
        match self
            .env
            .settings
            .get(keys::LAST_CONSOLIDATED)
            .and_then(|v| v.as_str().and_then(parse_rfc3339))
        {
            None => true,
            Some(t) => (now_at - t).whole_days() >= MONTHLY_DAYS,
        }
    }

    /// 取り込みの手段（試験と呼ぶ側のため）。
    pub fn secret_for(
        &self,
        passphrase: Option<&str>,
    ) -> Result<zeroize::Zeroizing<String>, Event> {
        match passphrase {
            Some(p) => {
                let blob = crate::recovery::wrapped_blob(self.env)?;
                container::unwrap_recovery(&blob, p)
            }
            None => RecoveryKey::secret(self.env),
        }
    }
}

fn walk_rel(dir: &std::path::Path, root: &std::path::Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk_rel(&p, root, out);
        } else if let Ok(rel) = p.strip_prefix(root) {
            out.push((rel.to_string_lossy().replace('\\', "/"), p));
        }
    }
}

impl Secret<'_> {
    pub fn describe(&self) -> &'static str {
        match self {
            Secret::Passphrase(_) => "passphrase",
            Secret::RecoveryKey(_) => "recovery_key",
        }
    }
}
