// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! TUF の検証（第8章 3.4 の表の2、第9章 4.3）。tough に、core-net で取ったメタデータを返す `MapTransport` を渡す（段1設計 3）。

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use core_common::error::Event;
use tough::schema::{DelegatedRole, RoleType, Target};
use tough::{ExpirationEnforcement, RepositoryLoader, TargetName};
use url::Url;

use crate::r#ref;

pub(crate) const META_BASE: &str = "tuf://meta/";
pub(crate) const TARGETS_BASE: &str = "tuf://targets/";

/// `tuf/` のファイル名 → 中身。root の版の連なり（`N.root.json`）を含む。
pub type TufSet = BTreeMap<String, Vec<u8>>;

/// tough が求めるファイルを手元の写しから返す。無い物は記録する。
#[derive(Clone, Debug)]
pub struct MapTransport {
    files: Arc<Mutex<TufSet>>,
    absent: Arc<Mutex<BTreeSet<String>>>,
    wanted: Arc<Mutex<BTreeSet<String>>>,
}

impl MapTransport {
    pub fn new(files: TufSet, absent: BTreeSet<String>) -> MapTransport {
        MapTransport {
            files: Arc::new(Mutex::new(files)),
            absent: Arc::new(Mutex::new(absent)),
            wanted: Arc::new(Mutex::new(BTreeSet::new())),
        }
    }
    /// 求められて無かった名前（`absent` に無い物）。
    pub fn wanted(&self) -> Vec<String> {
        self.wanted.lock().unwrap().iter().cloned().collect()
    }
}

fn name_of(url: &Url) -> String {
    url.path()
        .trim_start_matches('/')
        .trim_start_matches("meta/")
        .to_string()
}

#[async_trait::async_trait]
impl tough::Transport for MapTransport {
    async fn fetch(&self, url: Url) -> Result<tough::TransportStream, tough::TransportError> {
        let name = name_of(&url);
        if let Some(b) = self.files.lock().unwrap().get(&name) {
            let bytes = bytes::Bytes::from(b.clone());
            return Ok(Box::pin(futures_util::stream::once(
                async move { Ok(bytes) },
            )));
        }
        if !self.absent.lock().unwrap().contains(&name) {
            self.wanted.lock().unwrap().insert(name.clone());
        }
        Err(tough::TransportError::new(
            tough::TransportErrorKind::FileNotFound,
            url,
        ))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    /// 切れていれば取得の失敗として扱う（網から）。
    pub timestamp_expired: bool,
    pub bundle_version: u32,
    /// 委任 `reference` の期限（120日）。切れは印だけ。
    pub reference_expiry: Option<String>,
    pub reference_expired: bool,
}

/// 検証に通った後の読み口。
pub struct Loaded {
    pub repo: tough::Repository,
    pub timestamp_expired: bool,
    pub reference_expiry: Option<String>,
    pub reference_expired: bool,
    /// 委任 `release` の期限が切れている（段1設計 決め25。更新の案内の検証が見る）。
    pub release_expired: bool,
    /// 期限を見る読み方だった（網から。キット・ファイルからは偽。`verify` の `enforce_timestamp`）。
    pub enforced: bool,
    pub root_version: u64,
    pub now: jiff::Timestamp,
}

impl Loaded {
    pub fn target(&self, name: &str) -> Option<Target> {
        let n = TargetName::new(name).ok()?;
        self.repo
            .targets()
            .signed
            .find_target(&n, false)
            .ok()
            .cloned()
    }
    pub(crate) fn target_sha256(&self, name: &str) -> Option<String> {
        let t = self.target(name)?;
        Some(core_common::hash::hex(t.hashes.sha256.as_ref()))
    }
    pub(crate) fn delegated(&self, name: &str) -> Option<&DelegatedRole> {
        self.repo.delegated_role(name)
    }
    /// 委任 `release` の各 target の `custom.minimum_version` の最大（第9章 4.2）。
    pub fn release_minimum_version(&self) -> Option<semver::Version> {
        let role = self.delegated("release")?;
        let targets = role.targets.as_ref()?;
        targets
            .signed
            .targets
            .values()
            .filter_map(|t| t.custom.get("minimum_version"))
            .filter_map(|v| v.as_str())
            .filter_map(|s| semver::Version::parse(s).ok())
            .max()
    }
    /// timestamp の版（戻しの確かめ。段1設計 決め26）。
    pub fn timestamp_version(&self) -> u64 {
        self.repo.timestamp().signed.version.get()
    }
    /// snapshot の版（戻しの確かめと、最低限の版の新しさの比べ。決め26）。
    pub fn snapshot_version(&self) -> u64 {
        self.repo.snapshot().signed.version.get()
    }
    /// 検証した root の timestamp・snapshot の役割の鍵の番号（小文字の16進、並べ替え済み）。鍵が替わったかを
    /// 戻しの記録と比べる（TUF の仕様 5.3.11。段1設計 決め28）。
    pub fn online_keyids(&self) -> (Vec<String>, Vec<String>) {
        let root = &self.repo.root().signed;
        let ids = |t: RoleType| -> Vec<String> {
            let mut v: Vec<String> = root
                .roles
                .get(&t)
                .map(|r| r.keyids.iter().map(|k| core_common::hash::hex(k)).collect())
                .unwrap_or_default();
            v.sort();
            v
        };
        (ids(RoleType::Timestamp), ids(RoleType::Snapshot))
    }
    pub fn verdict(&self, bundle_version: u32) -> Verdict {
        Verdict {
            timestamp_expired: self.timestamp_expired,
            bundle_version,
            reference_expiry: self.reference_expiry.clone(),
            reference_expired: self.reference_expired,
        }
    }
}

pub trait BundleVerifier: Send + Sync {
    /// `trusted_root` は埋め込みの初版（または手元の最新の root）。`enforce_timestamp` が偽なら timestamp の切れを印にとどめる。
    fn verify(
        &self,
        trusted_root: &[u8],
        set: &TufSet,
        enforce_timestamp: bool,
    ) -> Result<Loaded, Event>;
    /// 読んでみて、tough が求めて無かったファイルの名前（取りに行く物）。
    fn wanted(&self, trusted_root: &[u8], set: &TufSet, absent: &BTreeSet<String>) -> Vec<String>;
}

pub struct Tough;

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("tokio")
}

fn datastore_dir() -> std::path::PathBuf {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let d = std::env::temp_dir().join(format!("c2pa4cosplayer-tuf-{}-{t}", std::process::id()));
    let _ = std::fs::create_dir_all(&d);
    d
}

fn load(
    trusted_root: &[u8],
    transport: MapTransport,
) -> Result<tough::Repository, Box<tough::error::Error>> {
    let ds = datastore_dir();
    let r = runtime().block_on(
        RepositoryLoader::new(
            &trusted_root,
            Url::parse(META_BASE).unwrap(),
            Url::parse(TARGETS_BASE).unwrap(),
        )
        .transport(transport)
        .datastore(&ds)
        .expiration_enforcement(ExpirationEnforcement::Unsafe)
        .load(),
    );
    let _ = std::fs::remove_dir_all(&ds);
    r.map_err(Box::new)
}

impl BundleVerifier for Tough {
    fn verify(
        &self,
        trusted_root: &[u8],
        set: &TufSet,
        enforce_timestamp: bool,
    ) -> Result<Loaded, Event> {
        let absent: BTreeSet<String> = BTreeSet::new();
        let transport = MapTransport::new(set.clone(), absent);
        let repo = load(trusted_root, transport).map_err(|e| {
            tracing::warn!(error = %e, "tuf load");
            r#ref(3)
        })?;
        let now = jiff::Timestamp::now();
        if repo.root().signed.expires < now
            || repo.targets().signed.expires < now
            || repo.snapshot().signed.expires < now
        {
            return Err(r#ref(3));
        }
        let timestamp_expired = repo.timestamp().signed.expires < now;
        if timestamp_expired && enforce_timestamp {
            return Err(r#ref(9));
        }
        let (reference_expiry, reference_expired) = match repo
            .delegated_role("reference")
            .and_then(|r| r.targets.as_ref())
        {
            Some(t) => (Some(t.signed.expires.to_string()), t.signed.expires < now),
            None => (None, false),
        };
        // 委任 release の切れは更新の案内の検証だけが断る（参照情報の取得は委任 release を使わない。決め25）
        let release_expired = repo
            .delegated_role("release")
            .and_then(|r| r.targets.as_ref())
            .is_some_and(|t| t.signed.expires < now);
        let root_version = repo.root().signed.version.get();
        Ok(Loaded {
            repo,
            timestamp_expired,
            reference_expiry,
            reference_expired,
            release_expired,
            enforced: enforce_timestamp,
            root_version,
            now,
        })
    }

    fn wanted(&self, trusted_root: &[u8], set: &TufSet, absent: &BTreeSet<String>) -> Vec<String> {
        let transport = MapTransport::new(set.clone(), absent.clone());
        let _ = load(trusted_root, transport.clone());
        transport.wanted()
    }
}
