// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 自動の控え・控えが止まった知らせ・月1の確かめ・まとめ直し（第8章 5.5・5.6。B-240・B-246。段1設計 決め29・30、
//! 段2設計 7）。

use std::path::PathBuf;

use core_common::error::Event;
use core_store::chain::{Chain, ClockSource};
use core_store::paths::Paths;
use core_store::space::free_space;
use core_store::work_index::WorkIndex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::container::Secret;
use crate::destinations::{list_backups, parse_backup_name, Dest, Destinations};
use crate::job::{create_lock, is_cancelled, Job};
use crate::manifest::BackupKind;
use crate::reader::Reader;
use crate::recovery::RecoveryKey;
use crate::writer::{BackupOutcome, DestState, Writer};
use crate::{
    bak, keys, now, parse_rfc3339, rfc3339, sto, BackupEnv, INTERVAL_SECS, MONTHLY_DAYS,
    STALE_NOTICE_DAYS,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifyReport {
    pub dest_id: String,
    pub files: Vec<PathBuf>,
    pub ok: bool,
    pub rows_checked: u64,
    pub error: Option<String>,
}

/// 別の端末の控えで追いついた結果（段1設計 決め44）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CatchUp {
    pub dest_id: String,
    /// 控えを作った別の端末の番号。
    pub device: String,
    pub applied_seqs: Vec<u32>,
    pub rows_added: u32,
    pub identity: Option<core_identity::identity::AdoptOutcome>,
    pub identity_error: Option<String>,
}

/// 控えが止まった理由（段1設計 決め30）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StaleReason {
    NoDestination,
    NoneReachable,
    Error { number: String },
}

/// 控えの様子（ホームの知らせ。段1設計 決め30）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct BackupHealth {
    /// 控えが最新になった日時（決め29）。
    pub last_ok_at: Option<String>,
    #[cfg_attr(feature = "specta", specta(type = core_common::specta::Num64))]
    pub days: i64,
    /// 知らせるか（置き場が無い、または最新になってから7日）。
    pub stale: bool,
    pub reason: Option<StaleReason>,
}

pub struct Scheduler<'a> {
    pub env: &'a BackupEnv,
    job: Job,
}

impl<'a> Scheduler<'a> {
    /// 裏の処理（作成の鍵を待たない。段1設計 決め43）。
    pub fn new(env: &'a BackupEnv) -> Scheduler<'a> {
        Scheduler {
            env,
            job: Job {
                wait_for_lock: false,
                ..Job::default()
            },
        }
    }

    /// 裏の印（利用者の控えの処理が始まると app-client が立てる。決め43）。鍵は待たないまま。
    pub fn with_job(mut self, job: Job) -> Scheduler<'a> {
        self.job = Job {
            wait_for_lock: false,
            ..job
        };
        self
    }

    /// B-240：自動の控えは切れない（第10章 10）。`on` が偽でも入のまま。
    pub fn schedule(&self, on: bool) -> bool {
        let _ = on;
        true
    }

    fn setting_time(&self, key: &str) -> Option<time::OffsetDateTime> {
        self.env
            .settings
            .get(key)
            .and_then(|v| v.as_str().and_then(parse_rfc3339))
    }

    /// 1時間（初期値）経ったか。
    pub fn is_due(&self, now_at: time::OffsetDateTime) -> bool {
        match self.setting_time(keys::LAST_BACKUP_AT) {
            None => true,
            Some(t) => (now_at - t).whole_seconds() >= INTERVAL_SECS,
        }
    }

    /// B-240：期限が来ていれば、届く置き場ごとに差分を作る（変わった物が無ければ書かない。決め29）。届かない
    /// 置き場は飛ばす。戻りは置き場の番号ごとの結果（帳簿は writer が書く）。
    pub fn run_due(
        &self,
        now_at: time::OffsetDateTime,
    ) -> Vec<(String, Result<BackupOutcome, Event>)> {
        if !self.is_due(now_at) {
            return Vec::new();
        }
        self.run_all()
    }

    /// 間隔を見ずに作る（閉じる時。第8章 5.5「1時間ごとと閉じる時に」。段2設計の監査 BM14）。
    pub fn run_all(&self) -> Vec<(String, Result<BackupOutcome, Event>)> {
        let mut out = Vec::new();
        // 他の作成が鍵を持つ・取り消された時は今回を飛ばす（失敗に数えない。決め43）
        let Ok(Some(_lock)) = create_lock(self.env, &self.job) else {
            return out;
        };
        for d in Destinations::new(self.env).all() {
            if !d.reachable() {
                continue;
            }
            let r = Writer::new(self.env)
                .with_job(self.job.clone())
                .create_locked(&d, BackupKind::Diff);
            if let Err(e) = &r {
                if is_cancelled(e) {
                    break;
                }
                tracing::warn!(dest = %d.id, error = %e.number_text(), "auto backup failed");
            }
            out.push((d.id.clone(), r));
        }
        out
    }

    /// B-247：別の端末の控えで追いつく（段1設計 決め44、段2設計 20）。Cloud の置き場の控えのうち、回復の鍵で開け、
    /// 目録の署名が自分のルート（宣言でたどれる物を含む）に連なり、作った端末が自分でない物を、端末ごとに当てた所の
    /// 後から順に当てる（同じ連なりは続き、新しい連なりは全体から、欠けの前まで）。作成の鍵は待たない（取れなければ空）。
    /// 回復の鍵が揃わない時・身元が無い時は空。失敗はログだけ（帳簿に書かない）。
    pub fn catch_up(&self) -> Vec<CatchUp> {
        use crate::writer::{CaughtUp, Seen};
        let mut out = Vec::new();
        let Ok((_, secret)) = RecoveryKey::ready(self.env) else {
            return out;
        };
        if self.env.identity.current().is_none() {
            return out;
        }
        let Ok(me) = self.env.keystore.device_id().map(|d| d.display()) else {
            return out;
        };
        let Ok(Some(_lock)) = create_lock(self.env, &self.job) else {
            return out;
        };
        let reader = Reader::new(self.env).with_job(self.job.clone());
        for d in Destinations::new(self.env).all() {
            if !d.is_cloud() || !d.reachable() {
                continue;
            }
            let mut st = DestState::load(self.env, &d.id);
            let mut changed = false;
            // 目録の要点（作った端末と署名の確かめ）を覚え、当てる候補を端末ごとに集める（連なり、seq、作った日時、道）
            let mut by_device: std::collections::BTreeMap<
                String,
                Vec<(String, u32, String, PathBuf)>,
            > = std::collections::BTreeMap::new();
            for b in list_backups(&d.path) {
                let Some(name) = b.path.file_name().map(|n| n.to_string_lossy().into_owned())
                else {
                    continue;
                };
                let seen = match st.seen.get(&name) {
                    Some(s) if s.size == b.size && s.signed.is_some() => s.clone(),
                    _ => {
                        let s = match reader.signed_manifest(&b.path, &secret) {
                            Ok((m, signed)) => Seen {
                                size: b.size,
                                readable: true,
                                kind: Some(m.kind),
                                notice_code: Some(m.notice_code),
                                created_at: Some(m.created_at),
                                chain_id: Some(m.chain_id),
                                seq: Some(m.seq),
                                device: Some(m.device),
                                signed: Some(signed),
                            },
                            Err(_) => Seen {
                                size: b.size,
                                signed: Some(false),
                                ..Default::default()
                            },
                        };
                        st.seen.insert(name.clone(), s.clone());
                        changed = true;
                        s
                    }
                };
                if !seen.readable || seen.signed != Some(true) {
                    continue;
                }
                let (Some(dev), Some(chain), Some(seq)) = (seen.device, seen.chain_id, seen.seq)
                else {
                    continue;
                };
                if dev == me {
                    continue;
                }
                by_device.entry(dev).or_default().push((
                    chain,
                    seq,
                    seen.created_at.unwrap_or_default(),
                    b.path.clone(),
                ));
            }
            for (dev, mut items) in by_device {
                // 新しい連なり（最も新しく作った控えの連なり）を当てる。当てた所の連なりと同じなら続きから
                let Some(newest) = items
                    .iter()
                    .max_by(|a, b| a.2.cmp(&b.2))
                    .map(|i| i.0.clone())
                else {
                    continue;
                };
                let from = match st.caught_up.get(&dev) {
                    Some(c) if c.chain_id == newest => c.seq + 1,
                    _ => 1,
                };
                items.retain(|i| i.0 == newest && i.1 >= from);
                items.sort_by_key(|i| i.1);
                items.dedup_by_key(|i| i.1);
                let mut picked = Vec::new();
                for (expected, i) in (from..).zip(items) {
                    if i.1 != expected {
                        break;
                    }
                    match crate::container::read_manifest(&i.3, &secret) {
                        Ok(m) if reader.check_versions(&m).is_ok() => picked.push((i.3, m)),
                        _ => break,
                    }
                }
                let Some(last) = picked.last().map(|(_, m)| m.seq) else {
                    continue;
                };
                match reader.apply_other(&picked, &secret, &d.path) {
                    Ok(rep) => {
                        st.caught_up.insert(
                            dev.clone(),
                            CaughtUp {
                                chain_id: newest.clone(),
                                seq: last,
                            },
                        );
                        changed = true;
                        out.push(CatchUp {
                            dest_id: d.id.clone(),
                            device: dev,
                            applied_seqs: rep.applied_seqs,
                            rows_added: rep.rows_added,
                            identity: rep.identity,
                            identity_error: rep.identity_error,
                        });
                    }
                    Err(e) => {
                        tracing::warn!(dest = %d.id, error = %e.number_text(), "catch-up from another device failed");
                        if is_cancelled(&e) {
                            if changed {
                                let _ = st.save(self.env, &d.id);
                            }
                            return out;
                        }
                    }
                }
            }
            if changed {
                let _ = st.save(self.env, &d.id);
            }
        }
        out
    }

    /// 控えが止まったか（段1設計 決め30）：置き場が無い、または控えが最新になってから7日（初期値。まだ一度も
    /// 最新になっていなければ最初の置き場を足した時から）。理由は、置き場が無い、1つも届かない、最後の失敗の番号。
    pub fn status(&self, now_at: time::OffsetDateTime) -> BackupHealth {
        let dests = Destinations::new(self.env).all();
        let last = self.setting_time(keys::LAST_BACKUP_AT);
        let last_ok_at = last.map(rfc3339);
        if dests.is_empty() {
            return BackupHealth {
                last_ok_at,
                days: 0,
                stale: true,
                reason: Some(StaleReason::NoDestination),
            };
        }
        let since = last.or_else(|| {
            dests
                .iter()
                .filter_map(|d| parse_rfc3339(&d.added_at))
                .min()
        });
        let days = since.map(|t| (now_at - t).whole_days().max(0)).unwrap_or(0);
        let stale = days >= STALE_NOTICE_DAYS;
        let reason = if !stale {
            None
        } else if !dests.iter().any(Dest::reachable) {
            Some(StaleReason::NoneReachable)
        } else {
            self.env
                .settings
                .get(keys::LAST_ERROR)
                .and_then(|v| v.get("number").and_then(|n| n.as_str()).map(String::from))
                .map(|number| StaleReason::Error { number })
        };
        BackupHealth {
            last_ok_at,
            days,
            stale,
            reason,
        }
    }

    /// 置き場の最新の連なり（この端末が最後に書いた控え、無ければ名の新しい物を選んだ扱いで集める）。
    fn latest_chain(&self, d: &Dest, secret: &str) -> Result<Vec<PathBuf>, Event> {
        let st = DestState::load(self.env, &d.id);
        let newest = st
            .written
            .iter()
            .rev()
            .map(PathBuf::from)
            .find(|p| p.is_file())
            .or_else(|| list_backups(&d.path).into_iter().last().map(|b| b.path));
        let Some(newest) = newest else {
            return Ok(Vec::new());
        };
        let (plan, _) = Reader::new(self.env).plan_chain(&newest, &Secret::RecoveryKey(secret))?;
        if plan.missing.is_some() {
            return Err(bak(11));
        }
        Ok(plan.files.into_iter().map(|(p, _)| p).collect())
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
            let files = match self.latest_chain(&d, &secret) {
                Ok(f) => f,
                Err(e) => {
                    out.push(VerifyReport {
                        dest_id: d.id.clone(),
                        files: vec![],
                        ok: false,
                        rows_checked: 0,
                        error: Some(if e.number_text() == "BAK-011" {
                            e.number_text()
                        } else {
                            bak(11).number_text()
                        }),
                    });
                    continue;
                }
            };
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
            match self.verify_chain_in_temp(&files, &secret, total * 2) {
                // 利用者の控えの処理のために止めた：報告も済みの日時も残さず次の回へ（決め43）
                Err(e) if is_cancelled(&e) => break,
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

    /// 一時の場所に連なりを展開し（鍵は書かない）、全記録の連鎖を確かめる（core-store の起動の検証）。
    fn verify_chain_in_temp(
        &self,
        files: &[PathBuf],
        secret: &str,
        max: u64,
    ) -> Result<u64, Event> {
        let root = self
            .env
            .work_dir()
            .join(format!("monthly-{}", uuid::Uuid::now_v7()));
        let data = root.join("data");
        std::fs::create_dir_all(&data).map_err(|_| sto(6))?;
        let r = (|| {
            let mut chain_files = Vec::new();
            for f in files {
                chain_files.push((f.clone(), crate::container::read_manifest(f, secret)?));
            }
            let reader = Reader::new(self.env).with_job(self.job.clone());
            let _keys = reader.stage(&chain_files, secret, &data, max)?;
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

    /// B-246：まとめ直し。置き場ごとに全体を作り、この端末が書いた差分のうち最後の全体より前の物を消す（全体は
    /// 消さない。第8章 5.6）。素材の掃除はその前に（呼ぶ側が core-work の候補を渡す → core-store）。
    pub fn consolidate(&self) -> Result<Vec<crate::writer::BackupFile>, Event> {
        let mut out = Vec::new();
        // 作成の鍵を全体の作成から差分を消し終えるまで持つ（決め43）。取れなければ次の回に
        let Some(_lock) = create_lock(self.env, &self.job)? else {
            return Ok(out);
        };
        let _ = core_store::retention::sweep_assets(&self.env.paths, &self.unreferenced_assets());
        for d in Destinations::new(self.env).all() {
            if !d.reachable() {
                continue;
            }
            match Writer::new(self.env)
                .with_job(self.job.clone())
                .create_locked(&d, BackupKind::Full)
            {
                Ok(BackupOutcome::Written { file }) => out.push(*file),
                Ok(_) => {}
                // 利用者の控えの処理のために止めた：消さずに次の回へ（済みの日時も進めない）
                Err(e) if is_cancelled(&e) => return Ok(out),
                Err(e) => return Err(e),
            }
            let mut st = DestState::load(self.env, &d.id);
            let seq_of = |w: &String| {
                PathBuf::from(w)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .and_then(parse_backup_name)
                    .map(|(_, seq)| seq)
            };
            if let Some(last_full) = st.written.iter().rposition(|w| seq_of(w) == Some(1)) {
                for w in &st.written[..last_full] {
                    if seq_of(w).is_some_and(|s| s > 1) {
                        let _ = std::fs::remove_file(w);
                    }
                }
            }
            st.written.retain(|w| PathBuf::from(w).is_file());
            st.save(self.env, &d.id)?;
        }
        self.env
            .settings
            .set(keys::LAST_CONSOLIDATED, Value::String(rfc3339(now())))?;
        Ok(out)
    }

    /// どのテンプレート・作業からも参照されない素材（第1章 8.4。core-work の候補 → core-store の掃除）。
    fn unreferenced_assets(&self) -> Vec<core_common::Hash> {
        let data = self.env.paths.data_dir();
        let sessions = core_work::sessions::Sessions::new(data, self.env.schema.clone());
        let templates = core_work::templates::Templates::new(data, self.env.schema.clone());
        templates
            .assets_gc_candidates(&sessions.referenced_assets())
            .iter()
            .filter_map(|hex| {
                if hex.len() != 64 {
                    return None;
                }
                let mut h = [0u8; 32];
                for (i, slot) in h.iter_mut().enumerate() {
                    *slot = u8::from_str_radix(hex.get(i * 2..i * 2 + 2)?, 16).ok()?;
                }
                Some(h)
            })
            .collect()
    }

    /// 月1（初期値）の期限。
    pub fn consolidate_due(&self, now_at: time::OffsetDateTime) -> bool {
        match self.setting_time(keys::LAST_CONSOLIDATED) {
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
                crate::container::unwrap_recovery(&blob, p)
            }
            None => RecoveryKey::secret(self.env),
        }
    }
}
