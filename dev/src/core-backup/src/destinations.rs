// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 控えの置き場（第8章 5.5。B-244）。検出（取り外せる媒体、Cloud の同期フォルダー）、追加・削除、一覧。

use std::path::{Path, PathBuf};

use core_common::error::Event;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[cfg(not(target_os = "linux"))]
use crate::bak;
use crate::recovery::RecoveryKey;
use crate::{keys, now, rfc3339, BackupEnv, EXT};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DestKind {
    Removable {
        label: String,
    },
    CloudFolder {
        provider: String,
    },
    /// 同じ人の別の端末（core-sync の `backup_folder`。app-client がつなぐ）。
    Device {
        device_id: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Dest {
    pub id: String,
    #[serde(flatten)]
    pub kind: DestKind,
    pub path: PathBuf,
    pub added_at: String,
}

impl Dest {
    pub fn is_cloud(&self) -> bool {
        matches!(self.kind, DestKind::CloudFolder { .. })
    }
    /// 届く（存在して書ける）。
    pub fn reachable(&self) -> bool {
        reachable(&self.path)
    }
}

pub fn reachable(path: &Path) -> bool {
    if !path.is_dir() {
        return false;
    }
    let probe = path.join(format!(".c2pa4cosplayer-probe-{}", uuid::Uuid::now_v7()));
    match std::fs::write(&probe, b"") {
        Ok(()) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// 置き場にある控え（名前の形 `backup-<YYYYMMDD-HHMMSS>-<seq>.nrsdbak`）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct BackupName {
    pub path: PathBuf,
    pub stamp: String,
    pub seq: u32,
    #[cfg_attr(feature = "specta", specta(type = core_common::specta::Num64))]
    pub size: u64,
}

pub fn parse_backup_name(name: &str) -> Option<(String, u32)> {
    let stem = name.strip_suffix(&format!(".{EXT}"))?;
    let rest = stem.strip_prefix("backup-")?;
    let (stamp, seq) = rest.rsplit_once('-')?;
    if stamp.len() != 15 {
        return None;
    }
    Some((stamp.to_string(), seq.parse().ok()?))
}

pub fn list_backups(dir: &Path) -> Vec<BackupName> {
    let mut v: Vec<BackupName> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    let (stamp, seq) = parse_backup_name(&name)?;
                    let size = e.metadata().ok()?.len();
                    Some(BackupName {
                        path: e.path(),
                        stamp,
                        seq,
                        size,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| a.stamp.cmp(&b.stamp).then(a.seq.cmp(&b.seq)));
    v
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DestStatus {
    pub dest: Dest,
    pub reachable: bool,
    pub last_verified: Option<String>,
    pub backups: Vec<BackupName>,
    /// 同じ個人のルートの全体の控えが3つ以上ある時の最も古い物（消してよい旨を示すだけ。第8章 5.6。段1設計 決め39）。
    #[serde(default)]
    pub prunable: Option<PathBuf>,
}

/// 置き場と、最後に検証が通った日時（控えのフォルダーは読まない。ホーム（G-07）の上端。段1設計 決め50）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DestVerified {
    pub dest: Dest,
    pub last_verified: Option<String>,
}

/// 検出した候補（まだ追加していない）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Detected {
    #[serde(flatten)]
    pub kind: DestKind,
    pub path: PathBuf,
}

pub struct Destinations<'a> {
    pub env: &'a BackupEnv,
}

impl<'a> Destinations<'a> {
    pub fn new(env: &'a BackupEnv) -> Destinations<'a> {
        Destinations { env }
    }

    pub fn all(&self) -> Vec<Dest> {
        self.env
            .settings
            .get(keys::DESTINATIONS)
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default()
    }

    fn save(&self, dests: &[Dest]) -> Result<(), Event> {
        self.env.settings.set(
            keys::DESTINATIONS,
            serde_json::to_value(dests).unwrap_or(Value::Null),
        )
    }

    /// B-244：追加。最初の追加で回復の鍵を作る（戻りは緊急キットに渡す秘密鍵）。
    pub fn add(
        &self,
        kind: DestKind,
        path: &Path,
    ) -> Result<(Dest, Option<zeroize::Zeroizing<String>>), Event> {
        let mut dests = self.all();
        if let Some(d) = dests.iter().find(|d| d.path == path) {
            return Ok((d.clone(), None));
        }
        let secret = if RecoveryKey::from_settings(self.env).is_none() {
            Some(RecoveryKey::setup(self.env)?.1)
        } else {
            None
        };
        let d = Dest {
            id: uuid::Uuid::now_v7().to_string(),
            kind,
            path: path.to_path_buf(),
            added_at: rfc3339(now()),
        };
        dests.push(d.clone());
        self.save(&dests)?;
        Ok((d, secret))
    }

    pub fn remove(&self, id: &str) -> Result<(), Event> {
        let mut dests = self.all();
        dests.retain(|d| d.id != id);
        self.save(&dests)
    }

    /// 置き場の番号ごとの最後に検証が通った日時（設定 `device.backup.last_verified`）。読みはここだけ（段2設計 決め50 の項1）。
    pub(crate) fn verified_map(&self) -> serde_json::Map<String, Value> {
        self.env
            .settings
            .get(keys::LAST_VERIFIED)
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default()
    }

    /// 置き場ごとの最後に検証が通った日時。届くかも控えの一覧も見ない（ホームの要約。段1設計 決め50）。
    pub fn verified(&self) -> Vec<DestVerified> {
        let verified = self.verified_map();
        self.all()
            .into_iter()
            .map(|d| DestVerified {
                last_verified: verified
                    .get(&d.id)
                    .and_then(|v| v.as_str().map(String::from)),
                dest: d,
            })
            .collect()
    }

    /// B-244：届くか、最後に検証が通った日時、置き場にある控え。
    pub fn list(&self) -> Vec<DestStatus> {
        let verified = self.verified_map();
        self.all()
            .into_iter()
            .map(|d| {
                let reachable = d.reachable();
                let backups = if reachable {
                    list_backups(&d.path)
                } else {
                    Vec::new()
                };
                let prunable = if reachable {
                    self.prunable_for(&d, &backups)
                } else {
                    None
                };
                DestStatus {
                    last_verified: verified
                        .get(&d.id)
                        .and_then(|v| v.as_str().map(String::from)),
                    backups,
                    dest: d,
                    reachable,
                    prunable,
                }
            })
            .collect()
    }

    /// 同じ個人のルートの全体の控えが3つ以上なら、`created_at` の最も古い物（段1設計 決め39）。目録は回復の鍵で
    /// 開ける物だけを数え（開けない物は他の人の控え）、要点は置き場ごとの状態の `seen` に覚える（同じ大きさなら
    /// 読み直さない）。この端末で鍵が揃っていなければ示さない。
    fn prunable_for(&self, d: &Dest, backups: &[BackupName]) -> Option<PathBuf> {
        use crate::manifest::BackupKind;
        use crate::writer::{DestState, Seen};
        let (_, secret) = RecoveryKey::ready(self.env).ok()?;
        let me = self.env.identity.current()?.notice_code.display();
        let mut st = DestState::load(self.env, &d.id);
        let mut changed = false;
        let mut fulls: Vec<(String, PathBuf)> = Vec::new();
        let mut names = std::collections::HashSet::new();
        for b in backups {
            let Some(name) = b.path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
                continue;
            };
            names.insert(name.clone());
            let seen = match st.seen.get(&name) {
                Some(s) if s.size == b.size => s.clone(),
                _ => {
                    let s = match crate::container::read_manifest(&b.path, &secret) {
                        Ok(m) => Seen {
                            size: b.size,
                            readable: true,
                            kind: Some(m.kind),
                            notice_code: Some(m.notice_code),
                            created_at: Some(m.created_at),
                            chain_id: Some(m.chain_id),
                            seq: Some(m.seq),
                            device: Some(m.device),
                            // 署名の確かめは追いつき（決め44）が要る時に見て覚える
                            signed: None,
                        },
                        Err(_) => Seen {
                            size: b.size,
                            ..Default::default()
                        },
                    };
                    st.seen.insert(name.clone(), s.clone());
                    changed = true;
                    s
                }
            };
            if seen.readable
                && seen.kind == Some(BackupKind::Full)
                && seen.notice_code.as_deref() == Some(me.as_str())
            {
                fulls.push((seen.created_at.unwrap_or_default(), b.path.clone()));
            }
        }
        let before = st.seen.len();
        st.seen.retain(|k, _| names.contains(k));
        if changed || st.seen.len() != before {
            let _ = st.save(self.env, &d.id);
        }
        if fulls.len() >= 3 {
            fulls.sort();
            return fulls.into_iter().next().map(|(_, p)| p);
        }
        None
    }

    /// B-244：初回の検出（取り外せる媒体と Cloud の同期フォルダー。第8章 5.5）。
    pub fn detect(&self) -> Result<Vec<Detected>, Event> {
        let mut out = detect_removable()?;
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .unwrap_or_default();
        out.extend(cloud_folders(
            &home,
            std::env::var("OneDrive").ok().as_deref(),
        ));
        Ok(out)
    }
}

/// Cloud の同期フォルダーの既定の場所（第8章 5.5）。
pub fn cloud_folders(home: &Path, onedrive_env: Option<&str>) -> Vec<Detected> {
    let mut out = Vec::new();
    // Dropbox: ~/.dropbox/info.json の personal.path / business.path
    if let Ok(s) = std::fs::read_to_string(home.join(".dropbox").join("info.json")) {
        if let Ok(v) = serde_json::from_str::<Value>(&s) {
            for acct in ["personal", "business"] {
                if let Some(p) = v
                    .get(acct)
                    .and_then(|a| a.get("path"))
                    .and_then(|p| p.as_str())
                {
                    let path = PathBuf::from(p);
                    if path.is_dir() {
                        out.push(Detected {
                            kind: DestKind::CloudFolder {
                                provider: "dropbox".into(),
                            },
                            path,
                        });
                    }
                }
            }
        }
    }
    if let Some(p) = onedrive_env {
        let path = PathBuf::from(p);
        if path.is_dir() {
            out.push(Detected {
                kind: DestKind::CloudFolder {
                    provider: "onedrive".into(),
                },
                path,
            });
        }
    }
    for name in ["Google Drive", "My Drive"] {
        let path = home.join(name);
        if path.is_dir() {
            out.push(Detected {
                kind: DestKind::CloudFolder {
                    provider: "google_drive".into(),
                },
                path,
            });
        }
    }
    let icloud = home
        .join("Library")
        .join("Mobile Documents")
        .join("com~apple~CloudDocs");
    if icloud.is_dir() {
        out.push(Detected {
            kind: DestKind::CloudFolder {
                provider: "icloud".into(),
            },
            path: icloud,
        });
    }
    out
}

/// Linux：UDisks2（D-Bus）。届かなければ sysfs。
#[cfg(target_os = "linux")]
pub fn detect_removable() -> Result<Vec<Detected>, Event> {
    match udisks2::removable() {
        Ok(v) => Ok(v),
        Err(e) => {
            tracing::info!(error = %e, "UDisks2 unavailable; falling back to sysfs");
            Ok(removable_sysfs(
                Path::new("/sys/block"),
                Path::new("/proc/mounts"),
            ))
        }
    }
}

/// Windows（`GetDriveTypeW` の `DRIVE_REMOVABLE`）・macOS（DiskArbitration の Removable・Ejectable）。口は
/// removable.rs（段1設計 決め53）。口そのものが失敗した時だけ BAK-012（利用者が置き場を選ぶ）。
#[cfg(any(windows, target_os = "macos"))]
pub fn detect_removable() -> Result<Vec<Detected>, Event> {
    match crate::removable::mounted() {
        Ok(v) => Ok(v
            .into_iter()
            .map(|(path, label)| Detected {
                kind: DestKind::Removable { label },
                path,
            })
            .collect()),
        Err(e) => {
            tracing::info!(error = %e, "removable-drive detection unavailable");
            Err(bak(12))
        }
    }
}

/// ほかの OS は口を持たない（利用者が置き場を選ぶ）。
#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
pub fn detect_removable() -> Result<Vec<Detected>, Event> {
    Err(bak(12))
}

/// `/sys/block/<dev>/removable` が 1 の装置（と、その区画）が載っているマウント。
pub fn removable_sysfs(sys_block: &Path, mounts: &Path) -> Vec<Detected> {
    let mut removable_devs: Vec<String> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(sys_block) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let flag = std::fs::read_to_string(e.path().join("removable")).unwrap_or_default();
            if flag.trim() == "1" {
                removable_devs.push(name);
            }
        }
    }
    let mut out = Vec::new();
    let Ok(m) = std::fs::read_to_string(mounts) else {
        return out;
    };
    for line in m.lines() {
        let mut it = line.split_whitespace();
        let (Some(dev), Some(mnt)) = (it.next(), it.next()) else {
            continue;
        };
        let Some(base) = dev.strip_prefix("/dev/") else {
            continue;
        };
        if removable_devs.iter().any(|d| base.starts_with(d.as_str())) {
            let path = PathBuf::from(mnt.replace("\\040", " "));
            out.push(Detected {
                kind: DestKind::Removable {
                    label: path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| base.to_string()),
                },
                path,
            });
        }
    }
    out
}

#[cfg(target_os = "linux")]
mod udisks2 {
    use std::collections::HashMap;
    use std::path::PathBuf;

    use zbus::zvariant::{OwnedObjectPath, OwnedValue};

    use super::{DestKind, Detected};

    /// `org.freedesktop.UDisks2` の ObjectManager：Block → Drive の `Removable`、Filesystem の `MountPoints`。
    pub fn removable() -> Result<Vec<Detected>, zbus::Error> {
        let conn = zbus::blocking::Connection::system()?;
        let om = zbus::blocking::fdo::ObjectManagerProxy::new(
            &conn,
            "org.freedesktop.UDisks2",
            "/org/freedesktop/UDisks2",
        )?;
        let objects = om.get_managed_objects()?;
        let mut removable_drives: Vec<String> = Vec::new();
        for (path, ifaces) in &objects {
            if let Some(drive) = ifaces.get("org.freedesktop.UDisks2.Drive") {
                let r = drive
                    .get("Removable")
                    .and_then(|v| bool::try_from(v.clone()).ok())
                    .unwrap_or(false);
                if r {
                    removable_drives.push(path.to_string());
                }
            }
        }
        let mut out = Vec::new();
        for ifaces in objects.values() {
            let (Some(block), Some(fs)) = (
                ifaces.get("org.freedesktop.UDisks2.Block"),
                ifaces.get("org.freedesktop.UDisks2.Filesystem"),
            ) else {
                continue;
            };
            let drive = block
                .get("Drive")
                .and_then(|v| OwnedObjectPath::try_from(v.clone()).ok())
                .map(|p| p.to_string())
                .unwrap_or_default();
            if !removable_drives.contains(&drive) {
                continue;
            }
            let label = block
                .get("IdLabel")
                .and_then(|v| String::try_from(v.clone()).ok())
                .unwrap_or_default();
            let mounts: Vec<Vec<u8>> = fs
                .get("MountPoints")
                .and_then(|v| Vec::<Vec<u8>>::try_from(v.clone()).ok())
                .unwrap_or_default();
            for m in mounts {
                let s = String::from_utf8_lossy(&m);
                let s = s.trim_end_matches('\0');
                if s.is_empty() {
                    continue;
                }
                out.push(Detected {
                    kind: DestKind::Removable {
                        label: if label.is_empty() {
                            s.to_string()
                        } else {
                            label.clone()
                        },
                    },
                    path: PathBuf::from(s),
                });
            }
        }
        let _: HashMap<String, OwnedValue> = HashMap::new();
        Ok(out)
    }
}
