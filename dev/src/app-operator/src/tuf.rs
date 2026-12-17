// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! TUF のメタデータの署名（段1設計 7。第9章 4.3 の役割と期限）。tough の `SignedRole` で役割ごとに署名し、
//! consistent snapshot の名前（`N.<役割>.json`、`timestamp.json`）で `site/tuf/` に置く。委任 `reference` は core-ref の Writer が署名する。

use std::collections::HashMap;
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use aws_lc_rs::rand::SystemRandom;
use core_common::error::Event;
use core_ref::update::is_preview;
use core_ref::writer::SignerAdapter;
use core_ref::{BundleSigner, SignerKey, TufSet};
use tough::editor::signed::SignedRole;
use tough::key_source::KeySource;
use tough::schema::decoded::{Decoded, Hex};
use tough::schema::key::Key;
use tough::schema::{
    DelegatedRole, DelegatedTargets, Delegations, Hashes, KeyHolder, Metafile, PathPattern,
    PathSet, Role, RoleKeys, RoleType, Root, Signed, Snapshot, Target, Targets, Timestamp,
};
use tough::sign::Sign as _;
use tough::TargetName;

use crate::r#ref;
use crate::signer::PublicOnly;

pub const SPEC_VERSION: &str = "1.0.0";

/// 役割ごとの鍵（公開鍵）。第9章 4.3：root は2本（オフラインの鍵とトークン）、targets・release はオフラインの鍵、
/// reference は主・予備のトークン、snapshot・timestamp は `tuf-online` の鍵。しきい値はすべて1。
#[derive(Clone, Debug)]
pub struct RoleKeySet {
    pub root: Vec<SignerKey>,
    pub targets: Vec<SignerKey>,
    pub snapshot: Vec<SignerKey>,
    pub timestamp: Vec<SignerKey>,
    pub reference: Vec<SignerKey>,
    pub release: Vec<SignerKey>,
}

impl RoleKeySet {
    pub fn standard(offline: SignerKey, tokens: Vec<SignerKey>, online: SignerKey) -> RoleKeySet {
        let mut root = vec![offline.clone()];
        if let Some(t) = tokens.first() {
            root.push(t.clone());
        }
        RoleKeySet {
            root,
            targets: vec![offline.clone()],
            snapshot: vec![online.clone()],
            timestamp: vec![online],
            reference: tokens,
            release: vec![offline],
        }
    }
}

/// 期限（日）。第9章 4.3 の初期値。
#[derive(Clone, Copy, Debug)]
pub struct Expiry {
    pub root: i64,
    pub targets: i64,
    pub release: i64,
    pub snapshot: i64,
    pub timestamp: i64,
}

impl Default for Expiry {
    fn default() -> Expiry {
        Expiry {
            root: 365,
            targets: 180,
            release: 180,
            snapshot: 7,
            timestamp: 7,
        }
    }
}

/// 委任 `release` に載せる配布物（`dist/<名前>`。`custom.version`・`custom.minimum_version`）。
#[derive(Clone, Debug)]
pub struct ReleaseTarget {
    pub name: String,
    pub length: u64,
    pub sha256: Vec<u8>,
    pub version: String,
    pub minimum_version: Option<String>,
}

impl ReleaseTarget {
    pub fn from_file(
        path: &Path,
        version: &str,
        minimum_version: Option<&str>,
    ) -> Result<ReleaseTarget, Event> {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| r#ref(15))?
            .to_string();
        let bytes = std::fs::read(path).map_err(|_| r#ref(15))?;
        Ok(ReleaseTarget {
            name,
            length: bytes.len() as u64,
            sha256: core_common::hash::sha256(&bytes).to_vec(),
            version: version.to_string(),
            minimum_version: minimum_version.map(str::to_string),
        })
    }
}

pub struct TufRepo {
    dir: PathBuf,
}

pub fn tuf_key(k: &SignerKey) -> Key {
    SignerAdapter(Arc::new(PublicOnly(k.clone()))).tuf_key()
}

pub fn key_id(k: &SignerKey) -> Result<Decoded<Hex>, Event> {
    tuf_key(k).key_id().map_err(|_| r#ref(15))
}

fn now() -> jiff::Timestamp {
    jiff::Timestamp::now()
}

fn expires(days: i64) -> Result<jiff::Timestamp, Event> {
    now()
        .checked_add(jiff::Span::new().hours(days * 24))
        .map_err(|_| r#ref(15))
}

fn nz(v: u64) -> NonZeroU64 {
    NonZeroU64::new(v.max(1)).unwrap()
}

fn sha(b: &[u8]) -> Vec<u8> {
    core_common::hash::sha256(b).to_vec()
}

fn sources(signers: &[Arc<dyn BundleSigner>]) -> Vec<Box<dyn KeySource>> {
    signers
        .iter()
        .map(|s| Box::new(SignerAdapter(s.clone())) as Box<dyn KeySource>)
        .collect()
}

fn rt() -> Result<tokio::runtime::Runtime, Event> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| r#ref(15))
}

fn sign_role<T: Role + Clone + serde::Serialize>(
    role: T,
    holder: &KeyHolder,
    signers: &[Arc<dyn BundleSigner>],
) -> Result<SignedRole<T>, Event> {
    let keys = sources(signers);
    rt()?.block_on(async {
        SignedRole::new(role, holder, &keys, &SystemRandom::new())
            .await
            .map_err(|e| {
                tracing::warn!(error = %e, "sign role");
                r#ref(15)
            })
    })
}

/// root の版が自分の root の役割の鍵のしきい値と、`prev` があれば前の版の root の役割の鍵のしきい値を満たすか（TUF の
/// 仕様「Key management and migration」、5.3 の3・4。段1設計 決め33）。tough の `SignedRole::new` は Root の時に
/// しきい値を見ない（editor/signed.rs 104行）ので、書く前にここで当てる。
fn check_root(signed: &Signed<Root>, prev: Option<&Root>) -> Result<(), Event> {
    let own = signed.signed.verify_role(signed);
    let by_prev = prev.map_or(Ok(()), |p| p.verify_role(signed));
    for (what, r) in [("own", own), ("previous", by_prev)] {
        if let Err(e) = r {
            tracing::warn!(keys = what, error = %e, "root not signed by a threshold of the keys; not written");
            return Err(r#ref(15));
        }
    }
    Ok(())
}

fn write_role<T: Role + serde::Serialize>(signed: &SignedRole<T>, dir: &Path) -> Result<(), Event> {
    rt()?.block_on(async { signed.write(dir, true).await.map_err(|_| r#ref(15)) })
}

fn role_keys(keys: &[SignerKey]) -> Result<RoleKeys, Event> {
    Ok(RoleKeys {
        keyids: keys.iter().map(key_id).collect::<Result<_, _>>()?,
        threshold: nz(1),
        _extra: HashMap::new(),
    })
}

impl TufRepo {
    pub fn new(dir: PathBuf) -> TufRepo {
        TufRepo { dir }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// `N.<役割>.json` の最大の N。`timestamp` は中身の版。
    pub fn latest(&self, role: &str) -> Option<u64> {
        if role == "timestamp" {
            let b = std::fs::read(self.dir.join("timestamp.json")).ok()?;
            let s: Signed<Timestamp> = serde_json::from_slice(&b).ok()?;
            return Some(s.signed.version.get());
        }
        let suffix = format!(".{role}.json");
        std::fs::read_dir(&self.dir)
            .ok()?
            .flatten()
            .filter_map(|e| {
                let n = e.file_name().to_str()?.to_string();
                n.strip_suffix(&suffix)?.parse::<u64>().ok()
            })
            .max()
    }

    pub fn read_latest(&self, role: &str) -> Option<(u64, Vec<u8>)> {
        let v = self.latest(role)?;
        let name = if role == "timestamp" {
            "timestamp.json".to_string()
        } else {
            format!("{v}.{role}.json")
        };
        Some((v, std::fs::read(self.dir.join(name)).ok()?))
    }

    /// 最初の root（アプリに埋め込む信頼の起点）。
    pub fn trusted_root(&self) -> Option<Vec<u8>> {
        std::fs::read(self.dir.join("1.root.json")).ok()
    }

    /// 置き場の全ファイル（名前 → 中身）。core-ref の `Tough::verify` に渡す形。
    pub fn tuf_set(&self) -> TufSet {
        let mut set = TufSet::new();
        if let Ok(rd) = std::fs::read_dir(&self.dir) {
            for e in rd.flatten() {
                if let (Some(n), Ok(b)) = (
                    e.file_name().to_str().map(str::to_string),
                    std::fs::read(e.path()),
                ) {
                    set.insert(n, b);
                }
            }
        }
        set
    }

    fn root_of(keys: &RoleKeySet, version: u64, days: i64) -> Result<Root, Event> {
        let mut keymap = HashMap::new();
        for k in keys
            .root
            .iter()
            .chain(&keys.targets)
            .chain(&keys.snapshot)
            .chain(&keys.timestamp)
        {
            keymap.insert(key_id(k)?, tuf_key(k));
        }
        let mut roles = HashMap::new();
        roles.insert(RoleType::Root, role_keys(&keys.root)?);
        roles.insert(RoleType::Targets, role_keys(&keys.targets)?);
        roles.insert(RoleType::Snapshot, role_keys(&keys.snapshot)?);
        roles.insert(RoleType::Timestamp, role_keys(&keys.timestamp)?);
        Ok(Root {
            spec_version: SPEC_VERSION.into(),
            consistent_snapshot: true,
            version: nz(version),
            expires: expires(days)?,
            keys: keymap,
            roles,
            _extra: HashMap::new(),
        })
    }

    fn latest_root(&self) -> Result<Signed<Root>, Event> {
        let (_, b) = self.read_latest("root").ok_or_else(|| r#ref(15))?;
        serde_json::from_slice(&b).map_err(|_| r#ref(15))
    }

    fn latest_targets(&self) -> Result<Signed<Targets>, Event> {
        let (_, b) = self.read_latest("targets").ok_or_else(|| r#ref(15))?;
        serde_json::from_slice(&b).map_err(|_| r#ref(15))
    }

    /// 版1の root。署名できる鍵（root の鍵のどれか）を渡す。
    pub fn init_root(
        &self,
        keys: &RoleKeySet,
        signers: &[Arc<dyn BundleSigner>],
        days: i64,
    ) -> Result<Vec<u8>, Event> {
        if self.latest("root").is_some() {
            return Err(r#ref(15));
        }
        let root = Self::root_of(keys, 1, days)?;
        let signed = sign_role(root.clone(), &KeyHolder::Root(root), signers)?;
        check_root(signed.signed(), None)?;
        std::fs::create_dir_all(&self.dir).map_err(|_| r#ref(15))?;
        write_role(&signed, &self.dir)?;
        Ok(signed.buffer().clone())
    }

    /// 鍵の入れ替え（第1章 18.3、第9章 4.3）：版を1つ上げ、古い root の鍵と新しい鍵の両方で署名する。
    pub fn rotate_root(
        &self,
        keys: &RoleKeySet,
        signers: &[Arc<dyn BundleSigner>],
        days: i64,
    ) -> Result<Vec<u8>, Event> {
        let old = self.latest_root()?;
        let root = Self::root_of(keys, old.signed.version.get() + 1, days)?;
        let by_old = sign_role(root.clone(), &KeyHolder::Root(old.signed.clone()), signers)?;
        let signed = sign_role(root.clone(), &KeyHolder::Root(root), signers)?
            .add_old_signatures(by_old.signed().signatures.clone())
            .map_err(|_| r#ref(15))?;
        check_root(signed.signed(), Some(&old.signed))?;
        write_role(&signed, &self.dir)?;
        Ok(signed.buffer().clone())
    }

    /// root の鍵を両方失った時の新しい連なり（第1章 18.3 の4。段1設計 決め33 の (3)）：前の最新の次の版を新しい鍵
    /// だけで署名して同じ置き場に書く。前の版の root の役割の鍵で署名できる署名者があれば REF-015（入れ替えを使う）。
    /// 前の root を信じる端末はこの版をたどれない（既存の利用者は入れ直す）。
    pub fn new_chain_root(
        &self,
        keys: &RoleKeySet,
        signers: &[Arc<dyn BundleSigner>],
        days: i64,
    ) -> Result<Vec<u8>, Event> {
        let old = self.latest_root()?;
        let old_ids = old
            .signed
            .roles
            .get(&RoleType::Root)
            .map(|r| r.keyids.clone())
            .unwrap_or_default();
        for s in signers {
            if old_ids.contains(&key_id(&s.public_key())?) {
                tracing::warn!(
                    "a key of the previous root can sign; rotate instead of starting a new chain"
                );
                return Err(r#ref(15));
            }
        }
        let root = Self::root_of(keys, old.signed.version.get() + 1, days)?;
        let signed = sign_role(root.clone(), &KeyHolder::Root(root), signers)?;
        check_root(signed.signed(), None)?;
        write_role(&signed, &self.dir)?;
        Ok(signed.buffer().clone())
    }

    /// 最上位の targets（直接の target は持たず、委任 `reference`・`release` だけ）。版は前の版＋1。
    pub fn sign_targets(
        &self,
        keys: &RoleKeySet,
        signers: &[Arc<dyn BundleSigner>],
        days: i64,
    ) -> Result<u64, Event> {
        let root = self.latest_root()?;
        let mut dkeys = HashMap::new();
        for k in keys.reference.iter().chain(&keys.release) {
            dkeys.insert(key_id(k)?, tuf_key(k));
        }
        let role = |name: &str, ks: &[SignerKey], glob: &str| -> Result<DelegatedRole, Event> {
            Ok(DelegatedRole {
                name: name.to_string(),
                keyids: ks.iter().map(key_id).collect::<Result<_, _>>()?,
                threshold: nz(1),
                paths: PathSet::Paths(vec![PathPattern::new(glob).map_err(|_| r#ref(15))?]),
                terminating: true,
                targets: None,
            })
        };
        let version = self.latest("targets").unwrap_or(0) + 1;
        let targets = Targets {
            spec_version: SPEC_VERSION.into(),
            version: nz(version),
            expires: expires(days)?,
            targets: HashMap::new(),
            delegations: Some(Delegations {
                keys: dkeys,
                roles: vec![
                    role("reference", &keys.reference, "reference/*")?,
                    role("release", &keys.release, "dist/*")?,
                ],
            }),
            _extra: HashMap::new(),
        };
        let signed = sign_role(targets, &KeyHolder::Root(root.signed), signers)?;
        write_role(&signed, &self.dir)?;
        Ok(version)
    }

    /// 委任 `release`（配布物の一覧）。版は前の版＋1。
    pub fn sign_release(
        &self,
        signers: &[Arc<dyn BundleSigner>],
        days: i64,
        dist: &[ReleaseTarget],
    ) -> Result<u64, Event> {
        let top = self.latest_targets()?;
        let delegations = top.signed.delegations.clone().ok_or_else(|| r#ref(15))?;
        let version = self.latest("release").unwrap_or(0) + 1;
        let mut targets = self.carried_release_targets(dist);
        for d in dist {
            let mut custom = HashMap::new();
            custom.insert(
                "version".to_string(),
                serde_json::Value::String(d.version.clone()),
            );
            if let Some(m) = &d.minimum_version {
                custom.insert(
                    "minimum_version".to_string(),
                    serde_json::Value::String(m.clone()),
                );
            }
            targets.insert(
                TargetName::new(format!("dist/{}", d.name)).map_err(|_| r#ref(15))?,
                Target {
                    length: d.length,
                    hashes: Hashes {
                        sha256: d.sha256.clone().into(),
                        _extra: HashMap::new(),
                    },
                    custom,
                    _extra: HashMap::new(),
                },
            );
        }
        let role = DelegatedTargets {
            name: "release".into(),
            targets: Targets {
                spec_version: SPEC_VERSION.into(),
                version: nz(version),
                expires: expires(days)?,
                targets,
                delegations: None,
                _extra: HashMap::new(),
            },
        };
        let signed = sign_role(role, &KeyHolder::Delegations(delegations), signers)?;
        write_role(&signed, &self.dir)?;
        Ok(version)
    }

    /// 前の release から残す target（第9章 5.1。段1設計 決め30）：委任 `release` は正式版とプレビュー版のそれぞれの
    /// 最新の版を持つ。前の target が公式の版なら、渡した物に公式の版が無い時だけ残す。プレビュー版なら、渡した物にプレビュー版が
    /// 無く、渡した公式の版の最大より高い時だけ残す。版の読めない target は残さない。前の release が無い・読めない時は空。
    fn carried_release_targets(&self, dist: &[ReleaseTarget]) -> HashMap<TargetName, Target> {
        let Some((_, b)) = self.read_latest("release") else {
            return HashMap::new();
        };
        let Ok(prev) = serde_json::from_slice::<Signed<Targets>>(&b) else {
            return HashMap::new();
        };
        let new: Vec<semver::Version> = dist
            .iter()
            .filter_map(|d| semver::Version::parse(&d.version).ok())
            .collect();
        let official_max = new.iter().filter(|v| !is_preview(v)).max();
        let any_preview = new.iter().any(is_preview);
        prev.signed
            .targets
            .into_iter()
            .filter(|(_, t)| {
                let Some(v) = t
                    .custom
                    .get("version")
                    .and_then(|x| x.as_str())
                    .and_then(|s| semver::Version::parse(s).ok())
                else {
                    return false;
                };
                if is_preview(&v) {
                    !any_preview && official_max.is_none_or(|m| v > *m)
                } else {
                    official_max.is_none()
                }
            })
            .collect()
    }

    /// `tuf-online` の仕事：snapshot（targets・reference・release の最新）と timestamp を署名し直す。
    pub fn sign_online(
        &self,
        signers: &[Arc<dyn BundleSigner>],
        exp: Expiry,
    ) -> Result<(u64, u64), Event> {
        let root = self.latest_root()?;
        let mut meta = HashMap::new();
        for role in ["targets", "reference", "release"] {
            if let Some((v, b)) = self.read_latest(role) {
                meta.insert(
                    format!("{role}.json"),
                    Metafile {
                        length: Some(b.len() as u64),
                        hashes: Some(Hashes {
                            sha256: sha(&b).into(),
                            _extra: HashMap::new(),
                        }),
                        version: nz(v),
                        _extra: HashMap::new(),
                    },
                );
            }
        }
        if !meta.contains_key("targets.json") {
            return Err(r#ref(15));
        }
        let sv = self.latest("snapshot").unwrap_or(0) + 1;
        let mut snapshot = Snapshot::new(SPEC_VERSION.into(), nz(sv), expires(exp.snapshot)?);
        snapshot.meta = meta;
        let signed_snapshot = sign_role(snapshot, &KeyHolder::Root(root.signed.clone()), signers)?;
        write_role(&signed_snapshot, &self.dir)?;
        let tv = self.latest("timestamp").unwrap_or(0) + 1;
        let mut tmeta = HashMap::new();
        tmeta.insert(
            "snapshot.json".to_string(),
            Metafile {
                length: Some(*signed_snapshot.length()),
                hashes: Some(Hashes {
                    sha256: signed_snapshot.sha256().to_vec().into(),
                    _extra: HashMap::new(),
                }),
                version: nz(sv),
                _extra: HashMap::new(),
            },
        );
        let mut timestamp = Timestamp::new(SPEC_VERSION.into(), nz(tv), expires(exp.timestamp)?);
        timestamp.meta = tmeta;
        let signed_ts = sign_role(timestamp, &KeyHolder::Root(root.signed), signers)?;
        write_role(&signed_ts, &self.dir)?;
        Ok((sv, tv))
    }
}
