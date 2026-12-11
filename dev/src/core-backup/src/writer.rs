// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 控えの作成（第8章 5.2 の順。段1設計 決め20・27・29・36・38・42、段2設計 5）。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use core_common::error::{Category, Event};
use core_common::hash::hex;
use core_sign::works::Works;
use core_store::snapshot::{mtime_ns, SnapFile};
use core_store::space::free_space;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use zeroize::Zeroizing;

use crate::container;
use crate::destinations::Dest;
use crate::job::{create_lock, is_cancelled, Job, Meter};
use crate::manifest::{plan_originals, selects, walk_selected, BackupKind, Manifest};
use crate::recovery::{wrapped_blob, RecoveryKey};
use crate::{
    bak, keys, now, rfc3339, sha256_hex, sto, BackupEnv, EXT, MAX_ENTRIES, SCHEMA_DEST_STATE,
    SCHEMA_PROGRESS,
};

/// 同じ名が有る時に1秒ずつ進める回数の上限（置き場に同じ名が並び続けても止まる）。
const MAX_NAME_TRIES: u32 = 1000;

/// 中断の印 `state/backup-progress.json`（`nrsd.backup_progress/1`）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    pub schema: String,
    pub started_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creating: Option<Creating>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restoring: Option<Restoring>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Creating {
    pub temp_path: String,
    pub dest_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snap_dir: Option<String>,
}

/// 取り込みの段（段1設計 決め21）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Staged,
    MovedAside,
    Applied,
    KeysImported,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Restoring {
    /// 展開の一時の場所（`state/restore-stage/<作業>`）。
    pub temp_dir: String,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<Phase>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aside_dir: Option<String>,
}

pub fn write_progress(env: &BackupEnv, p: &Progress) -> Result<(), Event> {
    let v = serde_json::to_value(p).map_err(|_| sto(6))?;
    std::fs::create_dir_all(env.paths.state_dir()).map_err(|_| sto(6))?;
    env.schema
        .write_record(&env.progress_path(), SCHEMA_PROGRESS, &v)
}

pub fn read_progress(env: &BackupEnv) -> Option<Progress> {
    match env
        .schema
        .read_record(&env.progress_path(), "nrsd.backup_progress")
    {
        Ok(Some(r)) => serde_json::from_value(r.value).ok(),
        _ => None,
    }
}

pub fn clear_progress(env: &BackupEnv) {
    let _ = std::fs::remove_file(env.progress_path());
}

/// `known` の1つ（段2設計 1。決め42）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Known {
    pub sha256: String,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default)]
    pub mtime_ns: Option<i128>,
}

/// 置き場の控えの目録の要点（段1設計 決め39）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seen {
    pub size: u64,
    /// 回復の鍵で開けたか（開けない物は他の人の控え、または壊れた控え）。
    #[serde(default)]
    pub readable: bool,
    #[serde(default)]
    pub kind: Option<BackupKind>,
    #[serde(default)]
    pub notice_code: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub chain_id: Option<String>,
    #[serde(default)]
    pub seq: Option<u32>,
    /// 控えを作った端末の番号（決め44 の追いつき）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    /// 目録の署名が自分の（今か過去か、宣言でたどれる）ルートに連なるか（決め44）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signed: Option<bool>,
}

/// 別の端末の控えをどこまで当てたか（決め44）：その端末の連なりと当てた最後の `seq`。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaughtUp {
    pub chain_id: String,
    pub seq: u32,
}

/// 置き場ごとの状態 `state/backup/<置き場の番号>/state.json`（`nrsd.backup_dest_state/1`。段1設計 決め34）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DestState {
    #[serde(default)]
    pub chain_public: Option<String>,
    #[serde(default)]
    pub last_manifest: Option<Manifest>,
    #[serde(default)]
    pub last_manifest_sha256: Option<String>,
    /// この端末が書いた控えの道（書いた順）。
    #[serde(default)]
    pub written: Vec<String>,
    #[serde(default)]
    pub known: BTreeMap<String, Known>,
    #[serde(default)]
    pub seen: BTreeMap<String, Seen>,
    /// 別の端末の番号 → 当てた連なりと `seq`（決め44 の追いつき）。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub caught_up: BTreeMap<String, CaughtUp>,
}

/// 形の名を持たない前の state.json（`known` は名 → SHA-256）。
#[derive(Deserialize)]
struct LegacyState {
    #[serde(default)]
    last_manifest: Option<Manifest>,
    #[serde(default)]
    last_manifest_sha256: Option<String>,
    #[serde(default)]
    written: Vec<String>,
    #[serde(default)]
    known: BTreeMap<String, String>,
}

impl DestState {
    fn path(env: &BackupEnv, dest_id: &str) -> PathBuf {
        env.state_dir_for(dest_id).join("state.json")
    }

    /// 読む（無い・読めない時は空。前の形は移す。読めなかった事は記録に残す）。
    pub fn load(env: &BackupEnv, dest_id: &str) -> DestState {
        let p = DestState::path(env, dest_id);
        let Ok(bytes) = std::fs::read(&p) else {
            return DestState::default();
        };
        let Ok(v) = serde_json::from_slice::<Value>(&bytes) else {
            tracing::warn!(
                dest = dest_id,
                "backup dest state unreadable; next backup is full"
            );
            return DestState::default();
        };
        if v.get("schema").is_none() {
            return match serde_json::from_value::<LegacyState>(v) {
                Ok(l) => DestState {
                    chain_public: None,
                    last_manifest: l.last_manifest,
                    last_manifest_sha256: l.last_manifest_sha256,
                    written: l.written,
                    known: l
                        .known
                        .into_iter()
                        .map(|(k, sha256)| {
                            (
                                k,
                                Known {
                                    sha256,
                                    size: None,
                                    mtime_ns: None,
                                },
                            )
                        })
                        .collect(),
                    seen: BTreeMap::new(),
                    caught_up: BTreeMap::new(),
                },
                Err(_) => DestState::default(),
            };
        }
        match env.schema.read_record(&p, "nrsd.backup_dest_state") {
            Ok(Some(r)) => serde_json::from_value(r.value).unwrap_or_else(|_| {
                tracing::warn!(
                    dest = dest_id,
                    "backup dest state form; next backup is full"
                );
                DestState::default()
            }),
            _ => {
                tracing::warn!(
                    dest = dest_id,
                    "backup dest state set aside; next backup is full"
                );
                DestState::default()
            }
        }
    }

    pub fn save(&self, env: &BackupEnv, dest_id: &str) -> Result<(), Event> {
        let dir = env.state_dir_for(dest_id);
        std::fs::create_dir_all(&dir).map_err(|_| sto(6))?;
        let mut v = serde_json::to_value(self).map_err(|_| sto(6))?;
        if let Value::Object(m) = &mut v {
            m.insert("schema".into(), Value::String(SCHEMA_DEST_STATE.into()));
        }
        env.schema
            .write_record(&DestState::path(env, dest_id), SCHEMA_DEST_STATE, &v)
    }
}

/// 作った控え。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct BackupFile {
    pub path: PathBuf,
    pub manifest: Manifest,
    #[cfg_attr(feature = "specta", specta(type = core_common::specta::Num64))]
    pub size: u64,
    /// 作品データの値と違うため入れなかった原本の作品（識別番号の表示。段1設計 決め27）。
    #[serde(default)]
    pub originals_skipped: Vec<String>,
}

/// 作った結果（段2設計 5）。変わった物が無ければ書かない（段1設計 決め29）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BackupOutcome {
    Written {
        file: Box<BackupFile>,
    },
    UpToDate,
    /// 作成の鍵を他の作成が持っていたので、待たずに今回を飛ばした（裏の作成だけ。帳簿は変えない。決め43）。
    Skipped,
}

/// 入れる原本と大きさ、入れなかった作品（`pick_originals` の戻り）。
pub(crate) type PickedOriginals = (Vec<(crate::manifest::PlannedOriginal, u64)>, Vec<String>);
/// 鍵保管から記憶に読んだ鍵（ZIP の中の名と中身）。
type KeyItems = Vec<(String, Zeroizing<Vec<u8>>)>;

/// 名の日時（`t` を時差 `offset` の地方時で。段1設計 決め38）。
pub fn stamp_at(t: time::OffsetDateTime, offset: time::UtcOffset) -> String {
    let l = t.to_offset(offset);
    format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        l.year(),
        u8::from(l.month()),
        l.day(),
        l.hour(),
        l.minute(),
        l.second()
    )
}

/// 端末の地方時の名の日時。
pub fn stamp_local(t: time::OffsetDateTime) -> String {
    stamp_at(t, core_common::clock::local_offset(t))
}

/// `settings.json` の、控えの帳簿（`device.backup.*`）を除いた項目のハッシュ（変わったかの判定。段2設計 1）。
pub(crate) fn settings_effective_hash(path: &Path) -> String {
    let Ok(bytes) = std::fs::read(path) else {
        return String::new();
    };
    #[derive(Deserialize)]
    struct File {
        #[serde(default)]
        entries: BTreeMap<String, Value>,
    }
    match serde_json::from_slice::<File>(&bytes) {
        Ok(f) => {
            let kept: BTreeMap<&String, &Value> = f
                .entries
                .iter()
                .filter(|(k, _)| !k.starts_with(keys::BOOKKEEPING_PREFIX))
                .collect();
            sha256_hex(&serde_json::to_vec(&kept).unwrap_or_default())
        }
        Err(_) => sha256_hex(&bytes),
    }
}

/// 入れる原本（段1設計 決め27・42）：差分では名が `known` にある物は読まない。読んだ物は今の SHA-256 が作品
/// データの値と同じ時だけ入れ、違えば作品の番号を返す。戻りは（入れる物と大きさ、入れなかった作品）。
pub(crate) fn pick_originals(
    originals: Vec<crate::manifest::PlannedOriginal>,
    known: &BTreeMap<String, Known>,
    full: bool,
) -> Result<PickedOriginals, Event> {
    let mut skipped = Vec::new();
    let mut picked = Vec::new();
    for o in originals {
        if !full && known.contains_key(&o.zip_path) {
            continue;
        }
        let h = core_common::hash::sha256_file(&o.source).map_err(|_| sto(7))?;
        if hex(&h) != o.sha256 {
            skipped.push(o.work.clone());
            continue;
        }
        let size = std::fs::metadata(&o.source).map_err(|_| sto(7))?.len();
        picked.push((o, size));
    }
    Ok((picked, skipped))
}

/// 控えに入れる原本の見積もり（第8章 5.5「初回に見積もり（枚数と GB）を示す」、第10章 3.6。段1設計 決め49）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct OriginalsEstimate {
    /// 原本のファイルの数（同じ SHA-256 は1つ）。
    pub count: u32,
    /// 今のファイルの大きさの和（バイト）。
    #[cfg_attr(feature = "specta", specta(type = core_common::specta::Num64))]
    pub bytes: u64,
}

/// 原本が入っている控えの置き場（第2章 4.2「控えの置き場から探す」。段1設計 決め48）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DestHit {
    /// 置き場のフォルダー。
    pub path: String,
    /// 今届くか（置き場のフォルダーが有って書ける）。
    pub reachable: bool,
}

/// その SHA-256 の原本を、この端末が控えに入れた記録がある置き場（置き場ごとの帳簿 `known` の名
/// `data/originals/<SHA-256>.<拡張子>` から。控えを開かず、合言葉も要らない。段1設計 決め48）。
pub fn originals_in_destinations(env: &BackupEnv, sha256: &str) -> Vec<DestHit> {
    let prefix = format!("data/originals/{sha256}.");
    crate::destinations::Destinations::new(env)
        .all()
        .into_iter()
        .filter(|d| {
            DestState::load(env, &d.id)
                .known
                .keys()
                .any(|k| k.starts_with(&prefix))
        })
        .map(|d| DestHit {
            path: d.path.to_string_lossy().into_owned(),
            reachable: d.reachable(),
        })
        .collect()
}

/// 控えの帳簿：控えが最新になった（決め29）。
pub(crate) fn mark_up_to_date(env: &BackupEnv) -> Result<(), Event> {
    env.settings
        .set(keys::LAST_BACKUP_AT, Value::String(rfc3339(now())))?;
    env.settings.set(keys::LAST_ERROR, Value::Null)
}

/// 控えの帳簿：最後の失敗（決め30）。
pub(crate) fn record_error(env: &BackupEnv, e: &Event) {
    let _ = env.settings.set(
        keys::LAST_ERROR,
        serde_json::json!({"number": e.number_text(), "at": rfc3339(now())}),
    );
}

pub struct Writer<'a> {
    pub env: &'a BackupEnv,
    job: Job,
}

impl<'a> Writer<'a> {
    pub fn new(env: &'a BackupEnv) -> Writer<'a> {
        Writer {
            env,
            job: Job::default(),
        }
    }

    /// 進み・取り消し・鍵の待ち方（段1設計 決め43）。
    pub fn with_job(mut self, job: Job) -> Writer<'a> {
        self.job = job;
        self
    }

    /// 控えに入れる原本の見積もり（段1設計 決め49）：集合は作成と同じ（決め47）。見積もりなので中身は読まず（SHA-256 を
    /// 計算しない）、大きさは今のファイルの物。鍵・置き場・帳簿は読まない。
    pub fn originals_estimate(&self) -> OriginalsEstimate {
        let device = self.env.chain.signer().device_id().display();
        let planned = plan_originals(&self.works().own_original_files(&device));
        let bytes = planned
            .iter()
            .filter_map(|o| std::fs::metadata(&o.source).ok())
            .map(|m| m.len())
            .sum();
        OriginalsEstimate {
            count: u32::try_from(planned.len()).unwrap_or(u32::MAX),
            bytes,
        }
    }

    /// 作品データ（要約から引く口だけを使う。全部の作品の見え方を読まない。段1設計 決め47）。
    fn works(&self) -> Works {
        Works::new(
            self.env.chain.clone(),
            self.env.work_index.clone(),
            self.env.paths.data_dir(),
        )
    }

    /// 鍵（`keys/root.pkcs8`・`keys/signing.pkcs8`・`keys/tsa/<id>`）を鍵保管から記憶に読む。
    fn key_items(&self) -> Result<KeyItems, Event> {
        let pair = self.env.keystore.export_keys()?;
        let mut out = vec![
            ("keys/root.pkcs8".to_string(), pair.root),
            ("keys/signing.pkcs8".to_string(), pair.signing),
        ];
        let ids: Vec<String> = self
            .env
            .settings
            .get(keys::TSA_ACCOUNTS)
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default();
        for id in ids {
            if let Some(secret) = self.env.keystore.get_secret(&format!("tsa-{id}"))? {
                out.push((format!("keys/tsa/{id}"), secret));
            }
        }
        Ok(out)
    }

    /// B-240：第8章 5.2 の順1〜5。`kind` が `Diff` でも、連なりが無い・連なりの鍵が設定と違えば `Full`。
    pub fn create(&self, dest: &Dest, kind: BackupKind) -> Result<BackupOutcome, Event> {
        let Some(_lock) = create_lock(self.env, &self.job)? else {
            return Ok(BackupOutcome::Skipped);
        };
        self.create_locked(dest, kind)
    }

    /// 作成の鍵を持つ呼び手から（裏の作成・まとめ直し）。
    pub(crate) fn create_locked(
        &self,
        dest: &Dest,
        kind: BackupKind,
    ) -> Result<BackupOutcome, Event> {
        self.create_with(dest, kind, &|_| {})
    }

    /// `before_readback` は書き終えて読み直す前に呼ぶ（試験が途中の状態を見る）。
    pub(crate) fn create_with(
        &self,
        dest: &Dest,
        requested: BackupKind,
        before_readback: &dyn Fn(&Path),
    ) -> Result<BackupOutcome, Event> {
        if !dest.reachable() {
            return Err(bak(9));
        }
        let identity = self.env.identity.current().ok_or_else(|| bak(14))?;
        let (key, secret) = RecoveryKey::ready(self.env)?;
        let wrapped = wrapped_blob(self.env)?;
        let device = self.env.chain.signer().device_id().display();
        let mut st = DestState::load(self.env, &dest.id);
        let full = requested == BackupKind::Full
            || st.last_manifest.is_none()
            || st.chain_public.as_deref() != Some(key.public.as_str());
        let kind = if full {
            BackupKind::Full
        } else {
            BackupKind::Diff
        };
        let (chain_id, seq, parent) = match (&st.last_manifest, full) {
            (Some(m), false) => (
                m.chain_id.clone(),
                m.seq + 1,
                st.last_manifest_sha256.clone(),
            ),
            _ => (uuid::Uuid::now_v7().to_string(), 1, None),
        };
        let include_originals = self
            .env
            .settings
            .get(keys::INCLUDE_ORIGINALS)
            .and_then(|v| v.as_bool())
            .unwrap_or(true)
            && !dest.is_cloud();
        let works = self.works();
        let refs = works.ref_versions();
        // 控えの時の原本の確かめ（第2章 4.2。起動の時と記録を共にするので、変わっていない原本は読まない。段1設計
        // 決め47、core-sign の決め50）。控えに入れるのは自分の端末が今の場所を記録した原本のファイル
        let own_files = works.own_original_files(&device);
        let _ = works.verify_originals(&device, now());
        let data_dir = self.env.paths.data_dir().to_path_buf();
        let key_items = self.key_items()?;
        let known = st.known.clone();
        // 変わったか（大きさと更新の日時。設定は帳簿を除いたハッシュ。決め42）
        let changed = |rel: &str, size: u64, mtime: i128, path: &Path| -> bool {
            match known.get(&format!("data/{rel}")) {
                None => true,
                Some(k) if rel == "settings.json" => k.sha256 != settings_effective_hash(path),
                Some(k) => k.size != Some(size) || k.mtime_ns != Some(mtime),
            }
        };
        let key_changed =
            |zp: &str, b: &[u8]| known.get(zp).is_none_or(|k| k.sha256 != sha256_hex(b));
        let live = walk_selected(&data_dir, &refs);
        let originals = if include_originals {
            plan_originals(&own_files)
        } else {
            Vec::new()
        };
        if !full {
            let any = live
                .iter()
                .any(|(rel, p, m)| changed(rel, m.len(), mtime_ns(m), p))
                || originals.iter().any(|o| !known.contains_key(&o.zip_path))
                || key_items.iter().any(|(zp, b)| key_changed(zp, b));
            if !any {
                mark_up_to_date(self.env)?;
                return Ok(BackupOutcome::UpToDate);
            }
        }
        let (originals_in, originals_skipped) = pick_originals(originals, &known, full)?;
        // 置き場の空き（第8章 8）
        let need: u64 = live
            .iter()
            .filter(|(rel, p, m)| full || changed(rel, m.len(), mtime_ns(m), p))
            .map(|(_, _, m)| m.len())
            .sum::<u64>()
            + originals_in.iter().map(|(_, s)| *s).sum::<u64>()
            + 1024 * 1024;
        if free_space(&dest.path).map(|f| f < need).unwrap_or(false) {
            return Err(bak(8));
        }
        // 入れる物の大きさ（進みの全体。決め43）
        let planned = need - 1024 * 1024;
        self.job.check()?;
        let work = uuid::Uuid::now_v7().to_string();
        let snap_dir = self.env.snap_root().join(&work);
        let tmp_out = dest.path.join(format!(".backup-{work}.tmp"));
        write_progress(
            self.env,
            &Progress {
                schema: SCHEMA_PROGRESS.into(),
                started_at: rfc3339(now()),
                creating: Some(Creating {
                    temp_path: tmp_out.to_string_lossy().into_owned(),
                    dest_id: dest.id.clone(),
                    work_dir: None,
                    snap_dir: Some(snap_dir.to_string_lossy().into_owned()),
                }),
                restoring: None,
            },
        )?;
        let manifest0 = Manifest::new(
            rfc3339(now()),
            self.env.app_version.clone(),
            identity.notice_code.display(),
            device,
            kind,
            chain_id,
            seq,
            parent,
            include_originals,
        );
        let log_suffix = format!("/{}", core_work::history::LOG_FILE);
        let result = (|| -> Result<(PathBuf, Manifest, BTreeMap<String, Known>), Event> {
            // 時点を揃える写し（決め20）
            self.job.check()?;
            let snap = core_store::snapshot::take(
                &self.env.chain,
                &snap_dir,
                &|rel, meta| {
                    selects(rel, &refs)
                        && (full || changed(rel, meta.len(), mtime_ns(meta), &data_dir.join(rel)))
                },
                &|rel| rel.ends_with(&log_suffix),
            )?;
            let mut added: Vec<SnapFile> = Vec::new();
            // 済みは書いた量と読み直した量の和、示す全体は入れる物の大きさ（段2設計 19）
            let mut meter = Meter::new(&self.job, planned.saturating_mul(2), planned);
            // 目録は記録の署名者で署名する（決め44。別の端末の追いつきが自分の控えと確かめる）
            let sign = |b: &[u8]| self.env.chain.signer().sign(b);
            let manifest =
                container::write_container(&tmp_out, &key.public, &wrapped, Some(&sign), |w| {
                    for f in &snap.files {
                        if !selects(&f.rel, &refs) {
                            continue;
                        }
                        if !full && !changed(&f.rel, f.size, f.mtime_ns, &f.path) {
                            continue;
                        }
                        self.job.check()?;
                        let mut r = std::fs::File::open(&f.path).map_err(|_| sto(7))?;
                        let e = w.add(&format!("data/{}", f.rel), &mut r, true)?;
                        meter.add(e.size);
                        added.push(f.clone());
                    }
                    for (o, _) in &originals_in {
                        self.job.check()?;
                        let mut r = std::fs::File::open(&o.source).map_err(|_| sto(7))?;
                        let e = w.add(&o.zip_path, &mut r, false)?;
                        if e.sha256 != o.sha256 {
                            return Err(bak(6));
                        }
                        meter.add(e.size);
                    }
                    for (zp, b) in &key_items {
                        if full || key_changed(zp, b) {
                            w.add_bytes(zp, b)?;
                        }
                    }
                    Ok(manifest0.clone())
                })?;
            before_readback(&tmp_out);
            self.job.check()?;
            // 読み直し（5.2 の4）
            let mut a = container::open_inner(&tmp_out, &secret)?;
            if container::read_manifest_from(&mut a)? != manifest {
                return Err(bak(6));
            }
            container::check_inner(
                &mut a,
                &manifest,
                core_store::archive::ZipLimits {
                    max_entries: MAX_ENTRIES,
                    max_total_bytes: manifest.total_size() + 64 * 1024 * 1024,
                },
                &mut |e, _| {
                    self.job.check()?;
                    meter.add(e.size);
                    Ok(())
                },
            )?;
            meter.finish();
            // known に入れる値（写しの元の大きさと日時。設定は帳簿を除いたハッシュ）
            let by_path: BTreeMap<&str, &crate::manifest::FileEntry> = manifest
                .files
                .iter()
                .map(|e| (e.path.as_str(), e))
                .collect();
            let mut new_known: BTreeMap<String, Known> = BTreeMap::new();
            for f in &added {
                let zp = format!("data/{}", f.rel);
                let sha256 = if f.rel == "settings.json" {
                    settings_effective_hash(&f.path)
                } else {
                    by_path
                        .get(zp.as_str())
                        .map(|e| e.sha256.clone())
                        .unwrap_or_default()
                };
                new_known.insert(
                    zp,
                    Known {
                        sha256,
                        size: Some(f.size),
                        mtime_ns: Some(f.mtime_ns),
                    },
                );
            }
            for (o, size) in &originals_in {
                new_known.insert(
                    o.zip_path.clone(),
                    Known {
                        sha256: o.sha256.clone(),
                        size: Some(*size),
                        mtime_ns: None,
                    },
                );
            }
            for (zp, b) in &key_items {
                if by_path.contains_key(zp.as_str()) {
                    new_known.insert(
                        zp.clone(),
                        Known {
                            sha256: sha256_hex(b),
                            size: None,
                            mtime_ns: None,
                        },
                    );
                }
            }
            // 名（地方時。同じ名が有れば1秒進める。決め38）。置き場は他の端末も書く（Cloud の同期フォルダー）ので、
            // 有るかを見てから置くのでなく、上書きしない置き換え（core-store の B-021）で置く（第8章 5.6。BM15）。
            let mut t = now();
            let mut placed = None;
            for _ in 0..MAX_NAME_TRIES {
                let p = dest
                    .path
                    .join(format!("backup-{}-{seq}.{EXT}", stamp_local(t)));
                match core_store::atomic::rename_final(&tmp_out, &p) {
                    Ok(()) => {
                        placed = Some(p);
                        break;
                    }
                    Err(e) if e.category == Category::STO && e.number == 11 => {
                        t += time::Duration::seconds(1);
                    }
                    Err(e) => return Err(e),
                }
            }
            let final_path = placed.ok_or_else(|| sto(11))?;
            Ok((final_path, manifest, new_known))
        })();
        let _ = std::fs::remove_dir_all(&snap_dir);
        let (final_path, manifest, new_known) = match result {
            Ok(v) => v,
            Err(e) => {
                let _ = std::fs::remove_file(&tmp_out);
                clear_progress(self.env);
                // 取り消しは失敗に数えない（決め30 の知らせ。決め43）
                if !is_cancelled(&e) {
                    record_error(self.env, &e);
                }
                return Err(e);
            }
        };
        let size = std::fs::metadata(&final_path).map_err(|_| sto(7))?.len();
        if full {
            st.known.clear();
        }
        st.known.extend(new_known);
        st.chain_public = Some(key.public.clone());
        st.written.push(final_path.to_string_lossy().into_owned());
        st.last_manifest_sha256 = Some(manifest.sha256());
        st.last_manifest = Some(manifest.clone());
        st.save(self.env, &dest.id)?;
        mark_up_to_date(self.env)?;
        clear_progress(self.env);
        Ok(BackupOutcome::Written {
            file: Box::new(BackupFile {
                path: final_path,
                manifest,
                size,
                originals_skipped,
            }),
        })
    }

    /// 起動の時：作成中の一時のファイルと写し、取り込みの途中の物を片付ける（第1章 7.8。段1設計 決め21）。
    pub fn cleanup_after_crash(env: &BackupEnv) -> Vec<PathBuf> {
        let mut removed = Vec::new();
        if let Some(p) = read_progress(env) {
            if let Some(c) = p.creating {
                for t in [Some(c.temp_path), c.work_dir, c.snap_dir]
                    .into_iter()
                    .flatten()
                {
                    let t = PathBuf::from(t);
                    let ok = if t.is_dir() {
                        std::fs::remove_dir_all(&t).is_ok()
                    } else {
                        t.exists() && std::fs::remove_file(&t).is_ok()
                    };
                    if ok {
                        removed.push(t);
                    }
                }
            }
            if let Some(r) = p.restoring {
                removed.extend(crate::reader::Reader::recover_after_crash(env, &r));
            }
        }
        clear_progress(env);
        for root in [env.snap_root(), env.stage_root(), env.work_dir()] {
            if let Ok(rd) = std::fs::read_dir(&root) {
                for e in rd.flatten() {
                    if std::fs::remove_dir_all(e.path()).is_ok() {
                        removed.push(e.path());
                    }
                }
            }
        }
        removed
    }
}

/// 置き場の状態（呼ぶ側の読み）。
pub fn dest_state(env: &BackupEnv, dest_id: &str) -> DestState {
    DestState::load(env, dest_id)
}
