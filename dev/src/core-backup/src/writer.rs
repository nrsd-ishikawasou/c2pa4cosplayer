// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 控えの作成（第8章 5.2・5.5・5.6。B-240）。差分、逐次の処理、読み直し。

use std::path::{Path, PathBuf};

use core_common::error::Event;
use core_sign::works::{Query, Works};
use core_store::space::free_space;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::container;
use crate::destinations::Dest;
use crate::manifest::{plan_data, plan_originals, ref_versions_of, BackupKind, Manifest, Planned};
use crate::recovery::{wrapped_blob, RecoveryKey};
use crate::{bak, keys, now, rfc3339, sha256_file_hex, sto, BackupEnv, EXT, SCHEMA_PROGRESS};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct BackupFile {
    pub path: PathBuf,
    pub manifest: Manifest,
    #[cfg_attr(feature = "specta", specta(type = core_common::specta::Num64))]
    pub size: u64,
}

/// `state/backup-progress.json`（`nrsd.backup_progress/1`）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    pub schema: String,
    pub started_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creating: Option<Creating>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restoring: Option<Restoring>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Creating {
    pub temp_path: String,
    pub dest_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_dir: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Restoring {
    pub temp_dir: String,
    pub source: String,
}

pub fn write_progress(env: &BackupEnv, p: &Progress) -> Result<(), Event> {
    let v = serde_json::to_value(p).map_err(|_| sto(6))?;
    env.schema.validate(SCHEMA_PROGRESS, &v)?;
    std::fs::create_dir_all(env.paths.state_dir()).map_err(|_| sto(6))?;
    core_store::atomic::atomic_write(
        &env.progress_path(),
        &serde_json::to_vec_pretty(&v).map_err(|_| sto(6))?,
    )
    .map_err(|_| sto(6))
}

pub fn clear_progress(env: &BackupEnv) {
    let _ = std::fs::remove_file(env.progress_path());
}

/// 置き場ごとの最後の目録と、自分が書いた控えの一覧（`state/backup/<id>/`）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DestState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_manifest: Option<Manifest>,
    #[serde(default)]
    pub last_manifest_sha256: Option<String>,
    #[serde(default)]
    pub written: Vec<String>,
    /// 連なり（full と差分）に入っている物の累計（ZIP の中の名前 → SHA-256）。差分の判定に使う。
    #[serde(default)]
    pub known: std::collections::BTreeMap<String, String>,
}

pub fn dest_state(env: &BackupEnv, dest_id: &str) -> DestState {
    std::fs::read_to_string(env.state_dir_for(dest_id).join("state.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_dest_state(env: &BackupEnv, dest_id: &str, st: &DestState) -> Result<(), Event> {
    let dir = env.state_dir_for(dest_id);
    std::fs::create_dir_all(&dir).map_err(|_| sto(6))?;
    core_store::atomic::atomic_write(
        &dir.join("state.json"),
        &serde_json::to_vec_pretty(st).map_err(|_| sto(6))?,
    )
    .map_err(|_| sto(6))
}

pub struct Writer<'a> {
    pub env: &'a BackupEnv,
}

fn stamp(t: time::OffsetDateTime) -> String {
    format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        t.year(),
        u8::from(t.month()),
        t.day(),
        t.hour(),
        t.minute(),
        t.second()
    )
}

impl<'a> Writer<'a> {
    pub fn new(env: &'a BackupEnv) -> Writer<'a> {
        Writer { env }
    }

    fn works(&self) -> Vec<core_sign::model::WorkView> {
        Works::new(
            self.env.chain.clone(),
            self.env.work_index.clone(),
            self.env.paths.data_dir(),
        )
        .works(&Query::default())
    }

    /// 鍵を一時の場所に書く（`keys/root.pkcs8`・`keys/signing.pkcs8`・`keys/tsa/<id>`）。
    fn write_keys(&self, dir: &Path) -> Result<Vec<Planned>, Event> {
        std::fs::create_dir_all(dir.join("tsa")).map_err(|_| sto(6))?;
        let pair = self.env.keystore.export_keys()?;
        let mut out = Vec::new();
        for (name, bytes) in [("root.pkcs8", &pair.root), ("signing.pkcs8", &pair.signing)] {
            let p = dir.join(name);
            std::fs::write(&p, bytes.as_slice()).map_err(|_| sto(6))?;
            out.push(Planned {
                zip_path: format!("keys/{name}"),
                source: p,
            });
        }
        let ids: Vec<String> = self
            .env
            .settings
            .get(keys::TSA_ACCOUNTS)
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default();
        for id in ids {
            if let Some(secret) = self.env.keystore.get_secret(&format!("tsa-{id}"))? {
                let p = dir.join("tsa").join(&id);
                std::fs::write(&p, secret.as_slice()).map_err(|_| sto(6))?;
                out.push(Planned {
                    zip_path: format!("keys/tsa/{id}"),
                    source: p,
                });
            }
        }
        Ok(out)
    }

    /// B-240：第8章 5.2 の順1〜5。`kind` が `Diff` でも最後の目録が無ければ `Full`。
    pub fn create(&self, dest: &Dest, kind: BackupKind) -> Result<BackupFile, Event> {
        if !dest.reachable() {
            return Err(bak(9));
        }
        let public = RecoveryKey::from_settings(self.env).ok_or_else(|| bak(3))?;
        let wrapped = wrapped_blob(self.env)?;
        let identity = self.env.identity.current().ok_or_else(|| bak(3))?;
        let device = self.env.chain.signer().device_id().display();
        let st = dest_state(self.env, &dest.id);
        let (kind, chain_id, seq, parent) = match (&kind, &st.last_manifest) {
            (BackupKind::Diff, Some(m)) => (
                BackupKind::Diff,
                m.chain_id.clone(),
                m.seq + 1,
                st.last_manifest_sha256.clone(),
            ),
            _ => (BackupKind::Full, uuid::Uuid::now_v7().to_string(), 1, None),
        };
        let include_originals = self
            .env
            .settings
            .get(keys::INCLUDE_ORIGINALS)
            .and_then(|v| v.as_bool())
            .unwrap_or(true)
            && !dest.is_cloud();
        // 計画（第8章 2.1 の「含む」、原本、鍵）
        let works = self.works();
        let work = self.env.work_dir().join(uuid::Uuid::now_v7().to_string());
        std::fs::create_dir_all(&work).map_err(|_| sto(6))?;
        let mut planned = plan_data(self.env.paths.data_dir(), &ref_versions_of(&works));
        if include_originals {
            planned.extend(plan_originals(&works));
        }
        planned.extend(self.write_keys(&work.join("keys"))?);
        let mut manifest = Manifest::new(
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
        let mut entries: Vec<Planned> = Vec::new();
        for p in planned {
            let size = std::fs::metadata(&p.source).map_err(|_| sto(7))?.len();
            let sha = sha256_file_hex(&p.source)?;
            if kind == BackupKind::Diff && st.known.get(&p.zip_path) == Some(&sha) {
                continue;
            }
            manifest.files.push(crate::manifest::FileEntry {
                path: p.zip_path.clone(),
                size,
                sha256: sha,
            });
            entries.push(p);
        }
        // 置き場の空き（第8章 8）
        let need = manifest.total_size() + 1024 * 1024;
        if free_space(&dest.path).map(|f| f < need).unwrap_or(false) {
            let _ = std::fs::remove_dir_all(&work);
            return Err(bak(8));
        }
        // 名前は秒まで。同じ秒に2つ作る時は次の秒の名前にする
        let mut t = now();
        while dest
            .path
            .join(format!("backup-{}-{seq}.{EXT}", stamp(t)))
            .exists()
        {
            t += time::Duration::seconds(1);
        }
        let name = format!("backup-{}-{seq}.{EXT}", stamp(t));
        let tmp_out = dest.path.join(format!(".{name}.tmp"));
        write_progress(
            self.env,
            &Progress {
                schema: SCHEMA_PROGRESS.into(),
                started_at: rfc3339(now()),
                creating: Some(Creating {
                    temp_path: tmp_out.to_string_lossy().into_owned(),
                    dest_id: dest.id.clone(),
                    work_dir: Some(work.to_string_lossy().into_owned()),
                }),
                restoring: None,
            },
        )?;
        let result = (|| {
            let manifest_json = serde_json::to_vec_pretty(&manifest).map_err(|_| sto(6))?;
            self.env.schema.validate(
                crate::SCHEMA_MANIFEST,
                &serde_json::to_value(&manifest).unwrap_or(Value::Null),
            )?;
            let inner = work.join("inner.zip");
            container::build_inner_zip(&inner, &manifest_json, &entries)?;
            container::encrypt_to_container(&tmp_out, &inner, &public.public, &wrapped)?;
            // 読み直し（5.2 の4）
            let secret = RecoveryKey::secret(self.env)?;
            let back = self.verify_readback(&tmp_out, &secret)?;
            if back != manifest {
                return Err(bak(6));
            }
            let final_path = dest.path.join(&name);
            std::fs::rename(&tmp_out, &final_path).map_err(|_| sto(6))?;
            Ok(final_path)
        })();
        let _ = std::fs::remove_dir_all(&work);
        let final_path = match result {
            Ok(p) => p,
            Err(e) => {
                let _ = std::fs::remove_file(&tmp_out);
                clear_progress(self.env);
                return Err(e);
            }
        };
        let size = std::fs::metadata(&final_path).map_err(|_| sto(7))?.len();
        let manifest_sha = {
            let bytes = serde_json::to_vec_pretty(&manifest).map_err(|_| sto(6))?;
            crate::hex(&core_hash::sha256::sha256_bytes(&bytes))
        };
        let mut st2 = st;
        if kind == BackupKind::Full {
            st2.written.clear();
            st2.known.clear();
        }
        for f in &manifest.files {
            st2.known.insert(f.path.clone(), f.sha256.clone());
        }
        st2.written.push(final_path.to_string_lossy().into_owned());
        st2.last_manifest = Some(manifest.clone());
        st2.last_manifest_sha256 = Some(manifest_sha);
        save_dest_state(self.env, &dest.id, &st2)?;
        self.env
            .settings
            .set(keys::LAST_BACKUP_AT, Value::String(rfc3339(now())))?;
        clear_progress(self.env);
        Ok(BackupFile {
            path: final_path,
            manifest,
            size,
        })
    }

    /// 5.2 の4：外側を開き、`payload.age` を復号し、各ファイルの SHA-256 を目録と照らす。通れば目録。
    pub fn verify_readback(&self, file: &Path, secret_key: &str) -> Result<Manifest, Event> {
        let work = self
            .env
            .work_dir()
            .join(format!("verify-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&work).map_err(|_| sto(6))?;
        let r = (|| {
            let inner = work.join("inner.zip");
            container::decrypt_payload(file, secret_key, &inner)?;
            let m = container::read_manifest(&inner)?;
            container::extract_inner_zip(&inner, &work.join("x"), &m)?;
            Ok(m)
        })();
        let _ = std::fs::remove_dir_all(&work);
        r
    }

    /// 起動の時：作成中の一時のファイルと作業の場所を消す（第1章 7.8）。
    pub fn cleanup_after_crash(env: &BackupEnv) -> Vec<PathBuf> {
        let mut removed = Vec::new();
        if let Ok(s) = std::fs::read_to_string(env.progress_path()) {
            if let Ok(p) = serde_json::from_str::<Progress>(&s) {
                if let Some(c) = p.creating {
                    let t = PathBuf::from(&c.temp_path);
                    if t.exists() && std::fs::remove_file(&t).is_ok() {
                        removed.push(t);
                    }
                    if let Some(w) = c.work_dir {
                        let w = PathBuf::from(w);
                        if w.exists() && std::fs::remove_dir_all(&w).is_ok() {
                            removed.push(w);
                        }
                    }
                }
                if let Some(r) = p.restoring {
                    let t = PathBuf::from(&r.temp_dir);
                    if t.exists() && std::fs::remove_dir_all(&t).is_ok() {
                        removed.push(t);
                    }
                }
            }
            clear_progress(env);
        }
        if let Ok(rd) = std::fs::read_dir(env.work_dir()) {
            for e in rd.flatten() {
                if std::fs::remove_dir_all(e.path()).is_ok() {
                    removed.push(e.path());
                }
            }
        }
        removed
    }
}
