// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-221・B-224・B-225・B-227：手元の包みの置き場（段1設計 2）。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_common::error::Event;
use core_store::schema::Schema;
use serde::{Deserialize, Serialize};

use crate::bundle::{schema_id_of, Correction, Index, RefBundle, SCHEMA_INDEX};
use crate::tuf::{TufSet, Verdict};
use crate::{r#ref, sto};

/// 手元の記録の形の名（第1章 8.3。段1設計 決め14）。公開の `latest.json`（取得の案内）は持たない。
pub(crate) const SCHEMA_LATEST: &str = "nrsd.ref_latest/1";
pub(crate) const SCHEMA_TUF_SEEN: &str = "nrsd.tuf_seen/1";

/// `reference/tuf-seen.json`：網から検証した TUF の timestamp・snapshot の版と、委任 `release` の最低限の版
/// （戻しの確かめと、同意しない利用者にも届く最低限の版。第9章 4.2・4.3。段1設計 決め26）。
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct TufSeen {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    pub timestamp_version: u64,
    pub snapshot_version: u64,
    #[serde(default)]
    pub release_minimum: Option<String>,
    pub checked_at: String,
    /// 記録した時の root の版と、timestamp・snapshot の役割の鍵の番号（小文字の16進、並べ替え済み）。root が進んで
    /// 鍵が替わった時に版の記録を捨てるため（TUF の仕様 5.3.11。段1設計 決め28）。前の記録には無い。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_version: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timestamp_keyids: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_keyids: Option<Vec<String>>,
}

/// `reference/latest.json`（手元は記録 `nrsd.ref_latest/1`。公開の物は同じ形で `schema` が無い）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Latest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    pub version: u32,
    pub index_sha256: String,
    /// 同期・ファイルから受けた時の確かめの日付（第8章 3.4）。網から取れたら消える。
    #[serde(default)]
    pub stale_check: Option<String>,
    /// 委任 `reference` の期限（120日。切れは G-21 の知らせ）。
    #[serde(default)]
    pub reference_expiry: Option<String>,
}

/// 検証に通った包み（取り込む前の形）。
pub struct VerifiedBundle {
    pub version: u32,
    pub index_bytes: Vec<u8>,
    pub index: Index,
    /// (path, 圧縮の原本, 展開した物)
    pub files: Vec<(String, Vec<u8>, Vec<u8>)>,
    pub tuf: TufSet,
    pub verdict: Verdict,
}

pub struct Store {
    root: PathBuf,
    tuf_dir: PathBuf,
    bundled: Option<PathBuf>,
    schema: Arc<Schema>,
}

impl Store {
    /// `bundled` は同梱の包み（P-8。`reference/<版>/` と `tuf/` を持つ場所）。
    pub fn open(data_dir: &Path, bundled: Option<&Path>, schema: Arc<Schema>) -> Store {
        Store {
            root: data_dir.join("reference"),
            tuf_dir: data_dir.join("tuf"),
            bundled: bundled.map(Path::to_path_buf),
            schema,
        }
    }
    pub fn tuf_dir(&self) -> &Path {
        &self.tuf_dir
    }

    /// 手元の `latest.json`（core-store の読み口 B-024）。`schema` の欄の無い今の形も最新の版として読む。
    fn latest(&self) -> Option<Latest> {
        match self
            .schema
            .read_record(&self.root.join("latest.json"), "nrsd.ref_latest")
        {
            Ok(Some(r)) => serde_json::from_value(r.value).ok(),
            Ok(None) => None,
            Err(e) => {
                tracing::warn!(error = ?e, "cannot read the local latest.json");
                None
            }
        }
    }
    /// 書き口 B-024（読み取り専用は STO-013、書けなければ STO-006）。
    fn write_latest(&self, l: &Latest) -> Result<(), Event> {
        let l = Latest {
            schema: Some(SCHEMA_LATEST.to_string()),
            ..l.clone()
        };
        let v = serde_json::to_value(&l).map_err(|_| r#ref(10))?;
        self.schema
            .write_record(&self.root.join("latest.json"), SCHEMA_LATEST, &v)
    }

    /// 網から検証した TUF の版の記録（無い・読めない時は None。段1設計 決め26）。
    pub fn tuf_seen(&self) -> Option<TufSeen> {
        match self
            .schema
            .read_record(&self.root.join("tuf-seen.json"), "nrsd.tuf_seen")
        {
            Ok(Some(r)) => serde_json::from_value(r.value).ok(),
            Ok(None) => None,
            Err(e) => {
                tracing::warn!(error = ?e, "cannot read tuf-seen.json");
                None
            }
        }
    }
    /// 書き口 B-024（読み取り専用は STO-013）。
    pub(crate) fn set_tuf_seen(&self, s: &TufSeen) -> Result<(), Event> {
        let s = TufSeen {
            schema: Some(SCHEMA_TUF_SEEN.to_string()),
            ..s.clone()
        };
        let v = serde_json::to_value(&s).map_err(|_| r#ref(10))?;
        self.schema
            .write_record(&self.root.join("tuf-seen.json"), SCHEMA_TUF_SEEN, &v)
    }

    fn bundled_latest(&self) -> Option<(u32, PathBuf)> {
        let b = self.bundled.as_ref()?;
        let rd = std::fs::read_dir(b.join("reference")).ok()?;
        rd.flatten()
            .filter_map(|e| {
                e.file_name()
                    .to_str()?
                    .parse::<u32>()
                    .ok()
                    .map(|v| (v, e.path()))
            })
            .max_by_key(|(v, _)| *v)
    }

    /// 同梱の包みの版（P-8。無ければ0）。
    pub fn bundled_version(&self) -> u32 {
        self.bundled_latest().map(|(v, _)| v).unwrap_or(0)
    }

    /// 手元の最新（取得した物。無ければ同梱）。
    pub fn current(&self) -> Option<RefBundle> {
        if let Some(l) = self.latest() {
            if let Ok(b) = RefBundle::open(&self.root.join(l.version.to_string())) {
                return Some(b);
            }
        }
        self.bundled_latest()
            .and_then(|(_, dir)| RefBundle::open(&dir).ok())
    }
    pub fn current_version(&self) -> u32 {
        self.current().map(|b| b.version()).unwrap_or(0)
    }
    /// 同期・ファイルから受けた包みの確かめの日付（第8章 3.4「確かめの日付が古い」の印。網から取れたら消える。G-23 が示す。段1設計 決め22）。
    pub fn stale_check(&self) -> Option<String> {
        self.latest().and_then(|l| l.stale_check)
    }
    pub fn reference_expiry(&self) -> Option<String> {
        self.latest().and_then(|l| l.reference_expiry)
    }
    /// 委任 `reference` の期限を過ぎたか（第8章 3.4 の表の5。REF-006 の印）。
    pub fn reference_expired(&self) -> bool {
        self.reference_expiry()
            .and_then(|s| s.parse::<jiff::Timestamp>().ok())
            .is_some_and(|t| t < jiff::Timestamp::now())
    }
    pub(crate) fn set_stale_check(&self, date: Option<String>) -> Result<(), Event> {
        if let Some(mut l) = self.latest() {
            l.stale_check = date;
            self.write_latest(&l)?;
        }
        Ok(())
    }

    /// 作品が固定した版（第5章 4）。取得した物、次に同梱。
    pub fn pinned(&self, version: u32) -> Option<RefBundle> {
        RefBundle::open(&self.root.join(version.to_string()))
            .ok()
            .or_else(|| {
                let b = self.bundled.as_ref()?;
                RefBundle::open(&b.join("reference").join(version.to_string())).ok()
            })
    }
    pub fn versions(&self) -> Vec<u32> {
        let mut v: Vec<u32> = std::fs::read_dir(&self.root)
            .map(|rd| {
                rd.flatten()
                    .filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok())
                    .collect()
            })
            .unwrap_or_default();
        v.sort_unstable();
        v
    }

    /// 今の包みの訂正の行の全部（第8章 3.4。前の版の行も受け継がれている）。どの行がどの作品に効くかは core-rights の
    /// `errata_applies`（第5章 2.4。段1設計 決め20）。
    pub fn corrections(&self) -> Vec<Correction> {
        self.current()
            .map(|b| b.index.corrections)
            .unwrap_or_default()
    }

    /// 参照情報の `minimum-version.json` と更新の案内（委任 `release` の custom）の大きい方（第9章 4.2）。
    pub fn minimum_version(&self, release_min: Option<semver::Version>) -> Option<semver::Version> {
        let from_ref = self
            .current()
            .and_then(|b| b.minimum_version())
            .and_then(|m| semver::Version::parse(&m.app).ok());
        match (from_ref, release_min) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        }
    }

    /// 各 JSON を schema に通す（第8章 3.4。読み書きのたびに検証）。
    pub(crate) fn validate_files(
        &self,
        index: &Index,
        files: &[(String, Vec<u8>, Vec<u8>)],
    ) -> Result<(), Event> {
        let v: serde_json::Value =
            serde_json::from_slice(&serde_json::to_vec(index).map_err(|_| r#ref(10))?)
                .map_err(|_| r#ref(10))?;
        self.schema
            .validate(SCHEMA_INDEX, &v)
            .map_err(|_| r#ref(10))?;
        for (path, _, raw) in files {
            if let Some(id) = schema_id_of(path) {
                let v: serde_json::Value = serde_json::from_slice(raw).map_err(|_| r#ref(10))?;
                if self.schema.validate(&id, &v).is_err() {
                    tracing::warn!(path, schema = id, "reference file does not match schema");
                    return Err(r#ref(10));
                }
            } else if path.ends_with(".md") && std::str::from_utf8(raw).is_err() {
                return Err(r#ref(10));
            }
        }
        Ok(())
    }

    /// 取り込み（段1設計 決め15）：読み取り専用なら STO-013（第9章 4.4）。版のフォルダーに各ファイルを1つずつ
    /// 書き切って置き（第1章 10.2。core-common の B-017）、TUF の写しも同じく置き、最後に `latest.json` を書く
    /// （切り替えの点。途中で落ちても指さない版は読まれず、次の取り込みの始めに消す）。
    /// `stale_check` は同期・ファイルからの時だけ。
    pub fn install(&self, b: &VerifiedBundle, stale_check: Option<String>) -> Result<(), Event> {
        if !self.schema.writable() {
            return Err(sto(13));
        }
        let current = self.current_version();
        if b.version <= current {
            return Err(r#ref(4));
        }
        self.validate_files(&b.index, &b.files)?;
        self.remove_unfinished(current);
        let dest = self.root.join(b.version.to_string());
        let _ = std::fs::remove_dir_all(&dest);
        let put = |p: &Path, bytes: &[u8]| -> Result<(), Event> {
            if let Some(parent) = p.parent() {
                std::fs::create_dir_all(parent).map_err(|_| sto(6))?;
            }
            core_common::atomic::replace_file(p, bytes).map_err(|_| sto(6))
        };
        put(&dest.join("index.json"), &b.index_bytes)?;
        for (path, zst, raw) in &b.files {
            put(&dest.join(path), raw)?;
            put(&dest.join(format!("{path}.zst")), zst)?;
        }
        for (name, bytes) in &b.tuf {
            put(&self.tuf_dir.join(name), bytes)?;
        }
        self.write_latest(&Latest {
            schema: None,
            version: b.version,
            index_sha256: crate::sha256_hex(&b.index_bytes),
            stale_check,
            reference_expiry: b.verdict.reference_expiry.clone(),
        })
    }

    /// 途中で落ちた取り込みの残り（手元の版より新しい版のフォルダーと、前の形の `<版>.tmp`）を消す。
    fn remove_unfinished(&self, current: u32) {
        let Ok(rd) = std::fs::read_dir(&self.root) else {
            return;
        };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let stale = match name.strip_suffix(".tmp") {
                Some(v) => v.parse::<u32>().is_ok(),
                None => name.parse::<u32>().is_ok_and(|v| v > current),
            };
            if stale && e.path().is_dir() {
                if let Err(err) = std::fs::remove_dir_all(e.path()) {
                    tracing::warn!(dir = %e.path().display(), error = %err, "cannot remove the leftovers of an interrupted import");
                }
            }
        }
    }

    /// 委任 `reference` の期限から `STALE_GRACE_DAYS`（30日）を過ぎたか（第8章 3.4 の表の5：G-17 の上端にも示す）。
    pub fn reference_overdue(&self) -> bool {
        self.reference_expiry()
            .and_then(|s| s.parse::<jiff::Timestamp>().ok())
            .and_then(|t| {
                t.checked_add(jiff::SignedDuration::from_hours(
                    crate::bundle::STALE_GRACE_DAYS * 24,
                ))
                .ok()
            })
            .is_some_and(|t| t < jiff::Timestamp::now())
    }

    /// 手元の TUF のメタデータ（同梱を含む）。
    pub fn tuf_set(&self) -> TufSet {
        let mut set = TufSet::new();
        for dir in [
            self.bundled.as_ref().map(|b| b.join("tuf")),
            Some(self.tuf_dir.clone()),
        ]
        .into_iter()
        .flatten()
        {
            if let Ok(rd) = std::fs::read_dir(&dir) {
                for e in rd.flatten() {
                    if let (Some(name), Ok(bytes)) = (
                        e.file_name().to_str().map(str::to_string),
                        std::fs::read(e.path()),
                    ) {
                        set.insert(name, bytes);
                    }
                }
            }
        }
        set
    }

    /// 網から検証した root の連なりのうち、版が `from` より新しく `upto` 以下の物を手元の `tuf/` に書く（TUF の仕様
    /// 5.3.8「Persist root metadata」。段1設計 決め28）。戻りは書いた数。読み取り専用の間は STO-013。
    pub(crate) fn persist_roots(&self, set: &TufSet, from: u64, upto: u64) -> Result<usize, Event> {
        if !self.schema.writable() {
            return Err(sto(13));
        }
        let mut n = 0;
        for v in from.saturating_add(1)..=upto {
            let name = format!("{v}.root.json");
            if let Some(bytes) = set.get(&name) {
                std::fs::create_dir_all(&self.tuf_dir).map_err(|_| sto(6))?;
                core_common::atomic::replace_file(&self.tuf_dir.join(&name), bytes)
                    .map_err(|_| sto(6))?;
                n += 1;
            }
        }
        Ok(n)
    }

    /// 手元で最も新しい root（版の番号が最大の `N.root.json`）。無ければ None。
    pub fn newest_root(&self) -> Option<Vec<u8>> {
        let set = self.tuf_set();
        set.iter()
            .filter_map(|(n, b)| {
                let v: u64 = n.strip_suffix(".root.json")?.parse().ok()?;
                Some((v, b))
            })
            .max_by_key(|(v, _)| *v)
            .map(|(_, b)| b.clone())
    }

    pub fn dir_of(&self, version: u32) -> PathBuf {
        self.root.join(version.to_string())
    }
}
