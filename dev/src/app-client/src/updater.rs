// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 更新（第9章 4.1・4.5、第1章 7.6。段1設計 7）。案内の検証は core-ref（TUF）、取得は core-net、更新の電子署名は minisign、入れ替えは app-tauri。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_common::error::{Arg, Category, Event};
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
/// 更新の案内の置き場（公開ページ・ミラーの相対。第9章 4.3・5.1）。見分けと道は core-ref の物（段1設計 決め138 (4)）。
pub use core_ref::update::{MANIFEST_PATH, PREVIEW_MANIFEST_PATH};

/// 引く案内の道（決め138 (1)）：プレビュー版はプレビュー版の案内と公式の案内、ほか（読めない版を含む）は公式だけ。
pub fn manifest_paths(app_version: &str) -> &'static [&'static str] {
    match semver::Version::parse(app_version) {
        Ok(v) if core_ref::update::is_preview(&v) => &[PREVIEW_MANIFEST_PATH, MANIFEST_PATH],
        _ => &[MANIFEST_PATH],
    }
}

/// 更新を入れ替えられない場所の見分け（第9章 2.1。段1設計 決め144 (a)。本体は `install_location`）。
pub use crate::install_location::{app_bundle, read_only_install};

/// 検証に通った案内のうち版の最も高い物（決め138 (2)。正式の版は同じ年.月.連番のプレビュー版より高い）。
pub fn newest(verified: Vec<Verified>) -> Option<Verified> {
    verified
        .into_iter()
        .max_by(|a, b| a.version.cmp(&b.version))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Available {
    pub version: semver::Version,
    pub url: String,
    pub sha256: String,
    pub length: u64,
    pub signature: String,
    pub notes: String,
    /// 案内を取った取得先の元（失敗した取得先を後ろに回す。第9章 4.3。段1設計 決め102）。
    pub source: Url,
    /// 確かめた時の案内のバイトと、配布物を確かめた TUF の組（持ち出しキットの `dist/latest.json`・`dist/tuf/`。
    /// 第9章 5。段1設計 決め139）。
    pub manifest: Vec<u8>,
    pub tuf: core_ref::TufSet,
}

impl Available {
    fn from_verified(
        v: Verified,
        source: Url,
        manifest: Vec<u8>,
        tuf: core_ref::TufSet,
    ) -> Available {
        Available {
            version: v.version,
            url: v.url.to_string(),
            sha256: v.sha256,
            length: v.length,
            signature: v.signature,
            notes: v.notes,
            source,
            manifest,
            tuf,
        }
    }

    /// 配布物の名（案内の URL の最後の区切り。TUF の target `dist/<名>` と同じ。無ければ `update.bin`）。取得の置き場
    /// と持ち出しキットの写しの名に使う（決め139）。
    pub fn file_name(&self) -> String {
        Url::parse(&self.url)
            .ok()
            .and_then(|u| {
                u.path_segments()
                    .and_then(|mut s| s.next_back())
                    .filter(|n| !n.is_empty())
                    .map(str::to_string)
            })
            .unwrap_or_else(|| "update.bin".to_string())
    }
}

/// 取得先ごとに続けて失敗した数の上限（第1章 4.2 末尾の共通の再試行の3回。第9章 4.1 の段2）。
pub const FAILURES_PER_SOURCE: u32 = 3;

/// 更新の状態（第9章 4.1 の段2・3。G-21 の行と知らせの材料。記憶だけ。段1設計 決め102）。
#[derive(Clone, Debug, Default)]
pub struct UpdateStatus {
    /// 取得している版（段2「更新を準備しています」）。
    pub preparing: Option<String>,
    /// 取れない理由（UPD-001：`metered`・`space`・`unreachable`。G-21 に1行）。
    pub waiting: Option<String>,
    /// 取得先ごとの続けて失敗した数（鍵は取得先の元の URL）。
    pub failures: BTreeMap<String, u32>,
    /// 最後の失敗の番号（UPD-002：全部の取得先で3回ずつ、UPD-003：検証）。
    pub failed: Option<String>,
    /// 取る案内（確かめは24時間に1度なので、取り直しに覚えておく）。
    pub available: Option<Available>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    /// 取り直す（その取得先が3回に届いていれば後ろに回す）。
    Retry { rotate: bool },
    /// 全部の取得先が3回ずつ続けて失敗した：知らせて諦める。
    GiveUp,
}

impl UpdateStatus {
    /// 取得の失敗を1つ数える（純な関数。段2設計 決め102 の項3）。
    pub fn on_failure(&mut self, source: &str, sources: &[String]) -> Next {
        let n = self.failures.entry(source.to_string()).or_insert(0);
        *n += 1;
        let rotate = *n >= FAILURES_PER_SOURCE;
        let all = !sources.is_empty()
            && sources
                .iter()
                .all(|s| self.failures.get(s).copied().unwrap_or(0) >= FAILURES_PER_SOURCE);
        if all {
            self.failures.clear();
            self.available = None;
            self.failed = Some("UPD-002".into());
            Next::GiveUp
        } else {
            Next::Retry { rotate }
        }
    }
    /// 取得と検証が通った。
    pub fn on_success(&mut self) {
        self.failures.clear();
        self.waiting = None;
        self.failed = None;
        self.available = None;
    }
}

/// UPD-001 に理由の字を添える（G-21 の1行。`metered`・`space`）。
fn upd_why(why: &str) -> Event {
    let mut e = upd(1);
    e.args.push(Arg::Text(why.into()));
    e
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

/// OS のコード署名の検証（B-341）。Windows・macOS の実装は `codesign::OsCodeSignVerifier`（Linux と、自身が署名されていない
/// 時は UPD-005。段1設計 決め124）。試験は差し替える（`with_code_sign`）。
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
            // OS のコード署名の確かめ（B-341。Linux は UPD-005 のまま。段1設計 決め124）
            code_sign: Box::new(crate::codesign::OsCodeSignVerifier {
                work: app.paths.cache_dir().join("codesign"),
            }),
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
        self.check_now()
    }

    /// 24時間の飛ばしをしない確かめ（取得の取り直し。失敗した取得先は後ろに回してあるので、次の取得先の案内（その
    /// 取得先の配布物を指す）で取る。第9章 4.3。段1設計 決め102）。
    pub fn check_now(&self) -> Result<Option<Available>, Event> {
        let app = self.app;
        if !app.online {
            return Ok(None);
        }
        let headers = Headers::for_app(&app.app_version);
        let mut last = upd(1);
        for s in app.sources.ordered() {
            // 道ごとに引き、検証に通った案内から版の最も高い物を取る（プレビュー版はプレビュー版と公式の2つ。段1設計 決め138）
            let mut verified = Vec::new();
            let mut bad = None;
            for path in manifest_paths(&app.app_version) {
                let Ok(url) = s.base.join(path) else {
                    continue;
                };
                if let Ok(resp) = app.http.fetch(Target::Manifest, &url, &headers) {
                    if resp.status == 200 {
                        match app
                            .fetcher
                            .read()
                            .unwrap()
                            .verify_update_manifest_with_set(&resp.body, &app.platform)
                        {
                            // 案内のバイトと組は持ち出しキットのために持つ（決め139）
                            Ok((v, set)) => verified.push((v, resp.body, set)),
                            Err(e) => bad = Some(e),
                        }
                    }
                }
            }
            if let Some((v, manifest, set)) = verified
                .into_iter()
                .max_by(|a, b| a.0.version.cmp(&b.0.version))
            {
                let _ = app.sources.mark_checked(&s.base, CheckKind::Update);
                let me = semver::Version::parse(&app.app_version).map_err(|_| upd(3))?;
                return Ok((v.version > me)
                    .then(|| Available::from_verified(v, s.base.clone(), manifest, set)));
            }
            match bad {
                Some(e) => {
                    let _ = app.sources.report_bad_content(&s.base);
                    last = e;
                }
                None => {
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
            return Err(upd_why("metered"));
        }
        let dir = self.temp_dir();
        std::fs::create_dir_all(&dir).map_err(|_| crate::sto(6))?;
        if let Ok(free) = core_store::space::free_space(&dir) {
            if free < av.length.saturating_mul(2) {
                return Err(upd_why("space"));
            }
        }
        let url = Url::parse(&av.url).map_err(|_| upd(2))?;
        let name = av.file_name();
        let dest = dir.join(format!("{}-{}", av.version, name));
        let headers = Headers::for_app(&app.app_version);
        // 接続・時間切れ・2xx でない（NET）は NET のまま返す（裏の仕事の再試行。第1章 4.2 末尾）。それ以外は UPD-002
        app.http
            .fetch_to_file(Target::Distributable, &url, &headers, &dest)
            .map_err(|e| {
                if e.category == Category::NET {
                    e
                } else {
                    upd(2)
                }
            })?;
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
        // 版の照合（第9章 4.3。段1設計 決め137 (1)）：電子署名で守られた信頼された注記の `version:` が置いた物の版と同じ。
        // 注記は運営者ツールの形（app-operator の release.rs の trusted_comment）で、tauri-plugin-updater の照らしと同じ
        let signed = sig
            .trusted_comment
            .split('\t')
            .find_map(|field| field.strip_prefix("version:"))
            .and_then(|v| semver::Version::parse(v.trim_start_matches('v')).ok());
        if signed.is_none() || signed != semver::Version::parse(&staged.version).ok() {
            return Err(upd(3));
        }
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

    /// 2 取得する・3 検証する（第9章 4.1 の段2・3。状態と知らせ。段1設計 決め102）。取り直しが要る時は NET-001 を
    /// 返す（呼ぶ側が裏の仕事の再試行に積む）。
    pub fn attempt(&self, av: &Available) -> Result<(), Event> {
        {
            let mut st = self.app.update_status.lock().unwrap();
            st.preparing = Some(av.version.to_string());
            st.available = Some(av.clone());
        }
        let r = self.attempt_inner(av);
        self.app.update_status.lock().unwrap().preparing = None;
        r
    }

    fn attempt_inner(&self, av: &Available) -> Result<(), Event> {
        let app = self.app;
        match self.download(av) {
            Ok(staged) => match self.verify(&staged) {
                Ok(_) => {
                    // 照らしに通った写しを、案内と組と一緒に持ち出しキットのために1版だけ残す（第9章 5。決め139）
                    let name = av.file_name();
                    if let Err(e) = crate::kit::PortableKit::keep_distributable(
                        app,
                        &staged.version,
                        &staged.path,
                        &staged.signature,
                        Some(crate::kit::KitMeta {
                            file_name: &name,
                            manifest: &av.manifest,
                            tuf: &av.tuf,
                        }),
                    ) {
                        tracing::warn!(error_number = %e.number_text(), "cannot keep the kit copy");
                    }
                    app.update_status.lock().unwrap().on_success();
                    app.events().emit(crate::events::Event::UpdateReady {
                        version: av.version.to_string(),
                    });
                    Ok(())
                }
                // 検証に通らなければ捨てる。操作の記録に残し「更新を検証できませんでした」（段3。台帳 UPD-003）
                Err(e) => {
                    tracing::warn!(error_number = "UPD-003", cause = %e.number_text(), version = %av.version, "update not verified");
                    let _ = std::fs::remove_file(&staged.path);
                    {
                        let mut st = app.update_status.lock().unwrap();
                        st.failures.clear();
                        st.available = None;
                        st.failed = Some("UPD-003".into());
                    }
                    app.events()
                        .notice("notice.update_unverified", Some("UPD-003"), vec![]);
                    Ok(())
                }
            },
            // 取れる状態にない（従量制・空き）：次の確かめで試す。G-21 に1行（台帳 UPD-001）
            Err(e) if e.category == Category::UPD && e.number == 1 => {
                let why = e
                    .args
                    .iter()
                    .find_map(|a| match a {
                        Arg::Text(t) => Some(t.clone()),
                        _ => None,
                    })
                    .unwrap_or_else(|| "unreachable".into());
                app.update_status.lock().unwrap().waiting = Some(why);
                Ok(())
            }
            // 取得の失敗：取得先ごとに数え、3回で後ろに回す。全部で3回ずつ続いたら知らせる（段2。台帳 UPD-002）
            Err(e)
                if e.category == Category::NET
                    || (e.category == Category::UPD && e.number == 2) =>
            {
                tracing::info!(error_number = %e.number_text(), source = %av.source, "update download failed");
                let sources: Vec<String> = app
                    .sources
                    .ordered()
                    .iter()
                    .map(|s| s.base.to_string())
                    .collect();
                let next = app
                    .update_status
                    .lock()
                    .unwrap()
                    .on_failure(av.source.as_str(), &sources);
                match next {
                    Next::GiveUp => {
                        app.events()
                            .notice("notice.update_failed", Some("UPD-002"), vec![]);
                        Ok(())
                    }
                    Next::Retry { rotate } => {
                        if rotate {
                            let _ = app.sources.report_failure(&av.source);
                        }
                        Err(Event::new(Category::NET, 1))
                    }
                }
            }
            Err(e) => Err(e),
        }
    }

    /// 置いた物の記録そのもの（確かめ済みで配布物が在る）。
    fn stored(&self) -> Option<Staged> {
        self.app
            .settings
            .get(keys::UPDATE_STAGED)
            .and_then(|v| serde_json::from_value::<Staged>(v).ok())
            .filter(|s| s.verified && s.path.is_file())
    }

    /// 入れ替えを待つ置いた物：今の版より新しい物だけ（段1設計 決め137 (6)。Windows の入れ替えは工程を終えて
    /// `clear_staged` が呼ばれないので、新しい版の起動で同じ版の記録が残る）。
    pub fn staged(&self) -> Option<Staged> {
        let me = semver::Version::parse(&self.app.app_version).ok()?;
        self.stored()
            .filter(|s| semver::Version::parse(&s.version).is_ok_and(|v| v > me))
    }

    /// 今の版より新しくない置いた物の記録と配布物を片付ける（起動の直列。決め137 (6)）。
    pub fn drop_stale_staged(&self) {
        if self.stored().is_some() && self.staged().is_none() {
            let _ = self.clear_staged();
        }
    }

    /// 置いた物を読み直し、SHA-256 を記録と照らし直す（入れる前。置いた後に変わった物は入れない。決め137 (2)）。
    pub fn read_staged(&self, s: &Staged) -> Result<Vec<u8>, Event> {
        let bytes = std::fs::read(&s.path).map_err(|_| upd(3))?;
        if core_common::hash::hex(&core_common::hash::sha256(&bytes)) != s.sha256 {
            return Err(upd(3));
        }
        Ok(bytes)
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
        // 読むだけの場所では入れ替えに渡さない（決め144 (c)）
        if self.app.install_read_only {
            return Ok(None);
        }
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
        // 読むだけの場所では入れ替えない。印は消さず、書ける場所から起動し直した時に入れ替える（決め144 (c)）
        if self.app.install_read_only {
            return false;
        }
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
        if let Some(s) = self.stored() {
            let _ = std::fs::remove_file(&s.path);
        }
        self.app
            .settings
            .set(keys::UPDATE_STAGED, serde_json::Value::Null)
    }

    /// 持ち出しキットから手で適用する（第9章 4.5）：500MB まで、キットの TUF、OS のコード署名、更新の電子署名。
    pub fn import_update_file(&self, path: &Path) -> Result<Staged, Event> {
        // 読むだけの場所では入れ替えられないので断る（台帳 UPD-011。決め144 (c)）
        if self.app.install_read_only {
            return Err(upd(11));
        }
        let meta = std::fs::metadata(path).map_err(|_| upd(4))?;
        if meta.len() > IMPORT_MAX {
            return Err(upd(4));
        }
        let kit_root = Self::kit_root_of(path).ok_or_else(|| upd(4))?;
        // 配布物を確かめた組（dist/tuf/）。無いキット（前の形）は包みの組（第9章 5。決め139）
        let tuf_dir = if kit_root.join("dist").join("tuf").is_dir() {
            kit_root.join("dist").join("tuf")
        } else {
            kit_root.join("reference").join("tuf")
        };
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

/// 入れ替えの案内を渡す口（段1設計 決め137 (2)）。`url` を tauri-plugin-updater の `endpoints` に渡す。
pub struct InstallManifest {
    pub url: Url,
}

/// 入れ替えの案内（tauri-plugin-updater 2.13.3 の `Dynamic` の形：版・URL・電子署名）を 127.0.0.1 の使い捨ての口で1度だけ
/// 渡す。plugin の `Update` は案内の取得の答えからしか作れず、入れるのは殻が `read_staged` で読み直した置いた物のバイト
/// （案内の URL と電子署名は入れ替えに使われない）。1つの接続に答えたら閉じ、30秒で誰も来なければ閉じる。
pub fn serve_install_manifest(s: &Staged) -> std::io::Result<InstallManifest> {
    use std::io::{Read, Write};
    use std::time::{Duration, Instant};
    let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
    let port = listener.local_addr()?.port();
    let url = Url::parse(&format!("http://127.0.0.1:{port}/latest.json"))
        .map_err(std::io::Error::other)?;
    let body = serde_json::json!({
        "version": s.version,
        "url": format!("http://127.0.0.1:{port}/unused"),
        "signature": s.signature,
    })
    .to_string();
    listener.set_nonblocking(true)?;
    std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(30);
        while Instant::now() < deadline {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    // 受けた口は OS によって待たない形を受け継ぐ（Windows・macOS）ので戻す
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    let mut head = Vec::new();
                    let mut chunk = [0u8; 1024];
                    while !head.windows(4).any(|w| w == b"\r\n\r\n") && head.len() < 8192 {
                        match stream.read(&mut chunk) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => head.extend_from_slice(&chunk[..n]),
                        }
                    }
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.flush();
                    return;
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(20))
                }
                Err(_) => return,
            }
        }
    });
    Ok(InstallManifest { url })
}
