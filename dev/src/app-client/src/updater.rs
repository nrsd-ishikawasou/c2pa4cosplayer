// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 更新（第9章 4.1・4.5、第1章 7.6。段1設計 7）。案内の検証は core-ref（TUF）、取得は core-net、更新の電子署名は minisign、入れ替えは app-tauri。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_common::error::Event;
use core_net::headers::Headers;
use core_net::limits::{Limits, Target};
use core_net::sources::CheckKind;
use core_ref::tuf::{BundleVerifier, Tough};
use core_ref::update::Verified;
use serde::{Deserialize, Serialize};
use url::Url;

use crate::minisign::{self, PublicKey, SignatureBox};
use crate::{keys, upd, App, CHECK_INTERVAL_HOURS};

/// 持ち出しキット・手で適用する配布物の上限（第9章 4.5）。
pub const IMPORT_MAX: u64 = 500 * 1024 * 1024;
/// 更新の案内の置き場（公開ページ・ミラーの相対。第9章 4.3）。
pub const MANIFEST_PATH: &str = "update/latest.json";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Available {
    pub version: semver::Version,
    pub url: String,
    pub sha256: String,
    pub length: u64,
    pub signature: String,
    pub notes: String,
}

impl From<Verified> for Available {
    fn from(v: Verified) -> Available {
        Available {
            version: v.version,
            url: v.url.to_string(),
            sha256: v.sha256,
            length: v.length,
            signature: v.signature,
            notes: v.notes,
        }
    }
}

/// 控えた配布物（検証済み。`device.update.staged`）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct Staged {
    pub version: String,
    pub path: PathBuf,
    pub sha256: String,
    pub signature: String,
    #[serde(default)]
    pub verified: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ApplyTrigger {
    Close,
    Now,
    NextStart,
}

/// OS のコード署名の検証（B-341）。この機械では未実装（UPD-005）。
pub trait CodeSignVerifier: Send + Sync {
    fn verify(&self, artifact: &Path) -> Result<(), Event>;
}

pub struct NoCodeSignVerifier;
impl CodeSignVerifier for NoCodeSignVerifier {
    fn verify(&self, _artifact: &Path) -> Result<(), Event> {
        Err(upd(5))
    }
}

pub struct Updater<'a> {
    pub app: &'a Arc<App>,
    pub code_sign: Box<dyn CodeSignVerifier>,
}

impl<'a> Updater<'a> {
    pub fn new(app: &'a Arc<App>) -> Updater<'a> {
        Updater {
            app,
            code_sign: Box::new(NoCodeSignVerifier),
        }
    }
    pub fn with_code_sign(mut self, v: Box<dyn CodeSignVerifier>) -> Updater<'a> {
        self.code_sign = v;
        self
    }

    fn pubkey(&self) -> Result<PublicKey, Event> {
        PublicKey::parse(&self.app.update_pubkey)
    }

    /// 1 確かめる：公開ページ、次にミラー。24時間以内に済んでいれば飛ばす。
    pub fn check(&self) -> Result<Option<Available>, Event> {
        let app = self.app;
        if !app.online {
            return Ok(None);
        }
        if app.sources.checked_within(
            CheckKind::Update,
            time::Duration::hours(CHECK_INTERVAL_HOURS),
        ) {
            return Ok(None);
        }
        let headers = Headers::for_app(&app.app_version);
        let mut last = upd(1);
        for s in app.sources.ordered() {
            let Ok(url) = s.base.join(MANIFEST_PATH) else {
                continue;
            };
            match app.http.fetch(Target::Manifest, &url, &headers) {
                Ok(resp) if resp.status == 200 => {
                    let v = app
                        .fetcher
                        .read()
                        .unwrap()
                        .verify_update_manifest(&resp.body, &app.platform);
                    match v {
                        Ok(v) => {
                            let _ = app.sources.mark_checked(&s.base, CheckKind::Update);
                            let me =
                                semver::Version::parse(&app.app_version).map_err(|_| upd(3))?;
                            return Ok((v.version > me).then(|| v.into()));
                        }
                        Err(e) => {
                            let _ = app.sources.report_bad_content(&s.base);
                            last = e;
                        }
                    }
                }
                Ok(_) | Err(_) => {
                    let _ = app.sources.report_failure(&s.base);
                }
            }
        }
        Err(last)
    }

    fn temp_dir(&self) -> PathBuf {
        self.app.paths.cache_dir().join("update")
    }

    /// 2 取得する：従量制なら取らない、空きは2倍、上限 500MB・30分、取得後に SHA-256 と大きさ。
    pub fn download(&self, av: &Available) -> Result<Staged, Event> {
        let app = self.app;
        let skip_metered = app
            .settings
            .get(keys::SKIP_ON_METERED)
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        if skip_metered && app.reach.is_metered() {
            return Err(upd(1));
        }
        let dir = self.temp_dir();
        std::fs::create_dir_all(&dir).map_err(|_| crate::sto(6))?;
        if let Ok(free) = core_store::space::free_space(&dir) {
            if free < av.length.saturating_mul(2) {
                return Err(upd(1));
            }
        }
        let url = Url::parse(&av.url).map_err(|_| upd(2))?;
        let name = url
            .path_segments()
            .and_then(|mut s| s.next_back())
            .filter(|n| !n.is_empty())
            .unwrap_or("update.bin")
            .to_string();
        let dest = dir.join(format!("{}-{}", av.version, name));
        let headers = Headers::for_app(&app.app_version);
        app.http
            .fetch_to_file(Target::Distributable, &url, &headers, &dest)
            .map_err(|_| upd(2))?;
        let staged = Staged {
            version: av.version.to_string(),
            path: dest,
            sha256: av.sha256.clone(),
            signature: av.signature.clone(),
            verified: false,
        };
        Self::check_size_and_hash(&staged, av.length)?;
        Ok(staged)
    }

    pub fn check_size_and_hash(staged: &Staged, length: u64) -> Result<(), Event> {
        let meta = std::fs::metadata(&staged.path).map_err(|_| upd(2))?;
        if length != 0 && meta.len() != length {
            let _ = std::fs::remove_file(&staged.path);
            return Err(upd(2));
        }
        let h = core_common::hash::sha256_file(&staged.path).map_err(|_| upd(2))?;
        if core_common::hash::hex(&h) != staged.sha256.to_ascii_lowercase() {
            let _ = std::fs::remove_file(&staged.path);
            return Err(upd(2));
        }
        Ok(())
    }

    /// 3 検証する：更新の電子署名（minisign）と版の一致。通れば控えとして記録する。
    pub fn verify(&self, staged: &Staged) -> Result<Staged, Event> {
        let pk = self.pubkey()?;
        let sig = SignatureBox::parse(&staged.signature)?;
        let bytes = std::fs::read(&staged.path).map_err(|_| upd(2))?;
        minisign::verify(&pk, &sig, &bytes)?;
        let me = semver::Version::parse(&self.app.app_version).map_err(|_| upd(3))?;
        let v = semver::Version::parse(&staged.version).map_err(|_| upd(3))?;
        if v <= me {
            return Err(upd(3));
        }
        let mut s = staged.clone();
        s.verified = true;
        self.app.settings.set(
            keys::UPDATE_STAGED,
            serde_json::to_value(&s).map_err(|_| upd(3))?,
        )?;
        Ok(s)
    }

    pub fn staged(&self) -> Option<Staged> {
        self.app
            .settings
            .get(keys::UPDATE_STAGED)
            .and_then(|v| serde_json::from_value::<Staged>(v).ok())
            .filter(|s| s.verified && s.path.is_file())
    }

    pub fn pending_marker(&self) -> PathBuf {
        self.app.paths.state_dir().join("update-pending")
    }

    /// `state/update-pending` の印（OS の終了。次の起動で画面の前に入れ替える）。
    pub fn mark_pending(&self) -> Result<(), Event> {
        std::fs::write(self.pending_marker(), b"").map_err(|_| crate::sto(6))
    }

    /// 4〜5 入れ替えの時期。`Close`・`Now` は app-tauri が plugin で入れ替える。本体は時期の記録だけ。
    pub fn apply_on(&self, trigger: ApplyTrigger) -> Result<Option<Staged>, Event> {
        let Some(s) = self.staged() else {
            return Ok(None);
        };
        if trigger == ApplyTrigger::NextStart {
            self.mark_pending()?;
        }
        Ok(Some(s))
    }

    /// 起動の直列の先頭：印があり控えがあれば、殻が画面を出す前に入れ替える（第9章 4.1。段1設計 決め48）。印はここで
    /// 消さず、入れ替えの後（成功・失敗とも）に `clear_pending_marker` で消す（途中で落ちても次の起動で試す。監査 AU1）。
    /// 控えが無ければ印だけ消して偽（入れ替えの輪にしない。監査 AU2）。
    pub fn pending(&self) -> bool {
        let marker = self.pending_marker();
        if !marker.exists() {
            return false;
        }
        if self.staged().is_none() {
            self.clear_pending_marker();
            return false;
        }
        true
    }

    /// 起動の入れ替えの印を消す（入れ替えの後）。
    pub fn clear_pending_marker(&self) {
        let _ = std::fs::remove_file(self.pending_marker());
    }

    /// 控えを捨てる（入れ替えの後・古い版）。
    pub fn clear_staged(&self) -> Result<(), Event> {
        if let Some(s) = self.staged() {
            let _ = std::fs::remove_file(&s.path);
        }
        self.app
            .settings
            .set(keys::UPDATE_STAGED, serde_json::Value::Null)
    }

    /// 持ち出しキットから手で適用する（第9章 4.5）：500MB まで、キットの TUF、OS のコード署名、更新の電子署名。
    pub fn import_update_file(&self, path: &Path) -> Result<Staged, Event> {
        let meta = std::fs::metadata(path).map_err(|_| upd(4))?;
        if meta.len() > IMPORT_MAX {
            return Err(upd(4));
        }
        let kit_root = Self::kit_root_of(path).ok_or_else(|| upd(4))?;
        let tuf_dir = kit_root.join("reference").join("tuf");
        let mut set: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        if let Ok(rd) = std::fs::read_dir(&tuf_dir) {
            for e in rd.flatten() {
                if let Ok(b) = std::fs::read(e.path()) {
                    set.insert(e.file_name().to_string_lossy().into_owned(), b);
                }
            }
        }
        let trusted = self.app.ref_store.newest_root().unwrap_or_default();
        let loaded = Tough.verify(&trusted, &set, false)?;
        let manifest =
            std::fs::read(kit_root.join("dist").join("latest.json")).map_err(|_| upd(4))?;
        let v = core_ref::update::verify_manifest(
            &self.app.schema,
            &loaded,
            &manifest,
            &self.app.platform,
        )?;
        let sig_path = PathBuf::from(format!("{}.sig", path.display()));
        let signature = std::fs::read_to_string(&sig_path)
            .ok()
            .map(|s| s.trim().to_string())
            .unwrap_or(v.signature.clone());
        let staged = Staged {
            version: v.version.to_string(),
            path: path.to_path_buf(),
            sha256: v.sha256.clone(),
            signature,
            verified: false,
        };
        Self::check_size_and_hash(&staged, v.length)?;
        self.code_sign.verify(path)?;
        self.verify(&staged)
    }

    /// `<kit>/dist/<版>/<OS>/<配布物>` からキットの根。
    pub fn kit_root_of(artifact: &Path) -> Option<PathBuf> {
        let mut p = artifact.parent()?;
        for _ in 0..4 {
            if p.join("SHA256SUMS").is_file() && p.join("dist").is_dir() {
                return Some(p.to_path_buf());
            }
            p = p.parent()?;
        }
        None
    }

    pub fn limits() -> Limits {
        Limits::for_target(Target::Distributable)
    }
}
