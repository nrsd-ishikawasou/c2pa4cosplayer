// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 控えの取り込み（第8章 5.3・5.4。B-241・B-242）。全体と差分の連なり、揃え方、引き継ぎとして開く。

use std::path::{Path, PathBuf};

use core_common::error::Event;
use core_identity::keystore::Pkcs8Pair;
use core_store::chain::Row;
use core_work::merge::Merge;
use core_work::sessions::Sessions;
use core_work::templates::Templates;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use zeroize::Zeroizing;

use crate::container::{self, Secret};
use crate::manifest::{newer_than_us, BackupKind, Manifest};
use crate::writer::{clear_progress, write_progress, Progress, Restoring};
use crate::{bak, now, rfc3339, sto, BackupEnv, SCHEMA_PROGRESS};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum MergePolicy {
    /// 記録がない（新しい端末）：そのまま取り込む。
    Fresh,
    /// 同じ個人のルート：統合する（5.4 の規則）。
    SameRoot,
    /// 違う個人のルート：先に控えを作ってから今の記録を置き換える（呼ぶ側が選ぶ）。
    ReplaceAfterBackup,
    Cancel,
}

/// 開いた控え（中の ZIP は一時の場所）。
pub struct Opened {
    pub manifest: Manifest,
    pub inner: PathBuf,
    pub secret_key: Zeroizing<String>,
    work: PathBuf,
}

impl std::fmt::Debug for Opened {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Opened")
            .field("manifest", &self.manifest)
            .field("inner", &self.inner)
            .finish_non_exhaustive()
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.work);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RestoreReport {
    pub policy: Option<MergePolicy>,
    pub rows_added: u32,
    /// 検証に通らなかった行（stream、seq）。
    #[cfg_attr(feature = "specta", specta(type = Vec<(String, core_common::specta::Num64)>))]
    pub rows_rejected: Vec<(String, u64)>,
    #[cfg_attr(feature = "specta", specta(type = Vec<(String, core_common::specta::Num64)>))]
    pub rows_skipped: Vec<(String, u64)>,
    pub files_copied: u32,
    pub templates: u32,
    pub sessions: u32,
    pub settings: u32,
    pub keys_imported: bool,
    pub originals: u32,
    pub applied: Vec<String>,
}

pub struct Reader<'a> {
    pub env: &'a BackupEnv,
}

fn is_chain_file(rel: &str) -> bool {
    rel.ends_with(".jsonl")
        && (rel.starts_with("identity/history/")
            || rel.starts_with("works/")
            || rel.starts_with("cases/")
            || rel.starts_with("approvals/"))
}

fn walk(dir: &Path, root: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, root, out);
        } else if let Ok(rel) = p.strip_prefix(root) {
            out.push((rel.to_string_lossy().replace('\\', "/"), p));
        }
    }
}

impl<'a> Reader<'a> {
    pub fn new(env: &'a BackupEnv) -> Reader<'a> {
        Reader { env }
    }

    /// B-241 の前半（5.3 の1〜4）：開いて目録と中身を確かめる。
    pub fn open(&self, path: &Path, secret: &Secret<'_>) -> Result<Opened, Event> {
        let secret_key = container::open_identity(path, secret)?;
        let work = self
            .env
            .work_dir()
            .join(format!("open-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&work).map_err(|_| sto(6))?;
        let inner = work.join("inner.zip");
        if let Err(e) = container::decrypt_payload(path, &secret_key, &inner) {
            let _ = std::fs::remove_dir_all(&work);
            return Err(e);
        }
        let manifest = match container::read_manifest(&inner) {
            Ok(m) => m,
            Err(e) => {
                let _ = std::fs::remove_dir_all(&work);
                return Err(e);
            }
        };
        if manifest.schema != crate::SCHEMA_MANIFEST || newer_than_us(&manifest) {
            let _ = std::fs::remove_dir_all(&work);
            return Err(bak(5));
        }
        if semver_newer(&manifest.app_version, &self.env.app_version) {
            let _ = std::fs::remove_dir_all(&work);
            return Err(bak(5));
        }
        Ok(Opened {
            manifest,
            inner,
            secret_key,
            work,
        })
    }

    /// 5.3 の5：今の端末の扱い。違う個人のルートは BAK-007（呼ぶ側が `ReplaceAfterBackup` か `Cancel` を選んで渡す）。
    pub fn classify(&self, manifest: &Manifest) -> Result<MergePolicy, Event> {
        match self.env.identity.current() {
            None => Ok(MergePolicy::Fresh),
            Some(id) if id.notice_code.display() == manifest.notice_code => {
                Ok(MergePolicy::SameRoot)
            }
            Some(_) => Err(bak(7)),
        }
    }

    /// B-241：5.3 の順。`chosen` は BAK-007 の後に呼ぶ側が選んだ扱い。
    pub fn restore(
        &self,
        path: &Path,
        secret: &Secret<'_>,
        chosen: Option<MergePolicy>,
    ) -> Result<RestoreReport, Event> {
        let opened = self.open(path, secret)?;
        let policy = match chosen {
            Some(MergePolicy::Cancel) => return Err(bak(7)),
            Some(p) => p,
            None => self.classify(&opened.manifest)?,
        };
        self.apply(&opened, policy, true, path)
    }

    /// 全体と差分の連なり（`full` から `seq` の順）。欠け・入れ替えは BAK-010（手前までで戻す選択は呼ぶ側）。
    pub fn restore_chain(
        &self,
        files: &[PathBuf],
        secret: &Secret<'_>,
        chosen: Option<MergePolicy>,
        stop_at_gap: bool,
    ) -> Result<Vec<RestoreReport>, Event> {
        let mut opened: Vec<(PathBuf, Opened)> = Vec::new();
        for f in files {
            opened.push((f.clone(), self.open(f, secret)?));
        }
        opened.sort_by_key(|a| a.1.manifest.seq);
        let Some(first) = opened.first() else {
            return Ok(Vec::new());
        };
        if first.1.manifest.kind != BackupKind::Full {
            return Err(bak(10));
        }
        let policy = match chosen {
            Some(MergePolicy::Cancel) => return Err(bak(7)),
            Some(p) => p,
            None => self.classify(&first.1.manifest)?,
        };
        let mut reports = Vec::new();
        let mut prev_sha: Option<String> = None;
        for (expected_seq, (path, o)) in (1u32..).zip(opened.iter()) {
            let m = &o.manifest;
            let ok = m.seq == expected_seq
                && m.chain_id == first.1.manifest.chain_id
                && (m.seq == 1 || m.parent_sha256 == prev_sha);
            if !ok {
                if stop_at_gap {
                    break;
                }
                return Err(bak(10));
            }
            reports.push(self.apply(
                o,
                if reports.is_empty() {
                    policy
                } else {
                    MergePolicy::SameRoot
                },
                true,
                path,
            )?);
            let bytes = serde_json::to_vec_pretty(m).map_err(|_| sto(6))?;
            prev_sha = Some(crate::hex(&core_hash::sha256::sha256_bytes(&bytes)));
        }
        if reports.len() != opened.len() {
            // 欠けの手前までで戻した
            if let Some(r) = reports.last_mut() {
                r.applied.push("BAK-010".into());
            }
        }
        Ok(reports)
    }

    /// B-242：回復の鍵で開き、鍵を鍵保管に入れず、`state/successor` に印を書く（第1章 13）。
    pub fn open_as_successor(
        &self,
        path: &Path,
        recovery_key: &str,
    ) -> Result<RestoreReport, Event> {
        let opened = self.open(path, &Secret::RecoveryKey(recovery_key))?;
        if self.env.identity.current().is_some() {
            return Err(bak(7));
        }
        let mut r = self.apply(&opened, MergePolicy::Fresh, false, path)?;
        let marker = serde_json::json!({
            "notice_code": opened.manifest.notice_code,
            "opened_at": rfc3339(now()),
            "source": path.to_string_lossy(),
        });
        std::fs::create_dir_all(self.env.paths.state_dir()).map_err(|_| sto(6))?;
        core_store::atomic::atomic_write(
            &self.env.paths.state_dir().join("successor"),
            &serde_json::to_vec_pretty(&marker).map_err(|_| sto(6))?,
        )
        .map_err(|_| sto(6))?;
        r.applied.push("successor".into());
        Ok(r)
    }

    pub fn is_successor(env: &BackupEnv) -> bool {
        env.paths.state_dir().join("successor").is_file()
    }

    /// 5.3 の6・7。
    fn apply(
        &self,
        opened: &Opened,
        policy: MergePolicy,
        import_keys: bool,
        source: &Path,
    ) -> Result<RestoreReport, Event> {
        let tmp = self
            .env
            .work_dir()
            .join(format!("restore-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&tmp).map_err(|_| sto(6))?;
        write_progress(
            self.env,
            &Progress {
                schema: SCHEMA_PROGRESS.into(),
                started_at: rfc3339(now()),
                creating: None,
                restoring: Some(Restoring {
                    temp_dir: tmp.to_string_lossy().into_owned(),
                    source: source.to_string_lossy().into_owned(),
                }),
            },
        )?;
        let r = self.apply_in(opened, policy, import_keys, &tmp);
        let _ = std::fs::remove_dir_all(&tmp);
        clear_progress(self.env);
        r
    }

    fn apply_in(
        &self,
        opened: &Opened,
        policy: MergePolicy,
        import_keys: bool,
        tmp: &Path,
    ) -> Result<RestoreReport, Event> {
        container::extract_inner_zip(&opened.inner, tmp, &opened.manifest)?;
        let mut report = RestoreReport {
            policy: Some(policy),
            ..Default::default()
        };
        let data_dir = self.env.paths.data_dir().to_path_buf();
        if policy == MergePolicy::ReplaceAfterBackup {
            // 今の記録を消す（控えは呼ぶ側が先に作っている）
            for d in [
                "identity",
                "works",
                "cases",
                "approvals",
                "templates",
                "assets",
                "sessions",
            ] {
                let _ = std::fs::remove_dir_all(data_dir.join(d));
            }
            for f in [
                "settings.json",
                "consent.json",
                "peers.json",
                "chain-heads.json",
            ] {
                let _ = std::fs::remove_file(data_dir.join(f));
            }
            report.applied.push("replaced".into());
        }
        let fresh = matches!(policy, MergePolicy::Fresh | MergePolicy::ReplaceAfterBackup);
        // 鍵
        if import_keys {
            let root = std::fs::read(tmp.join("keys/root.pkcs8"));
            let signing = std::fs::read(tmp.join("keys/signing.pkcs8"));
            if let (Ok(root), Ok(signing)) = (root, signing) {
                self.env.keystore.import_keys(&Pkcs8Pair {
                    root: Zeroizing::new(root),
                    signing: Zeroizing::new(signing),
                })?;
                report.keys_imported = true;
            }
            if let Ok(rd) = std::fs::read_dir(tmp.join("keys/tsa")) {
                for e in rd.flatten() {
                    let id = e.file_name().to_string_lossy().into_owned();
                    if let Ok(b) = std::fs::read(e.path()) {
                        self.env.keystore.set_secret(&format!("tsa-{id}"), &b)?;
                    }
                }
            }
        }
        // 記録
        let remote_data = tmp.join("data");
        let mut files: Vec<(String, PathBuf)> = Vec::new();
        walk(&remote_data, &remote_data, &mut files);
        files.sort();
        let mut remote_settings: Option<PathBuf> = None;
        for (rel, src) in &files {
            if rel.ends_with(".sig") {
                continue;
            }
            if is_chain_file(rel) {
                let stream = rel.trim_end_matches(".jsonl").to_string();
                let text = std::fs::read_to_string(src).map_err(|_| sto(7))?;
                let rows: Vec<Row> = text
                    .lines()
                    .filter(|l| !l.trim().is_empty())
                    .filter_map(|l| serde_json::from_str(l).ok())
                    .collect();
                if fresh {
                    // 記録のない端末：行と先端の記録をそのまま写す（先端の署名は作れない。引き継ぎでは鍵が無い）
                    let dest = data_dir.join(rel);
                    if dest.exists() {
                        continue;
                    }
                    copy_if_absent(src, &dest, &mut report.files_copied)?;
                    let sig = format!("{stream}.sig");
                    if let Some((_, sp)) = files.iter().find(|(r, _)| *r == sig) {
                        copy_if_absent(sp, &data_dir.join(&sig), &mut report.files_copied)?;
                    }
                    report.rows_added += rows.len() as u32;
                    continue;
                }
                let mr = self.env.chain.merge_rows(&stream, rows)?;
                report.rows_added += mr.added;
                report
                    .rows_rejected
                    .extend(mr.rejected.iter().map(|s| (stream.clone(), *s)));
                report
                    .rows_skipped
                    .extend(mr.skipped.iter().map(|s| (stream.clone(), *s)));
                continue;
            }
            if rel == "settings.json" {
                remote_settings = Some(src.clone());
                continue;
            }
            if rel.starts_with("templates/") || rel.starts_with("sessions/") {
                // 揃え方は core-work（下）。無い物のファイルは写す
                let dest = data_dir.join(rel);
                let top: PathBuf =
                    data_dir.join(rel.splitn(3, '/').take(2).collect::<Vec<_>>().join("/"));
                if !top.exists() || fresh {
                    copy_if_absent(src, &dest, &mut report.files_copied)?;
                }
                continue;
            }
            if rel.starts_with("originals/") {
                let dest = data_dir.join(rel);
                copy_if_absent(src, &dest, &mut report.originals)?;
                continue;
            }
            if !fresh
                && (rel == "consent.json"
                    || rel == "peers.json"
                    || rel == "chain-heads.json"
                    || rel == "identity/profile.json"
                    || rel == "identity/epoch.json"
                    || rel == "identity/draft.json"
                    || rel == "identity/key.age")
            {
                continue;
            }
            copy_if_absent(src, &data_dir.join(rel), &mut report.files_copied)?;
        }
        // 設定（第10章 10：端末に依らない項目は新しい方）
        if let Some(p) = remote_settings {
            if fresh && !data_dir.join("settings.json").exists() {
                std::fs::copy(&p, data_dir.join("settings.json")).map_err(|_| sto(6))?;
                report.settings = 1;
            } else if let Ok(s) = std::fs::read_to_string(&p) {
                #[derive(Deserialize)]
                struct File {
                    entries: std::collections::BTreeMap<String, core_store::settings::SettingEntry>,
                }
                if let Ok(f) = serde_json::from_str::<File>(&s) {
                    report.settings = self.env.settings.merge_remote(f.entries)?;
                }
            }
        }
        // テンプレート・作業（core-work の揃え方）
        if remote_data.join("templates").is_dir() || remote_data.join("sessions").is_dir() {
            let rt = Templates::new(&remote_data, self.env.schema.clone());
            let rs = Sessions::new(&remote_data, self.env.schema.clone());
            let lt = Templates::new(&data_dir, self.env.schema.clone());
            let ls = Sessions::new(&data_dir, self.env.schema.clone());
            let remote_templates = rt.list();
            let remote_sessions = rs.recover();
            report.templates = remote_templates.len() as u32;
            report.sessions = remote_sessions.len() as u32;
            if !fresh {
                let _ = Merge::merge_remote(&lt, &ls, remote_templates, remote_sessions)?;
            }
        }
        if import_keys {
            // 鍵と identity/ を入れた後、署名用の証明書を読み直す
            let _ = self.env.identity.reload();
        }
        let _ = Value::Null;
        Ok(report)
    }
}

fn copy_if_absent(src: &Path, dest: &Path, counter: &mut u32) -> Result<(), Event> {
    if dest.exists() {
        return Ok(());
    }
    if let Some(p) = dest.parent() {
        std::fs::create_dir_all(p).map_err(|_| sto(6))?;
    }
    std::fs::copy(src, dest).map_err(|_| sto(6))?;
    *counter += 1;
    Ok(())
}

/// `a` が `b` より新しい版か（`x.y.z`）。
pub fn semver_newer(a: &str, b: &str) -> bool {
    let p = |s: &str| -> Vec<u64> {
        s.split('-')
            .next()
            .unwrap_or("")
            .split('.')
            .map(|x| x.parse().unwrap_or(0))
            .collect()
    };
    p(a) > p(b)
}
