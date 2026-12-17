// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-220・B-226・B-228：取得（第1章 7.5、第8章 3.4 の5つの元と検証）。

use std::collections::BTreeSet;
use std::sync::Arc;

use core_common::error::Event;
use core_net::headers::Headers;
use core_net::http::Http;
use core_net::limits::Target;
use core_net::sources::{CheckKind, Sources};
use core_store::archive::{zip_read, zip_write, Entry, ZipLimits};
use core_store::schema::Schema;
use url::Url;

use crate::bundle::{Index, FILE_MAX, INDEX_MAX, SCHEMA_INDEX, TOTAL_MAX};
use crate::consent::Consent;
use crate::r#ref;
use crate::store::{Store, TufSeen, VerifiedBundle};
use crate::tuf::{BundleVerifier, Loaded, TufSet};
use crate::update::Verified;

#[derive(Debug)]
pub enum Outcome {
    Updated(u32),
    UpToDate,
    /// どの元にも届かなかった（最後の確かめの日時）。
    Stale(Option<String>),
    Rejected(Event),
    NotConsented,
}

/// 同期・相手・Cloud の同期フォルダー・ファイルから届く包み（実装は core-sync・app-client）。
pub trait BundleSource: Send + Sync {
    /// (版, `export_bundle` の形のバイト列)。
    fn latest(&self) -> Option<(u32, Vec<u8>)>;
}

/// 取りに行く時の上限の回数（root の版の連なり等）。
const WANT_ROUNDS: usize = 20;
const ZIP_LIMITS: ZipLimits = ZipLimits {
    max_entries: 4096,
    max_total_bytes: TOTAL_MAX * 2,
};

pub struct Fetcher {
    http: Arc<Http>,
    sources: Arc<Sources>,
    store: Arc<Store>,
    consent: Arc<Consent>,
    schema: Arc<Schema>,
    verifier: Box<dyn BundleVerifier>,
    /// 埋め込みの初版の root。
    trusted_root: Vec<u8>,
    extra: Vec<Box<dyn BundleSource>>,
    headers: Headers,
    /// 網から検証した版の記録の読み・比べ・書きを1つずつにする（参照情報の取得と更新の確かめは裏で並び得る。決め26）。
    seen: std::sync::Mutex<()>,
}

/// `root.json` の `signed.version`。
fn root_version(root: &[u8]) -> Option<u64> {
    serde_json::from_slice::<serde_json::Value>(root)
        .ok()?
        .get("signed")?
        .get("version")?
        .as_u64()
}

/// 戻しの比べに使う、今の確かめの値（段1設計 決め28）。
pub(crate) struct SeenNow {
    pub timestamp_version: u64,
    pub snapshot_version: u64,
    pub root_version: u64,
    pub timestamp_keyids: Vec<String>,
    pub snapshot_keyids: Vec<String>,
    pub release_minimum: Option<String>,
    pub checked_at: String,
}

/// 決め26 の比べと次の記録：前に網で検証した timestamp・snapshot の版より小さければ REF-003、でなければ大きい方を
/// 残す。root の版が前の記録より進み、timestamp・snapshot の役割の鍵のどちらかが替わった時は、前の版を捨ててから
/// 比べる（TUF の仕様 5.3.11。決め28）。root が進まない時は鍵が違っても捨てない（入れ替えの前の組の出し直し）。
pub(crate) fn next_seen(prev: Option<&TufSeen>, now: &SeenNow) -> Result<TufSeen, Event> {
    let rotated = prev.is_some_and(|p| {
        p.root_version.is_some_and(|rv| now.root_version > rv)
            && (p
                .timestamp_keyids
                .as_ref()
                .is_some_and(|k| *k != now.timestamp_keyids)
                || p.snapshot_keyids
                    .as_ref()
                    .is_some_and(|k| *k != now.snapshot_keyids))
    });
    if rotated {
        tracing::warn!(
            root_version = now.root_version,
            "tuf online keys rotated; version record reset"
        );
    }
    let base = if rotated { None } else { prev };
    if let Some(p) = base {
        if now.timestamp_version < p.timestamp_version || now.snapshot_version < p.snapshot_version
        {
            tracing::warn!(
                timestamp = now.timestamp_version,
                snapshot = now.snapshot_version,
                seen_timestamp = p.timestamp_version,
                seen_snapshot = p.snapshot_version,
                "tuf rollback refused"
            );
            return Err(r#ref(3));
        }
    }
    // 網の root が記録より古い（新しい root を出さない取得先）時は、記録の root の版と鍵の番号を戻さない
    let keep = base.filter(|p| p.root_version.is_some_and(|rv| rv > now.root_version));
    Ok(TufSeen {
        schema: None,
        timestamp_version: now
            .timestamp_version
            .max(base.map_or(0, |p| p.timestamp_version)),
        snapshot_version: now
            .snapshot_version
            .max(base.map_or(0, |p| p.snapshot_version)),
        release_minimum: now.release_minimum.clone(),
        checked_at: now.checked_at.clone(),
        root_version: Some(
            keep.and_then(|p| p.root_version)
                .unwrap_or(now.root_version),
        ),
        timestamp_keyids: Some(
            keep.and_then(|p| p.timestamp_keyids.clone())
                .unwrap_or_else(|| now.timestamp_keyids.clone()),
        ),
        snapshot_keyids: Some(
            keep.and_then(|p| p.snapshot_keyids.clone())
                .unwrap_or_else(|| now.snapshot_keyids.clone()),
        ),
    })
}

#[derive(Clone, Debug, serde::Deserialize)]
struct LatestRemote {
    version: u32,
    #[allow(dead_code)]
    index_sha256: String,
}

impl Fetcher {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        http: Arc<Http>,
        sources: Arc<Sources>,
        store: Arc<Store>,
        consent: Arc<Consent>,
        schema: Arc<Schema>,
        verifier: Box<dyn BundleVerifier>,
        trusted_root: Vec<u8>,
        app_version: &str,
    ) -> Fetcher {
        Fetcher {
            http,
            sources,
            store,
            consent,
            schema,
            verifier,
            trusted_root,
            extra: Vec::new(),
            headers: Headers::for_app(app_version),
            seen: std::sync::Mutex::new(()),
        }
    }

    /// 網から取って検証した組を受ける前の戻しの確かめと記録（第9章 4.2・4.3。段1設計 決め26・28）：比べは
    /// `next_seen`。通れば記録を書き、組の root の連なり（確かめの起点 `from_root` より新しく、検証した root の版
    /// 以下）を手元に書く（TUF の仕様 5.3.8）。書けない時は警告だけで、確かめの結果は変えない。
    fn accept_network(&self, loaded: &Loaded, set: &TufSet, from_root: u64) -> Result<(), Event> {
        let _g = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        let (timestamp_keyids, snapshot_keyids) = loaded.online_keyids();
        let now = SeenNow {
            timestamp_version: loaded.timestamp_version(),
            snapshot_version: loaded.snapshot_version(),
            root_version: loaded.root_version,
            timestamp_keyids,
            snapshot_keyids,
            release_minimum: loaded.release_minimum_version().map(|v| v.to_string()),
            checked_at: Self::now_stamp(),
        };
        let next = next_seen(self.store.tuf_seen().as_ref(), &now)?;
        if let Err(e) = self.store.set_tuf_seen(&next) {
            tracing::warn!(error_number = %e.number_text(), "cannot write tuf-seen.json");
        }
        match self
            .store
            .persist_roots(set, from_root, loaded.root_version)
        {
            Ok(0) => {}
            Ok(n) => tracing::info!(
                written = n,
                root_version = loaded.root_version,
                "tuf root chain persisted"
            ),
            Err(e) => {
                tracing::warn!(error_number = %e.number_text(), "cannot persist the tuf root chain");
            }
        }
        Ok(())
    }
    pub fn add_source(&mut self, s: Box<dyn BundleSource>) {
        self.extra.push(s);
    }
    pub fn store(&self) -> &Store {
        &self.store
    }

    /// 手元で最も新しい root（版の連なりの先）。無ければ埋め込みの初版。
    fn trusted_root(&self) -> Vec<u8> {
        self.store
            .newest_root()
            .unwrap_or_else(|| self.trusted_root.clone())
    }

    fn get(&self, base: &Url, path: &str, target: Target) -> Result<Vec<u8>, Event> {
        let url = base.join(path).map_err(|_| r#ref(1))?;
        let r = self.http.fetch(target, &url, &self.headers)?;
        Ok(r.body)
    }

    /// tough が求める物を取りながら `tuf/` を集める（段1設計 3）。
    fn fetch_tuf(&self, base: &Url) -> Result<TufSet, Event> {
        let root = self.trusted_root();
        let mut set = self.store.tuf_set();
        // 手元の timestamp・snapshot・targets は古いので捨て、root の連なりだけ残す
        set.retain(|k, _| k.ends_with(".root.json"));
        // 信頼の起点の root も版の名前で残す（tough は N+1 からしか求めない）
        if let Some(v) = root_version(&root) {
            set.entry(format!("{v}.root.json"))
                .or_insert_with(|| root.clone());
        }
        let mut absent: BTreeSet<String> = BTreeSet::new();
        let b = self.get(base, "tuf/timestamp.json", Target::Manifest)?;
        set.insert("timestamp.json".to_string(), b);
        for _ in 0..WANT_ROUNDS {
            let wanted = self.verifier.wanted(&root, &set, &absent);
            if wanted.is_empty() {
                break;
            }
            let mut progressed = false;
            for name in wanted {
                match self.get(base, &format!("tuf/{name}"), Target::Manifest) {
                    Ok(b) => {
                        set.insert(name, b);
                        progressed = true;
                    }
                    Err(e) if e.number == 6 => {
                        absent.insert(name);
                        progressed = true;
                    }
                    Err(e) => return Err(e),
                }
            }
            if !progressed {
                break;
            }
        }
        Ok(set)
    }

    /// 受けた時の UTC の RFC 3339（第1章 10.7「記録には UTC の RFC 3339」。画面が地方時の日に直す。段1設計 決め23）。
    fn now_stamp() -> String {
        core_common::clock::now()
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap()
    }

    /// 第1章 7.5。
    pub fn refresh(&self) -> Outcome {
        if !self.consent.is_consented(&self.store) {
            return Outcome::NotConsented;
        }
        let current = self.store.current_version();
        let mut best: Option<(u32, Url)> = None;
        let mut reached = false;
        for s in self.sources.ordered() {
            match self.get(&s.base, "reference/latest.json", Target::Manifest) {
                Ok(b) if b.len() as u64 <= INDEX_MAX => {
                    match serde_json::from_slice::<LatestRemote>(&b) {
                        Ok(l) => {
                            reached = true;
                            if best.as_ref().is_none_or(|(v, _)| l.version > *v) {
                                best = Some((l.version, s.base.clone()));
                            }
                        }
                        Err(_) => {
                            let _ = self.sources.report_bad_content(&s.base);
                        }
                    }
                }
                Ok(_) => {
                    let _ = self.sources.report_bad_content(&s.base);
                }
                Err(_) => {
                    let _ = self.sources.report_failure(&s.base);
                }
            }
        }
        let mut extra_best: Option<(u32, Vec<u8>)> = None;
        for src in &self.extra {
            if let Some((v, bytes)) = src.latest() {
                if extra_best.as_ref().is_none_or(|(b, _)| v > *b) {
                    extra_best = Some((v, bytes));
                }
            }
        }
        if best.is_none() && extra_best.is_none() {
            tracing::warn!(error_number = "REF-001", "no reference source reachable");
            return Outcome::Stale(
                self.sources
                    .last_checked(CheckKind::Ref)
                    .map(|t| t.to_string()),
            );
        }
        let net_v = best.as_ref().map(|(v, _)| *v).unwrap_or(0);
        let extra_v = extra_best.as_ref().map(|(v, _)| *v).unwrap_or(0);
        if net_v.max(extra_v) <= current {
            if reached {
                let _ = self.store.set_stale_check(None);
                let _ = self
                    .sources
                    .mark_checked(&best.as_ref().unwrap().1, CheckKind::Ref);
            }
            return Outcome::UpToDate;
        }
        if net_v >= extra_v {
            let (v, base) = best.unwrap();
            match self.fetch_network(&base, v) {
                Ok(b) => match self.store.install(&b, None) {
                    Ok(()) => {
                        let _ = self.sources.mark_checked(&base, CheckKind::Ref);
                        Outcome::Updated(v)
                    }
                    Err(e) => Outcome::Rejected(e),
                },
                Err(e) => {
                    let _ = self.sources.report_bad_content(&base);
                    Outcome::Rejected(e)
                }
            }
        } else {
            self.import_bundle(&extra_best.unwrap().1)
        }
    }

    fn check_index(&self, loaded: &Loaded, v: u32, index_bytes: &[u8]) -> Result<Index, Event> {
        if index_bytes.len() as u64 > INDEX_MAX {
            return Err(r#ref(2));
        }
        let expected = loaded
            .target_sha256(&format!("reference/{v}/index.json"))
            .ok_or_else(|| r#ref(3))?;
        if expected != crate::sha256_hex(index_bytes) {
            return Err(r#ref(5));
        }
        let value: serde_json::Value =
            serde_json::from_slice(index_bytes).map_err(|_| r#ref(10))?;
        self.schema
            .validate(SCHEMA_INDEX, &value)
            .map_err(|_| r#ref(10))?;
        let index: Index = serde_json::from_value(value).map_err(|_| r#ref(10))?;
        if index.version != v || index.schema != SCHEMA_INDEX {
            return Err(r#ref(10));
        }
        if index
            .files
            .iter()
            .any(|f| f.size_raw > FILE_MAX || f.size_raw > f.budget)
            || index.total_raw() > TOTAL_MAX
        {
            return Err(r#ref(2));
        }
        Ok(index)
    }

    /// 圧縮の原本を TUF の target と照らして展開する。
    fn check_file(
        &self,
        loaded: &Loaded,
        v: u32,
        entry: &crate::bundle::FileEntry,
        zst: &[u8],
    ) -> Result<Vec<u8>, Event> {
        let name = format!("reference/{v}/{}.zst", entry.path);
        let t = loaded.target(&name).ok_or_else(|| r#ref(5))?;
        if t.length != zst.len() as u64
            || core_common::hash::hex(t.hashes.sha256.as_ref()) != crate::sha256_hex(zst)
        {
            return Err(r#ref(5));
        }
        let raw =
            zstd::bulk::decompress(zst, (entry.size_raw as usize).max(1)).map_err(|_| r#ref(10))?;
        if raw.len() as u64 != entry.size_raw {
            return Err(r#ref(2));
        }
        Ok(raw)
    }

    fn fetch_network(&self, base: &Url, v: u32) -> Result<VerifiedBundle, Event> {
        let set = self.fetch_tuf(base)?;
        let anchor = self.trusted_root();
        let loaded = self.verifier.verify(&anchor, &set, true)?;
        self.accept_network(&loaded, &set, root_version(&anchor).unwrap_or(0))?;
        if v <= self.store.current_version() {
            return Err(r#ref(4));
        }
        let index_bytes = self.get(base, &format!("reference/{v}/index.json"), Target::Manifest)?;
        let index = self.check_index(&loaded, v, &index_bytes)?;
        let current = self.store.current();
        let mut files = Vec::new();
        for entry in &index.files {
            // 手元に同じ原本があれば写す（差分のファイルだけ取る）
            let local = current.as_ref().and_then(|c| {
                let p = c.dir.join(format!("{}.zst", entry.path));
                std::fs::read(p).ok()
            });
            let want = loaded.target_sha256(&format!("reference/{v}/{}.zst", entry.path));
            let zst = match local {
                Some(b) if Some(crate::sha256_hex(&b)) == want => b,
                _ => self.get(
                    base,
                    &format!("reference/{v}/{}.zst", entry.path),
                    Target::Reference,
                )?,
            };
            let raw = self.check_file(&loaded, v, entry, &zst)?;
            files.push((entry.path.clone(), zst, raw));
        }
        Ok(VerifiedBundle {
            version: v,
            index_bytes,
            index,
            files,
            tuf: set,
            verdict: loaded.verdict(v),
        })
    }

    /// 同期・ファイルから届いた包み（ZIP。段1設計 5）。timestamp の切れは受け入れて印を付ける。
    pub fn import_bundle(&self, bytes: &[u8]) -> Outcome {
        match self.import_inner(bytes) {
            Ok(v) => Outcome::Updated(v),
            Err(e) => Outcome::Rejected(e),
        }
    }

    fn import_inner(&self, bytes: &[u8]) -> Result<u32, Event> {
        let tmp = std::env::temp_dir().join(format!(
            "c2pa4cosplayer-ref-import-{}-{}.zip",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(&tmp, bytes).map_err(|_| r#ref(11))?;
        let entries = zip_read(&tmp, ZIP_LIMITS);
        let _ = std::fs::remove_file(&tmp);
        let entries = entries.map_err(|_| r#ref(11))?;
        let mut set = self.store.tuf_set();
        set.retain(|k, _| k.ends_with(".root.json"));
        let root = self.trusted_root();
        if let Some(v) = root_version(&root) {
            set.entry(format!("{v}.root.json"))
                .or_insert_with(|| root.clone());
        }
        let mut index_bytes: Option<(u32, Vec<u8>)> = None;
        let mut zsts: Vec<(u32, String, Vec<u8>)> = Vec::new();
        for e in entries {
            if let Some(name) = e.path.strip_prefix("tuf/") {
                set.insert(name.to_string(), e.bytes);
            } else if let Some(rest) = e.path.strip_prefix("reference/") {
                let (v, path) = rest.split_once('/').ok_or_else(|| r#ref(11))?;
                let v: u32 = v.parse().map_err(|_| r#ref(11))?;
                if path == "index.json" {
                    index_bytes = Some((v, e.bytes));
                } else if let Some(p) = path.strip_suffix(".zst") {
                    zsts.push((v, p.to_string(), e.bytes));
                }
            }
        }
        let (v, index_bytes) = index_bytes.ok_or_else(|| r#ref(11))?;
        if v <= self.store.current_version() {
            return Err(r#ref(4));
        }
        let loaded = self.verifier.verify(&self.trusted_root(), &set, false)?;
        let index = self.check_index(&loaded, v, &index_bytes)?;
        let mut files = Vec::new();
        for entry in &index.files {
            let zst = zsts
                .iter()
                .find(|(zv, p, _)| *zv == v && p == &entry.path)
                .map(|(_, _, b)| b.clone())
                .ok_or_else(|| r#ref(5))?;
            let raw = self.check_file(&loaded, v, entry, &zst)?;
            files.push((entry.path.clone(), zst, raw));
        }
        let stale = loaded.timestamp_expired.then(Self::now_stamp);
        let b = VerifiedBundle {
            version: v,
            index_bytes,
            index,
            files,
            tuf: set,
            verdict: loaded.verdict(v),
        };
        self.store.install(&b, stale)?;
        Ok(v)
    }

    /// 手元の最新を同期・ファイル・持ち出しキットに渡す形（ZIP）。
    pub fn export_bundle(&self) -> Result<Vec<u8>, Event> {
        let b = self.store.current().ok_or_else(|| r#ref(11))?;
        let v = b.version();
        let mut entries = Vec::new();
        for (name, bytes) in self.store.tuf_set() {
            entries.push(Entry {
                path: format!("tuf/{name}"),
                bytes,
            });
        }
        entries.push(Entry {
            path: format!("reference/{v}/index.json"),
            bytes: std::fs::read(b.dir.join("index.json")).map_err(|_| r#ref(11))?,
        });
        for f in &b.index.files {
            let zst =
                std::fs::read(b.dir.join(format!("{}.zst", f.path))).map_err(|_| r#ref(11))?;
            entries.push(Entry {
                path: format!("reference/{v}/{}.zst", f.path),
                bytes: zst,
            });
        }
        let tmp = std::env::temp_dir().join(format!(
            "c2pa4cosplayer-ref-export-{}-{}.zip",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let p = zip_write(&tmp, &entries, ZIP_LIMITS).map_err(|_| r#ref(11))?;
        let out = std::fs::read(&p).map_err(|_| r#ref(11));
        let _ = std::fs::remove_file(&p);
        out
    }

    /// B-222：更新の案内を確かめる。同意に依らず TUF のメタデータを取る（段1設計 6）。
    pub fn verify_update_manifest(&self, bytes: &[u8], platform: &str) -> Result<Verified, Event> {
        self.verify_update_manifest_with_set(bytes, platform)
            .map(|(v, _)| v)
    }

    /// 案内の検証の答えと、確かめに使った取得先の組（root の連なりを含む。持ち出しキットの `dist/tuf/`。第9章 5。
    /// 段1設計 決め27）。
    pub fn verify_update_manifest_with_set(
        &self,
        bytes: &[u8],
        platform: &str,
    ) -> Result<(Verified, TufSet), Event> {
        let mut last_err = r#ref(1);
        for s in self.sources.ordered() {
            match self.fetch_tuf(&s.base) {
                Ok(set) => {
                    let anchor = self.trusted_root();
                    let from = root_version(&anchor).unwrap_or(0);
                    let checked = self
                        .verifier
                        .verify(&anchor, &set, true)
                        // 戻しの確かめと記録（決め26・28）。戻しはその取得先の中身の誤り
                        .and_then(|loaded| {
                            self.accept_network(&loaded, &set, from).map(|()| loaded)
                        });
                    match checked {
                        Ok(loaded) => {
                            let _ = self.sources.mark_checked(&s.base, CheckKind::Update);
                            return crate::update::verify_manifest(
                                &self.schema,
                                &loaded,
                                bytes,
                                platform,
                            )
                            .map(|v| (v, set));
                        }
                        Err(e) => {
                            let _ = self.sources.report_bad_content(&s.base);
                            last_err = e;
                        }
                    }
                }
                Err(e) => {
                    let _ = self.sources.report_failure(&s.base);
                    last_err = e;
                }
            }
        }
        Err(last_err)
    }

    /// 更新の案内の経路で届く最低限の版：手元の組と、網から検証した記録（決め26）のうち snapshot の版の新しい方の値（第9章 4.2。同意しない利用者は
    /// 手元の組が同梱の物のままなので、記録の値で届く）。
    pub fn release_minimum_version(&self) -> Option<semver::Version> {
        let set = self.store.tuf_set();
        let local = self
            .verifier
            .verify(&self.trusted_root(), &set, false)
            .ok()
            .map(|l| (l.snapshot_version(), l.release_minimum_version()));
        let seen = self.store.tuf_seen().map(|s| {
            (
                s.snapshot_version,
                s.release_minimum
                    .as_deref()
                    .and_then(|m| semver::Version::parse(m).ok()),
            )
        });
        match (local, seen) {
            (Some(l), Some(s)) => {
                if s.0 > l.0 {
                    s.1
                } else {
                    l.1
                }
            }
            (Some(l), None) => l.1,
            (None, Some(s)) => s.1,
            (None, None) => None,
        }
    }
}
