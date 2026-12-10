// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 控えの取り込み（第8章 5.3・5.4。B-241・B-242。段1設計 決め21〜24・31・33、段2設計 6）。選んだファイルから
//! 同じ連なりの全体と差分を集め、全部を一時の場所に展開して照らし、連鎖を確かめてから当てる。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use core_common::error::{Arg, Event};
use core_identity::keystore::Pkcs8Pair;
use core_store::archive::ZipLimits;
use core_store::chain::{all_streams, Chain, ClockSource, Row};
use core_store::paths::Paths;
use core_store::schema::Schema;
use core_store::settings::SettingEntry;
use core_store::space::free_space;
use core_work::merge::Merge;
use core_work::sessions::Sessions;
use core_work::templates::Templates;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::container::{self, Secret};
use crate::destinations::{list_backups, Destinations};
use crate::job::{is_cancelled, Job, Meter};
use crate::manifest::{newer_than_us, BackupKind, Manifest};
use crate::recovery::RecoveryKey;
use crate::writer::{clear_progress, write_progress, Phase, Progress, Restoring, Writer};
use crate::{
    bak, now, rfc3339, sto, BackupEnv, MAX_ENTRIES, SCHEMA_MANIFEST, SCHEMA_PROGRESS, STAGE_MARGIN,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum MergePolicy {
    /// 記録がない（新しい端末）：そのまま取り込む。
    Fresh,
    /// 同じ個人のルート：統合する（5.4 の規則）。
    SameRoot,
    /// 違う個人のルート：先に今の記録の控えを作ってから置き換える（呼ぶ側が選ぶ）。
    ReplaceAfterBackup,
    Cancel,
}

impl MergePolicy {
    fn name(self) -> &'static str {
        match self {
            MergePolicy::Fresh => "fresh",
            MergePolicy::SameRoot => "same_root",
            MergePolicy::ReplaceAfterBackup => "replace_after_backup",
            MergePolicy::Cancel => "cancel",
        }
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
    /// 確かめに通らず置かなかった連鎖（段1設計 決め24。第8章 5.3 の7）。
    #[serde(default)]
    pub rejected_streams: Vec<String>,
    /// 読めず置かなかった記録（データの置き場からの相対の道）。
    #[serde(default)]
    pub rejected_files: Vec<String>,
    /// 当てた控えの `seq`（連なりの順）。
    #[serde(default)]
    pub applied_seqs: Vec<u32>,
    /// 同じルートの当て方で、控えの身元を比べて入れた結果（決め44、core-identity の決め21）。
    #[serde(default)]
    pub identity: Option<core_identity::identity::AdoptOutcome>,
    /// 控えの身元を入れなかった理由の番号（AUT-013・AUT-014 等）。
    #[serde(default)]
    pub identity_error: Option<String>,
}

/// 開いた控え（一時のファイルを持たない）。
pub struct Opened {
    pub manifest: Manifest,
    pub secret_key: Zeroizing<String>,
    pub path: PathBuf,
}

impl std::fmt::Debug for Opened {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Opened")
            .field("manifest", &self.manifest)
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

/// 選んだファイルの連なり（`seq` の順。欠けの手前まで）と、最初の欠け（段1設計 決め22・23）。
#[derive(Clone, Debug)]
pub struct ChainPlan {
    pub files: Vec<(PathBuf, Manifest)>,
    pub missing: Option<u32>,
}

/// 置き換え・新しい端末で移して当てる名（第8章 2.1 の「含む」のうち設定と参照情報を除く物）。
const MOVED: [&str; 10] = [
    "identity",
    "works",
    "cases",
    "approvals",
    "templates",
    "assets",
    "sessions",
    "consent.json",
    "peers.json",
    "chain-heads.json",
];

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

/// 名の付け替えで置く（同じファイルシステム。親を作る）。
fn place(src: &Path, dest: &Path) -> Result<(), Event> {
    if let Some(p) = dest.parent() {
        std::fs::create_dir_all(p).map_err(|_| sto(6))?;
    }
    std::fs::rename(src, dest).map_err(|_| sto(6))
}

fn remove_any(p: &Path) {
    if p.is_dir() {
        let _ = std::fs::remove_dir_all(p);
    } else if p.exists() {
        let _ = std::fs::remove_file(p);
    }
}

fn bak10(seq: u32) -> Event {
    Event {
        args: vec![Arg::Number(i64::from(seq))],
        ..bak(10)
    }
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

pub struct Reader<'a> {
    pub env: &'a BackupEnv,
    job: Job,
    /// 試験だけ：この段の後で失敗させる。
    #[cfg(test)]
    pub(crate) fail_at: Option<Phase>,
    /// 試験だけ：データの置き場の空きをこの値と見る。
    #[cfg(test)]
    pub(crate) free_override: Option<u64>,
}

impl<'a> Reader<'a> {
    pub fn new(env: &'a BackupEnv) -> Reader<'a> {
        Reader {
            env,
            job: Job::default(),
            #[cfg(test)]
            fail_at: None,
            #[cfg(test)]
            free_override: None,
        }
    }

    /// 進みと取り消し（段1設計 決め43）。取り消しは今の記録に触れる前（展開と置き換えの前の控え）だけ受ける。
    pub fn with_job(mut self, job: Job) -> Reader<'a> {
        self.job = job;
        self
    }

    fn free_of(&self, dir: &Path) -> u64 {
        #[cfg(test)]
        if let Some(f) = self.free_override {
            return f;
        }
        free_space(dir).unwrap_or(u64::MAX)
    }

    /// 形・記録の版・アプリの版が自分より新しければ BAK-005（第8章 5.3 の3）。
    pub(crate) fn check_versions(&self, m: &Manifest) -> Result<(), Event> {
        if m.schema != SCHEMA_MANIFEST
            || newer_than_us(m)
            || semver_newer(&m.app_version, &self.env.app_version)
        {
            return Err(bak(5));
        }
        Ok(())
    }

    /// B-241 の前半（5.3 の1〜3）：開いて目録を読む。中身は照らさない（照らすのは取り込みの展開）。
    pub fn open(&self, path: &Path, secret: &Secret<'_>) -> Result<Opened, Event> {
        let secret_key = container::open_identity(path, secret)?;
        let manifest = container::read_manifest(path, &secret_key)?;
        self.check_versions(&manifest)?;
        Ok(Opened {
            manifest,
            secret_key,
            path: path.to_path_buf(),
        })
    }

    /// 5.3 の5：今の端末の扱い。違う個人のルートは BAK-007（呼ぶ側が `ReplaceAfterBackup` か `Cancel` を選ぶ）。
    pub fn classify(&self, manifest: &Manifest) -> Result<MergePolicy, Event> {
        match self.env.identity.current() {
            None => Ok(MergePolicy::Fresh),
            Some(id) if id.notice_code.display() == manifest.notice_code => {
                Ok(MergePolicy::SameRoot)
            }
            Some(_) => Err(bak(7)),
        }
    }

    /// 選んだファイルと同じフォルダーから同じ連なりの全体と差分を集める（段1設計 決め22・23）。合言葉は選んだ
    /// ファイルの `recovery.age` で1度だけ開き、得た秘密鍵でほかを開く（開けない物は飛ばす）。
    pub fn plan_chain(
        &self,
        picked: &Path,
        secret: &Secret<'_>,
    ) -> Result<(ChainPlan, Zeroizing<String>), Event> {
        let key = container::open_identity(picked, secret)?;
        let pm = container::read_manifest(picked, &key)?;
        self.check_versions(&pm)?;
        let dir = picked.parent().unwrap_or(Path::new("."));
        let mut found: Vec<(PathBuf, Manifest)> = vec![(picked.to_path_buf(), pm.clone())];
        for b in list_backups(dir) {
            if b.path == picked {
                continue;
            }
            let Ok(m) = container::read_manifest(&b.path, &key) else {
                continue;
            };
            if m.chain_id == pm.chain_id && m.seq < pm.seq {
                self.check_versions(&m)?;
                found.push((b.path, m));
            }
        }
        found.sort_by_key(|(_, m)| m.seq);
        found.dedup_by_key(|(_, m)| m.seq);
        let mut files = Vec::new();
        let mut missing = None;
        let mut prev: Option<String> = None;
        for (expected, (p, m)) in (1u32..).zip(found) {
            let ok = m.seq == expected
                && (m.seq != 1 || m.kind == BackupKind::Full)
                && (m.seq == 1 || m.parent_sha256 == prev);
            if !ok {
                missing = Some(expected);
                break;
            }
            prev = Some(m.sha256());
            files.push((p, m));
        }
        Ok((ChainPlan { files, missing }, key))
    }

    fn up_to_gap(plan: ChainPlan, stop_at_gap: bool) -> Result<Vec<(PathBuf, Manifest)>, Event> {
        if let Some(n) = plan.missing {
            if !stop_at_gap || plan.files.is_empty() {
                return Err(bak10(n));
            }
        }
        Ok(plan.files)
    }

    /// B-241：5.3 の順。`chosen` は BAK-007 の後に呼ぶ側が選んだ扱い、`stop_at_gap` は BAK-010 の後に
    /// 欠けの手前までで戻すか。
    pub fn restore(
        &self,
        picked: &Path,
        secret: &Secret<'_>,
        chosen: Option<MergePolicy>,
        stop_at_gap: bool,
    ) -> Result<RestoreReport, Event> {
        let (plan, key) = self.plan_chain(picked, secret)?;
        let files = Self::up_to_gap(plan, stop_at_gap)?;
        let policy = match chosen {
            Some(MergePolicy::Cancel) => return Err(bak(7)),
            Some(p) => p,
            None => self.classify(&files[0].1)?,
        };
        if policy == MergePolicy::ReplaceAfterBackup {
            self.pre_backup()?;
        }
        let blob = container::read_recovery_blob(picked).ok();
        self.apply_chain(&files, &key, policy, true, blob.as_deref(), picked)
    }

    /// 置き換えの前に、届く置き場に今の記録の全体の控えを1つ作る（段1設計 決め21）。
    fn pre_backup(&self) -> Result<(), Event> {
        let mut last = bak(9);
        for d in Destinations::new(self.env).all() {
            if !d.reachable() {
                continue;
            }
            match Writer::new(self.env)
                .with_job(self.job.clone())
                .create(&d, BackupKind::Full)
            {
                Ok(_) => return Ok(()),
                // 取り消しは他の置き場で試さずに止める（何も退けていない）
                Err(e) if is_cancelled(&e) => return Err(e),
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    /// B-242：引き継ぎの窓の中で回復の鍵で開く（第1章 13、第8章 5.3。段1設計 決め31）。鍵は入れない。
    pub fn open_as_successor(
        &self,
        picked: &Path,
        recovery_key: &str,
    ) -> Result<RestoreReport, Event> {
        let (plan, key) = self.plan_chain(picked, &Secret::RecoveryKey(recovery_key))?;
        let files = Self::up_to_gap(plan, false)?;
        // 引き継ぎの置き場は控えの写し。同じルートの新しい控えで開き直す時も揃えずに置き換える（鍵が無く、
        // 揃えで先端を署名し直せない）。
        let policy = match self.env.identity.current() {
            None => MergePolicy::Fresh,
            Some(id) if id.notice_code.display() == files[0].1.notice_code => MergePolicy::Fresh,
            Some(_) => return Err(bak(7)),
        };
        let mut r = self.apply_chain(&files, &key, policy, false, None, picked)?;
        let marker = serde_json::json!({
            "notice_code": files[0].1.notice_code,
            "opened_at": rfc3339(now()),
            "source": picked.to_string_lossy(),
        });
        std::fs::create_dir_all(self.env.paths.state_dir()).map_err(|_| sto(6))?;
        core_common::atomic::replace_file(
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

    /// 5.3 の4〜7：連なりを展開して照らし、連鎖を確かめ、扱いで当てる。
    fn apply_chain(
        &self,
        files: &[(PathBuf, Manifest)],
        key: &str,
        policy: MergePolicy,
        with_keys: bool,
        recovery_blob: Option<&[u8]>,
        source: &Path,
    ) -> Result<RestoreReport, Event> {
        let data_dir = self.env.paths.data_dir().to_path_buf();
        let total: u64 = files.iter().map(|(_, m)| m.total_size()).sum();
        let free = self.free_of(&data_dir);
        if free < total.saturating_add(STAGE_MARGIN) {
            return Err(bak(8));
        }
        let work = uuid::Uuid::now_v7().to_string();
        let stage = self.env.stage_root().join(&work);
        std::fs::create_dir_all(&stage).map_err(|_| sto(6))?;
        let mut prog = Restoring {
            temp_dir: stage.to_string_lossy().into_owned(),
            source: source.to_string_lossy().into_owned(),
            phase: Some(Phase::Staged),
            policy: Some(policy.name().into()),
            aside_dir: None,
        };
        self.progress(&prog)?;
        let r = (|| -> Result<RestoreReport, Event> {
            let keys = self.stage(files, key, &stage, free.saturating_sub(STAGE_MARGIN))?;
            let rejected = self.inspect_stage(&stage)?;
            // ここまでが今の記録に触れる前（この後の段は取り消しを受けない。決め43）
            self.job.check()?;
            match policy {
                MergePolicy::Fresh | MergePolicy::ReplaceAfterBackup => self.apply_replacing(
                    &stage,
                    &keys,
                    policy,
                    with_keys,
                    key,
                    recovery_blob,
                    &mut prog,
                    rejected,
                    &work,
                ),
                MergePolicy::SameRoot => {
                    let mut rep =
                        self.apply_same_root(&stage, with_keys, key, recovery_blob, rejected)?;
                    // 行を当てた後に控えの身元を比べて入れる（core-identity の段2設計の監査 DJ3、決め44）
                    self.adopt_staged_identity(&stage, &keys, &mut rep);
                    Ok(rep)
                }
                MergePolicy::Cancel => Err(bak(7)),
            }
        })();
        let _ = std::fs::remove_dir_all(&stage);
        clear_progress(self.env);
        let mut rep = r?;
        rep.applied_seqs = files.iter().map(|(_, m)| m.seq).collect();
        Ok(rep)
    }

    fn progress(&self, r: &Restoring) -> Result<(), Event> {
        write_progress(
            self.env,
            &Progress {
                schema: SCHEMA_PROGRESS.into(),
                started_at: rfc3339(now()),
                creating: None,
                restoring: Some(r.clone()),
            },
        )
    }

    /// 連なりの順に開いて照らしながら一時の場所へ（後の物が前を上書き）。鍵は記憶に（段1設計 決め20・21）。
    pub(crate) fn stage(
        &self,
        files: &[(PathBuf, Manifest)],
        key: &str,
        stage: &Path,
        max_total: u64,
    ) -> Result<BTreeMap<String, Zeroizing<Vec<u8>>>, Event> {
        let mut keys: BTreeMap<String, Zeroizing<Vec<u8>>> = BTreeMap::new();
        let total: u64 = files.iter().map(|(_, m)| m.total_size()).sum();
        let mut meter = Meter::new(&self.job, total, total);
        for (p, m) in files {
            self.job.check()?;
            let mut a = container::open_inner(p, key)?;
            container::check_inner(
                &mut a,
                m,
                ZipLimits {
                    max_entries: MAX_ENTRIES,
                    max_total_bytes: max_total.max(1),
                },
                &mut |entry, r| {
                    self.job.check()?;
                    meter.add(entry.size);
                    if entry.path.starts_with("keys/") {
                        let mut b = Zeroizing::new(Vec::new());
                        r.read_to_end(&mut b).map_err(|_| bak(6))?;
                        keys.insert(entry.path.clone(), b);
                        return Ok(());
                    }
                    let Some(rel) = entry.path.strip_prefix("data/") else {
                        return Err(bak(6));
                    };
                    let dest = stage.join(rel);
                    if let Some(pp) = dest.parent() {
                        std::fs::create_dir_all(pp).map_err(|_| sto(6))?;
                    }
                    let mut out = std::fs::File::create(&dest).map_err(|_| sto(6))?;
                    std::io::copy(r, &mut out).map_err(|_| bak(6))?;
                    Ok(())
                },
            )?;
        }
        meter.finish();
        Ok(keys)
    }

    /// 一時の場所の連鎖を書き換えずに確かめ、通らない stream を除く（段1設計 決め24）。行のルートは控えの身元
    /// （一時の場所の `identity/`。鍵は読まない）で見る（決め45。無ければ今の端末の身元）。
    fn inspect_stage(&self, stage: &Path) -> Result<Vec<String>, Event> {
        let inspect_tmp = self
            .env
            .paths
            .cache_dir()
            .join("restore-inspect")
            .join(uuid::Uuid::now_v7().to_string());
        let sp = Paths::new(stage, &inspect_tmp, &inspect_tmp);
        let clock = |dir: &Path| -> Result<core_common::clock::Clock, Event> {
            std::fs::create_dir_all(dir).map_err(|_| sto(6))?;
            Ok(core_common::clock::Clock::open(
                dir,
                self.env.schema.clone(),
                Box::new(core_common::clock::OsMonotonic),
            ))
        };
        let signer: std::sync::Arc<dyn core_store::jws::RecordSigner> =
            match self.staged_signer(stage, &inspect_tmp, clock(&inspect_tmp.join("state-id"))?) {
                Some(s) => s,
                None => self.env.identity.signer(),
            };
        let chain = Chain::with_clock(
            sp,
            signer,
            self.env.schema.clone(),
            ClockSource::Own(clock(&inspect_tmp.join("state"))?),
        );
        let mut rejected = Vec::new();
        for s in all_streams(stage) {
            let r = chain.inspect(&s)?;
            // 控えの身元のルートで確かめられない行（他人の鍵の行）も、隔離・切れ・先端の不一致と同じく移さない
            if !r.quarantined.is_empty()
                || !r.head_mismatch.is_empty()
                || !r.broken.is_empty()
                || !r.untrusted.is_empty()
            {
                let _ = std::fs::remove_file(stage.join(format!("{s}.jsonl")));
                let _ = std::fs::remove_file(stage.join(format!("{s}.sig")));
                rejected.push(s);
            }
        }
        let _ = std::fs::remove_dir_all(&inspect_tmp);
        Ok(rejected)
    }

    /// 別の端末の控えを当てる（決め44 の追いつき）：同じルートの当て方で、鍵と回復の鍵は入れず、控えの身元が新しければ
    /// 入れる。`files` は同じ連なりの当てる差分（新しい連なりは全体から）。
    pub fn apply_other(
        &self,
        files: &[(PathBuf, Manifest)],
        key: &str,
        source: &Path,
    ) -> Result<RestoreReport, Event> {
        self.apply_chain(files, key, MergePolicy::SameRoot, false, None, source)
    }

    /// 控えの目録の署名（決め44）：目録と、`manifest.jws` が自分の今か過去のルート（鍵で）に連なるか、自分のルートから
    /// 漏れの疑いでない作り直しの宣言（自分の履歴と控えの中の履歴の物）でたどれるルートに連なるか。署名の無い控えは偽。
    pub fn signed_manifest(&self, path: &Path, key: &str) -> Result<(Manifest, bool), Event> {
        let mut inner = container::open_inner(path, key)?;
        let manifest = container::read_manifest_from(&mut inner)?;
        let Some((bytes, jws)) = container::read_manifest_signature(&mut inner)? else {
            return Ok((manifest, false));
        };
        let root = core_store::jws::verify(&jws, &bytes)
            .ok()
            .and_then(|h| core_store::jws::x5c_der(&h).ok())
            .and_then(|c| c.get(1).cloned());
        let Some(root) = root else {
            return Ok((manifest, false));
        };
        if self.env.identity.is_own_root(&root).is_some() {
            return Ok((manifest, true));
        }
        let Some(me) = self.env.identity.current() else {
            return Ok((manifest, false));
        };
        let pool: Vec<core_store::transition::Transition> = self
            .env
            .identity
            .root_transitions()
            .into_iter()
            .chain(container::read_transitions(&mut inner))
            .filter_map(|v| serde_json::from_value(v).ok())
            .collect();
        let Ok(from) = core_store::jws::root_fingerprint(&me.root_cert) else {
            return Ok((manifest, false));
        };
        let ok = core_store::transition::transition_path(&from, &root, &pool).is_some_and(|p| {
            p.iter().all(|t| {
                core_store::transition::open(t).is_some_and(|(_, _, h)| {
                    h.reason != core_store::transition::TransitionReason::SuspectedLeak
                })
            })
        });
        Ok((manifest, ok))
    }

    /// 控えの身元が新しければ入れる（決め44、core-identity の決め21）：一時の場所の `identity/` と記憶の鍵で使い捨ての
    /// 身元を開き、`export_received` を今の身元の `adopt` に渡す。結果は報告に（入れない理由は番号）。
    fn adopt_staged_identity(
        &self,
        stage: &Path,
        keys: &BTreeMap<String, Zeroizing<Vec<u8>>>,
        rep: &mut RestoreReport,
    ) {
        let (Some(root), Some(signing)) =
            (keys.get("keys/root.pkcs8"), keys.get("keys/signing.pkcs8"))
        else {
            return;
        };
        if !stage.join("identity").join("root.der").is_file() {
            return;
        }
        let tmp = self
            .env
            .paths
            .cache_dir()
            .join("restore-identity")
            .join(uuid::Uuid::now_v7().to_string());
        let r = (|| -> Result<core_identity::identity::ReceivedIdentity, Event> {
            std::fs::create_dir_all(tmp.join("state")).map_err(|_| sto(6))?;
            let ks = std::sync::Arc::new(core_identity::keystore::Keystore::memory());
            ks.import_keys(&Pkcs8Pair {
                root: root.clone(),
                signing: signing.clone(),
            })?;
            let staged = core_identity::identity::IdentityStore::open(
                Paths::new(stage, &tmp, &tmp),
                ks,
                self.env.schema.clone(),
                ClockSource::Own(core_common::clock::Clock::open(
                    &tmp.join("state"),
                    self.env.schema.clone(),
                    Box::new(core_common::clock::OsMonotonic),
                )),
            )?;
            staged.export_received()
        })();
        let _ = std::fs::remove_dir_all(&tmp);
        match r.and_then(|r| self.env.identity.adopt(&r)) {
            Ok(o) => rep.identity = Some(o),
            Err(e) => rep.identity_error = Some(e.number_text()),
        }
    }

    /// 控えの身元の署名者（決め45）：一時の場所の `identity/root.der` と過去のルートを、使い捨ての鍵保管で開く（鍵は
    /// 読まず、今と過去のルートだけを使う）。`identity/` が無い・開けない時は `None`。
    fn staged_signer(
        &self,
        stage: &Path,
        tmp: &Path,
        clock: core_common::clock::Clock,
    ) -> Option<std::sync::Arc<dyn core_store::jws::RecordSigner>> {
        if !stage.join("identity").join("root.der").is_file() {
            return None;
        }
        let store = core_identity::identity::IdentityStore::open(
            Paths::new(stage, tmp, tmp),
            std::sync::Arc::new(core_identity::keystore::Keystore::memory()),
            self.env.schema.clone(),
            ClockSource::Own(clock),
        )
        .ok()?;
        store.current()?;
        Some(store.signer())
    }

    /// 形の名を持つ記録を読み口で上げて書き口で書く。読めなければ偽。
    fn put_record(&self, src: &Path, dest: &Path) -> Result<bool, Event> {
        let Ok(bytes) = std::fs::read(src) else {
            return Ok(false);
        };
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
            return Ok(false);
        };
        let Some((name, _)) = Schema::version_of(&v) else {
            return Ok(false);
        };
        match self.env.schema.read_record(src, &name) {
            Ok(Some(r)) if !r.newer => {
                let Some((n, ver)) = Schema::version_of(&r.value) else {
                    return Ok(false);
                };
                if let Some(p) = dest.parent() {
                    std::fs::create_dir_all(p).map_err(|_| sto(6))?;
                }
                self.env
                    .schema
                    .write_record(dest, &format!("{n}/{ver}"), &r.value)?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    /// 形の名を持つ JSON か（記録は B-024、ほかは名の付け替え。段1設計 決め25）。
    fn is_record(path: &Path) -> bool {
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            return false;
        }
        std::fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            .and_then(|v| Schema::version_of(&v))
            .is_some()
    }

    fn settings_entries(path: &Path) -> Option<BTreeMap<String, SettingEntry>> {
        #[derive(Deserialize)]
        struct File {
            entries: BTreeMap<String, SettingEntry>,
        }
        std::fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice::<File>(&b).ok())
            .map(|f| f.entries)
    }

    /// 新しい端末・置き換え（段1設計 決め21）：今の物を脇へ移し、当て、鍵は最後。失敗すれば戻す。
    #[allow(clippy::too_many_arguments)]
    fn apply_replacing(
        &self,
        stage: &Path,
        keys: &BTreeMap<String, Zeroizing<Vec<u8>>>,
        policy: MergePolicy,
        with_keys: bool,
        key: &str,
        recovery_blob: Option<&[u8]>,
        prog: &mut Restoring,
        rejected: Vec<String>,
        work: &str,
    ) -> Result<RestoreReport, Event> {
        let data = self.env.paths.data_dir().to_path_buf();
        let aside = self.env.aside_dir(work);
        std::fs::create_dir_all(&aside).map_err(|_| sto(6))?;
        let settings_before = self.env.settings.all();
        let _ = std::fs::copy(data.join("settings.json"), aside.join("settings.json"));
        // 移す途中で落ちても、脇にある物を戻すだけで済むよう、段は移し終えてから進める
        prog.aside_dir = Some(aside.to_string_lossy().into_owned());
        self.progress(prog)?;
        let moved = (|| -> Result<(), Event> {
            for n in MOVED {
                let p = data.join(n);
                if p.exists() {
                    std::fs::rename(&p, aside.join(n)).map_err(|_| sto(6))?;
                }
            }
            Ok(())
        })();
        if let Err(e) = moved {
            self.move_back_only(&aside);
            let _ = std::fs::remove_dir_all(&aside);
            return Err(e);
        }
        prog.phase = Some(Phase::MovedAside);
        self.progress(prog)?;
        let applied = (|| -> Result<RestoreReport, Event> {
            let mut rep = RestoreReport {
                policy: Some(policy),
                rejected_streams: rejected,
                ..Default::default()
            };
            let mut files = Vec::new();
            walk(stage, stage, &mut files);
            files.sort();
            let mut settings_file = None;
            for (rel, src) in files {
                if rel.starts_with("state/") {
                    continue;
                }
                if rel == "settings.json" {
                    settings_file = Some(src);
                    continue;
                }
                let dest = data.join(&rel);
                if rel.ends_with(".jsonl") || rel.ends_with(".sig") {
                    if rel.ends_with(".jsonl") {
                        rep.rows_added += std::fs::read(&src)
                            .map(|b| b.split(|c| *c == b'\n').filter(|l| !l.is_empty()).count())
                            .unwrap_or(0) as u32;
                    }
                    place(&src, &dest)?;
                    continue;
                }
                if dest.exists() {
                    // 参照情報の版・原本は同じ名なら同じ中身
                    continue;
                }
                if rel.starts_with("originals/") {
                    place(&src, &dest)?;
                    rep.originals += 1;
                    continue;
                }
                if Self::is_record(&src) {
                    if self.put_record(&src, &dest)? {
                        rep.files_copied += 1;
                    } else {
                        rep.rejected_files.push(rel);
                    }
                } else {
                    place(&src, &dest)?;
                    rep.files_copied += 1;
                }
            }
            if let Some(entries) = settings_file.as_deref().and_then(Self::settings_entries) {
                rep.settings = self.env.settings.adopt_remote(entries)?;
            }
            prog.phase = Some(Phase::Applied);
            self.progress(prog)?;
            #[cfg(test)]
            if self.fail_at == Some(Phase::Applied) {
                return Err(sto(6));
            }
            if with_keys {
                if let (Some(root), Some(signing)) =
                    (keys.get("keys/root.pkcs8"), keys.get("keys/signing.pkcs8"))
                {
                    self.env.keystore.import_keys(&Pkcs8Pair {
                        root: root.clone(),
                        signing: signing.clone(),
                    })?;
                    rep.keys_imported = true;
                }
                for (k, b) in keys {
                    if let Some(id) = k.strip_prefix("keys/tsa/") {
                        self.env.keystore.set_secret(&format!("tsa-{id}"), b)?;
                    }
                }
                RecoveryKey::adopt(self.env, key, recovery_blob)?;
                prog.phase = Some(Phase::KeysImported);
                self.progress(prog)?;
                let _ = self.env.identity.reload();
            }
            Ok(rep)
        })();
        match applied {
            Ok(mut rep) => {
                // 新しい端末：この端末で今した同意は残す（第12章 DD-12-3）
                if policy == MergePolicy::Fresh && aside.join("consent.json").is_file() {
                    remove_any(&data.join("consent.json"));
                    let _ = std::fs::rename(aside.join("consent.json"), data.join("consent.json"));
                }
                let _ = std::fs::remove_dir_all(&aside);
                if policy == MergePolicy::ReplaceAfterBackup {
                    rep.applied.push("replaced".into());
                }
                Ok(rep)
            }
            Err(e) => {
                if prog.phase != Some(Phase::KeysImported) {
                    self.put_back(&aside);
                    let _ = self.env.settings.adopt_remote(settings_before);
                }
                let _ = std::fs::remove_dir_all(&aside);
                Err(e)
            }
        }
    }

    /// 移す途中の戻し：脇にある物だけを戻す（まだ何も当てていないので、置き場の物は消さない）。
    fn move_back_only(&self, aside: &Path) {
        let data = self.env.paths.data_dir();
        for n in MOVED {
            let a = aside.join(n);
            if a.exists() && !data.join(n).exists() {
                let _ = std::fs::rename(&a, data.join(n));
            }
        }
    }

    /// 移し終えた後の戻し：当てた物を消し、脇へ移した物を戻す。
    fn put_back(&self, aside: &Path) {
        let data = self.env.paths.data_dir();
        for n in MOVED {
            remove_any(&data.join(n));
            let a = aside.join(n);
            if a.exists() {
                let _ = std::fs::rename(&a, data.join(n));
            }
        }
    }

    /// 同じルートの揃え（第8章 5.4 の規則。確かめの済んだ行を足すだけで、何度当てても同じ）。
    fn apply_same_root(
        &self,
        stage: &Path,
        with_keys: bool,
        key: &str,
        recovery_blob: Option<&[u8]>,
        rejected: Vec<String>,
    ) -> Result<RestoreReport, Event> {
        let data = self.env.paths.data_dir().to_path_buf();
        let mut rep = RestoreReport {
            policy: Some(MergePolicy::SameRoot),
            rejected_streams: rejected,
            ..Default::default()
        };
        for s in all_streams(stage) {
            let text =
                std::fs::read_to_string(stage.join(format!("{s}.jsonl"))).map_err(|_| sto(7))?;
            let rows: Vec<Row> = text
                .lines()
                .filter(|l| !l.trim().is_empty())
                .filter_map(|l| serde_json::from_str(l).ok())
                .collect();
            let mr = self.env.chain.merge_rows(&s, rows)?;
            rep.rows_added += mr.added;
            rep.rows_rejected
                .extend(mr.rejected.iter().map(|q| (s.clone(), *q)));
            rep.rows_skipped
                .extend(mr.skipped.iter().map(|q| (s.clone(), *q)));
        }
        let mut files = Vec::new();
        walk(stage, stage, &mut files);
        files.sort();
        let mut settings_file = None;
        for (rel, src) in files {
            if rel.starts_with("state/") || rel.ends_with(".jsonl") || rel.ends_with(".sig") {
                continue;
            }
            if rel == "settings.json" {
                settings_file = Some(src);
                continue;
            }
            if matches!(
                rel.as_str(),
                "consent.json"
                    | "peers.json"
                    | "chain-heads.json"
                    | "identity/profile.json"
                    | "identity/epoch.json"
                    | "identity/draft.json"
                    | "identity/key.age"
            ) {
                continue;
            }
            if rel.starts_with("templates/") || rel.starts_with("sessions/") {
                // 揃え方は core-work（下）。手元に無い作業・テンプレートのファイルは置く
                let top: PathBuf =
                    data.join(rel.splitn(3, '/').take(2).collect::<Vec<_>>().join("/"));
                if top.exists() {
                    continue;
                }
            }
            let dest = data.join(&rel);
            if dest.exists() {
                continue;
            }
            if rel.starts_with("originals/") {
                place(&src, &dest)?;
                rep.originals += 1;
            } else if Self::is_record(&src) {
                if self.put_record(&src, &dest)? {
                    rep.files_copied += 1;
                } else {
                    rep.rejected_files.push(rel);
                }
            } else {
                place(&src, &dest)?;
                rep.files_copied += 1;
            }
        }
        if let Some(entries) = settings_file.as_deref().and_then(Self::settings_entries) {
            rep.settings = self.env.settings.merge_remote(entries)?;
        }
        if stage.join("templates").is_dir() || stage.join("sessions").is_dir() {
            let rt = Templates::new(stage, self.env.schema.clone());
            let rs = Sessions::new(stage, self.env.schema.clone());
            let lt = Templates::new(&data, self.env.schema.clone());
            let ls = Sessions::new(&data, self.env.schema.clone());
            let remote_templates = rt.list();
            // 作業は写真の記録まで読む（`recover()` は見出しだけで、`merge_remote` の `put_raw` は写真の無い作業として
            // 書き直す。段1設計 決め46）。読めない作業は飛ばして他を続ける（BM23）
            let remote_sessions: Vec<_> = rs
                .recover()
                .iter()
                .filter_map(|h| rs.load(&h.id).ok())
                .collect();
            rep.templates = remote_templates.len() as u32;
            rep.sessions = remote_sessions.len() as u32;
            let _ = Merge::merge_remote(&lt, &ls, remote_templates, remote_sessions)?;
        }
        if with_keys {
            RecoveryKey::adopt(self.env, key, recovery_blob)?;
        }
        Ok(rep)
    }

    /// 起動の掃除（段1設計 決め21）：鍵を入れる前の段なら当てた物を消して戻し、後の段なら脇の物を消して終える。
    pub fn recover_after_crash(env: &BackupEnv, r: &Restoring) -> Vec<PathBuf> {
        let mut removed = Vec::new();
        let reader = Reader::new(env);
        if let Some(a) = &r.aside_dir {
            let aside = PathBuf::from(a);
            match r.phase {
                Some(Phase::Staged) | None => reader.move_back_only(&aside),
                Some(Phase::MovedAside) | Some(Phase::Applied) => {
                    reader.put_back(&aside);
                    if let Some(entries) = Self::settings_entries(&aside.join("settings.json")) {
                        let _ = env.settings.adopt_remote(entries);
                    }
                }
                Some(Phase::KeysImported) => {}
            }
            if aside.exists() && std::fs::remove_dir_all(&aside).is_ok() {
                removed.push(aside);
            }
        }
        let t = PathBuf::from(&r.temp_dir);
        if t.exists() && std::fs::remove_dir_all(&t).is_ok() {
            removed.push(t);
        }
        removed
    }
}
