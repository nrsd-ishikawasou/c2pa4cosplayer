// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-022：連鎖（第1章 8.3、第8章 4）。1本の stream は1つの端末だけが書く。
//! 置き場：`<data>/<stream>.jsonl`（本文）、`<stream>.sig`（先端）、`<stream>/quarantine/`（隔離）、`<stream>/conflict/`（揃えで中身が違った行）。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use core_common::clock::{Clock, ClockStamp};
use core_common::error::{Category, Event};
use core_common::hash::{hex, sha256};
use core_common::ids::{DeviceId, NoticeCode};
use serde_json::Value;

use crate::jws::{self, CertDer, Jws, RecordSigner};
use crate::paths::Paths;
use crate::schema::Schema;
use crate::{Hash, Rfc3339};

pub(crate) const GENESIS_PREV: &str =
    "0000000000000000000000000000000000000000000000000000000000000000";

/// 保存したバイト列の SHA-256 の16進（前の行の `prev`、先端の記録）。
fn sha_hex(bytes: &[u8]) -> String {
    hex(&sha256(bytes))
}

/// 連鎖の1行（第1章 8.3 の行の形）。
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Row {
    /// 前の行の保存したバイト列の SHA-256。最初の行は64個の `0`。
    pub prev: String,
    pub seq: u64,
    pub device: DeviceId,
    pub clock: ClockStamp,
    pub body: Value,
    pub sig: Jws,
}

impl Row {
    /// 署名の本文：`sig` を除いた JSON の JCS。
    pub fn payload(&self) -> Vec<u8> {
        let mut v = serde_json::to_value(self).expect("row");
        v.as_object_mut().map(|m| m.remove("sig"));
        crate::jcs::canonicalize(&v).unwrap_or_else(|_| crate::jcs::canonicalize_ref(&v))
    }
    /// 保存したバイト列（1行。改行を含まない）。
    pub fn stored_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("row")
    }
}

/// 先端の記録 `<stream>.sig`。
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Head {
    pub seq: u64,
    pub last_bytes_sha256: String,
    pub sig: Jws,
}

impl Head {
    fn payload(seq: u64, sha: &str) -> Vec<u8> {
        let v = serde_json::json!({"seq": seq, "last_bytes_sha256": sha});
        crate::jcs::canonicalize(&v).unwrap_or_else(|_| crate::jcs::canonicalize_ref(&v))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChainRead {
    pub rows: Vec<Row>,
    /// 「連鎖が切れた」印（prev が合わない、署名か本文の形が不正で外した最初の行の seq）。以後の行も読める。
    pub broken_after: Option<u64>,
    /// 自分より新しい版の本文の行がある（確かめずに残した。その stream には足さない。段1設計 26）。
    pub newer: bool,
    /// 署名は通るが、署名者の個人のルートが今か過去の自分のルートでない行の seq（使わない。STO-017。段1設計 決め54）。
    pub untrusted: Vec<u64>,
}

/// 複数の stream を第1章 8.3 の並べ方（`MergePolicy::order`）で1本にした読み（`read_merged`）。
#[derive(Clone, Debug, PartialEq)]
pub struct MergedRead {
    pub rows: Vec<Row>,
    /// どれかの stream に「連鎖が切れた」印がある。
    pub broken: bool,
}

/// その端末の最後の行（app-client が `Clock::raise_floor` へ渡す。段1設計 21・32）。
#[derive(Clone, Debug, PartialEq)]
pub struct OwnTip {
    /// 端末ごとの単調な番号（`Row.clock.mono`）。行の `seq` は stream の中の番号で別物。
    pub mono: u64,
    pub wall: Rfc3339,
}

/// 行の本文の確かめ（段1設計 26）。
enum Body {
    /// 最新の版の形に通った（古い版は上げた後の値）。
    Ok(Value),
    /// 自分より新しい版。確かめずに残す。
    Newer,
    /// 版が無い・名を知らない・移行できない・形が合わない。
    Invalid,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChainReport {
    pub streams_checked: u32,
    pub rows_checked: u64,
    /// 署名か形が不正で隔離した行（stream, seq）。STO-001・002。
    pub quarantined: Vec<(String, u64)>,
    /// prev が前の行と合わない行（stream, seq）。行は残す。STO-003。
    pub broken: Vec<(String, u64)>,
    /// 先端の記録と合わない stream（末尾の切り落とし）。STO-004。
    pub head_mismatch: Vec<String>,
    /// 署名は通るが、署名者の個人のルートが今か過去の自分のルートでない行（stream, seq。先端の記録は seq 0）。
    /// 隔離せず残す（作り直した別の端末の行は身元を入れた後に使う）。STO-017（段1設計 決め54）。
    pub untrusted: Vec<(String, u64)>,
}

impl ChainReport {
    fn absorb(&mut self, other: ChainReport) {
        self.streams_checked += other.streams_checked;
        self.rows_checked += other.rows_checked;
        self.quarantined.extend(other.quarantined);
        self.broken.extend(other.broken);
        self.head_mismatch.extend(other.head_mismatch);
        self.untrusted.extend(other.untrusted);
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct EmbeddedSigner {
    pub signer_root: CertDer,
    pub notice_code: NoticeCode,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Conflict {
    pub stream: String,
    pub device: DeviceId,
    pub seq: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MergeReport {
    pub added: u32,
    /// 同じ `device`・`seq` で中身が違った行。`<stream>/conflict/` に残した。
    pub conflicts: Vec<Conflict>,
    /// 先端に続かない（抜けがある）ため足せなかった行の seq。
    pub skipped: Vec<u64>,
    /// 署名が不正、または stream の端末と違う端末の行。
    pub rejected: Vec<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolution {
    KeepLocal,
    TakeRemote,
    /// 中身が違う（通常は起きない）。両方を残して違いを示す。
    KeepBoth,
}

/// 揃えの規則（第1章 8.3）。
pub trait MergePolicy: Send + Sync {
    fn resolve(&self, local: &Row, remote: &Row) -> Resolution;
    /// 複数の連鎖を1本に並べる順（時計と単調な番号）。
    fn order(&self, a: &Row, b: &Row) -> std::cmp::Ordering;
}

/// 第1章 8.3 の揃えの規則。
pub struct DefaultMerge;

impl MergePolicy for DefaultMerge {
    fn resolve(&self, local: &Row, remote: &Row) -> Resolution {
        if local.stored_bytes() == remote.stored_bytes() {
            Resolution::KeepLocal
        } else {
            Resolution::KeepBoth
        }
    }
    fn order(&self, a: &Row, b: &Row) -> std::cmp::Ordering {
        a.clock
            .wall
            .cmp(&b.clock.wall)
            .then_with(|| a.device.display().cmp(&b.device.display()))
            .then_with(|| a.seq.cmp(&b.seq))
    }
}

/// 時計の実体。アプリは App ごとに1つの時計を `Shared` で身元と連鎖に配る（core-common の段1設計 決め31）。
/// `Own` は試験と、使い捨ての写しの確かめ（core-backup）だけ。
pub enum ClockSource {
    Shared(Arc<Clock>),
    Own(Clock),
}

impl ClockSource {
    /// 単調な番号を残せなければ STO-006 で、その行は書かない（core-common の段1設計 22）。
    fn stamp(&self) -> Result<ClockStamp, Event> {
        match self {
            ClockSource::Shared(c) => c.stamp(),
            ClockSource::Own(c) => c.stamp(),
        }
    }
}

#[derive(Clone)]
struct StreamState {
    seq: u64,
    last_sha256: String,
    /// 末尾の行の端末（この stream の持ち主）。
    device: Option<DeviceId>,
}

pub struct Chain {
    paths: Paths,
    signer: Arc<dyn RecordSigner>,
    schema: Arc<Schema>,
    clock: ClockSource,
    policy: Box<dyn MergePolicy>,
    streams: Mutex<HashMap<String, Arc<Mutex<Option<StreamState>>>>>,
}

fn sto(n: u16) -> Event {
    Event::new(Category::STO, n)
}

type RawLine = (Vec<u8>, Option<Row>);

impl Chain {
    pub fn with_clock(
        paths: Paths,
        signer: Arc<dyn RecordSigner>,
        schema: Arc<Schema>,
        clock: ClockSource,
    ) -> Chain {
        Chain {
            paths,
            signer,
            schema,
            clock,
            policy: Box::new(DefaultMerge),
            streams: Mutex::new(HashMap::new()),
        }
    }

    fn file(&self, stream: &str) -> PathBuf {
        self.paths.data_dir().join(format!("{stream}.jsonl"))
    }
    fn head_file(&self, stream: &str) -> PathBuf {
        self.paths.data_dir().join(format!("{stream}.sig"))
    }
    fn quarantine_dir(&self, stream: &str) -> PathBuf {
        self.paths.data_dir().join(stream).join("quarantine")
    }
    fn conflict_dir(&self, stream: &str) -> PathBuf {
        self.paths.data_dir().join(stream).join("conflict")
    }

    fn lock_for(&self, stream: &str) -> Arc<Mutex<Option<StreamState>>> {
        self.streams
            .lock()
            .unwrap()
            .entry(stream.to_string())
            .or_default()
            .clone()
    }

    /// ファイルの行（バイト列と解いた Row）。解けない行は None。
    fn raw_lines(&self, path: &PathBuf) -> Result<Vec<RawLine>, Event> {
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(_) => return Err(sto(2)),
        };
        Ok(bytes
            .split(|b| *b == b'\n')
            .filter(|l| !l.is_empty())
            .map(|l| (l.to_vec(), serde_json::from_slice::<Row>(l).ok()))
            .collect())
    }

    /// 行の署名（STO-001）と形（STO-002）。戻りは確かめた見出し（ルートを見る所が使う）。
    fn check_sig(row: &Row) -> Result<jws::ProtectedHeader, Event> {
        jws::verify(&row.sig, &row.payload())
    }

    /// 信頼する個人のルート（段1設計 決め54）：署名者の今と過去のルートの SubjectPublicKeyInfo。空（身元の前）なら
    /// `None` で、ルートを見ない。
    fn trusted_roots(&self) -> Option<Vec<Vec<u8>>> {
        let v: Vec<Vec<u8>> = self
            .signer
            .own_roots()
            .iter()
            .filter_map(|r| jws::spki_der_of(r).ok())
            .collect();
        if v.is_empty() {
            None
        } else {
            Some(v)
        }
    }

    /// 見出しの `x5c` の個人のルートが信頼するルートと同じ鍵か（`None` は見ない）。
    fn root_trusted(header: &jws::ProtectedHeader, trusted: &Option<Vec<Vec<u8>>>) -> bool {
        let Some(t) = trusted else {
            return true;
        };
        jws::x5c_der(header)
            .ok()
            .and_then(|c| c.get(1).and_then(|r| jws::spki_der_of(r).ok()))
            .is_some_and(|s| t.contains(&s))
    }

    fn state_of(lines: &[RawLine]) -> StreamState {
        let mut st = StreamState {
            seq: 0,
            last_sha256: GENESIS_PREV.to_string(),
            device: None,
        };
        for (bytes, row) in lines {
            if let Some(r) = row {
                st.seq = r.seq;
                st.device = Some(r.device);
            }
            st.last_sha256 = sha_hex(bytes);
        }
        st
    }

    /// 本文の版と形（段1設計 26）：古い版は登録の移行で上げてから最新の形で確かめる。
    fn check_body(&self, body: &Value) -> Body {
        let Some((name, from)) = Schema::version_of(body) else {
            return Body::Invalid;
        };
        let Some(latest) = self.schema.latest_known(&name) else {
            return Body::Invalid;
        };
        if from > latest {
            return Body::Newer;
        }
        let v = if from < latest {
            match self.schema.migrate_value(body.clone()) {
                Ok(Some((nv, (_, _, to)))) if to == latest => nv,
                Ok(_) => return Body::Invalid,
                Err(e) => {
                    // 署名の通る行を移行の関数が断った：関数の誤り（異常検出を記録し、その行は外す）
                    core_common::fault_here!(Category::STO, "連鎖の本文の移行の関数が断った")
                        .raise();
                    tracing::warn!(error_number = %e.number_text(), name, from, "row migration");
                    return Body::Invalid;
                }
            }
        } else {
            body.clone()
        };
        if self
            .schema
            .validate(&format!("{name}/{latest}"), &v)
            .is_err()
        {
            return Body::Invalid;
        }
        Body::Ok(v)
    }

    /// 本文が自分より新しい版か。
    fn is_newer_body(&self, body: &Value) -> bool {
        Schema::version_of(body).is_some_and(|(n, v)| {
            self.schema
                .latest_known(&n)
                .is_some_and(|latest| v > latest)
        })
    }

    fn load_state(&self, stream: &str) -> Result<StreamState, Event> {
        Ok(Self::state_of(&self.raw_lines(&self.file(stream))?))
    }

    /// 全文を一時のファイルに書き切って置き換える（第1章 10.2）。
    fn write_lines(&self, stream: &str, lines: &[Vec<u8>]) -> Result<(), Event> {
        let path = self.file(stream);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|_| sto(6))?;
        }
        let mut out = Vec::new();
        for l in lines {
            out.extend_from_slice(l);
            out.push(b'\n');
        }
        core_common::atomic::replace_file(&path, &out).map_err(|_| sto(6))
    }

    /// 1行追記し、`.sig` を書き直す。移行の失敗の後は断る（STO-013）。本文は最新の版で、`schema` の検証を通す
    /// （古い版を書かない。STO-002）。新しい版の行を含む stream には足さない（STO-005）。別の端末の stream には書かない
    /// （STO-012）。
    pub fn append(&self, stream: &str, body: Value) -> Result<Row, Event> {
        if !self.schema.writable() {
            return Err(sto(13));
        }
        let (name, ver) = Schema::version_of(&body).ok_or_else(|| sto(2))?;
        if self.schema.latest_known(&name) != Some(ver) {
            return Err(sto(2));
        }
        self.schema.validate(&format!("{name}/{ver}"), &body)?;
        let lock = self.lock_for(stream);
        let mut guard = lock.lock().unwrap();
        let lines = self.raw_lines(&self.file(stream))?;
        if lines
            .iter()
            .any(|(_, r)| r.as_ref().is_some_and(|r| self.is_newer_body(&r.body)))
        {
            return Err(sto(5));
        }
        let mut st = Self::state_of(&lines);
        // 端末の番号が取れなければ持ち主の確かめの前にその誤り（鍵保管が読めない等。段1設計 決め57）
        let own = self.signer.try_device_id()?;
        if st.device.is_some_and(|d| d != own) {
            return Err(sto(12));
        }
        let mut row = Row {
            prev: st.last_sha256.clone(),
            seq: st.seq + 1,
            device: own,
            clock: self.clock.stamp()?,
            body,
            sig: Jws {
                protected: String::new(),
                signature: String::new(),
            },
        };
        row.sig = self.signer.sign(&row.payload())?;
        let bytes = row.stored_bytes();
        let mut all: Vec<Vec<u8>> = lines.into_iter().map(|(b, _)| b).collect();
        all.push(bytes.clone());
        self.write_lines(stream, &all)?;
        st.seq = row.seq;
        st.last_sha256 = sha_hex(&bytes);
        st.device = Some(own);
        self.write_head_locked(stream, &st)?;
        *guard = Some(st);
        Ok(row)
    }

    fn write_head_locked(&self, stream: &str, st: &StreamState) -> Result<Head, Event> {
        let sig = self.signer.sign(&Head::payload(st.seq, &st.last_sha256))?;
        let head = Head {
            seq: st.seq,
            last_bytes_sha256: st.last_sha256.clone(),
            sig,
        };
        core_common::atomic::replace_file(
            &self.head_file(stream),
            &serde_json::to_vec(&head).expect("head"),
        )
        .map_err(|_| sto(6))?;
        Ok(head)
    }

    /// 署名の通る行を返す。prev が合わない所から「切れた」印。本文は読む時に新しい版へ直す（第9章 4.4）。
    /// 署名者のルートが自分のルートでない行は使わず `untrusted` に（段1設計 決め54）。
    pub fn read(&self, stream: &str) -> Result<ChainRead, Event> {
        let lines = self.raw_lines(&self.file(stream))?;
        let trusted = self.trusted_roots();
        let mut rows = Vec::new();
        let mut broken_after = None;
        let mut newer = false;
        let mut untrusted = Vec::new();
        let mut prev = GENESIS_PREV.to_string();
        for (bytes, row) in lines {
            let sig = row.as_ref().map(Self::check_sig);
            match (row, sig) {
                // 署名は通るが自分のルートでない：使わずに印だけ（行は壊れていないので「切れた」にしない）
                (Some(r), Some(Ok(h))) if !Self::root_trusted(&h, &trusted) => {
                    untrusted.push(r.seq);
                }
                (Some(mut r), Some(Ok(_))) => match self.check_body(&r.body) {
                    Body::Ok(v) => {
                        if r.prev != prev {
                            broken_after.get_or_insert(r.seq);
                        }
                        r.body = v;
                        rows.push(r);
                    }
                    Body::Newer => {
                        if r.prev != prev {
                            broken_after.get_or_insert(r.seq);
                        }
                        newer = true;
                        rows.push(r);
                    }
                    // 本文の形が不正：署名の不正と同じく外して印（ファイルは動かさない。段1設計 26）
                    Body::Invalid => {
                        broken_after.get_or_insert(r.seq);
                    }
                },
                (Some(r), _) => {
                    broken_after.get_or_insert(r.seq);
                }
                (None, _) => {
                    broken_after.get_or_insert(rows.last().map(|r: &Row| r.seq + 1).unwrap_or(1));
                }
            }
            prev = sha_hex(&bytes);
        }
        Ok(ChainRead {
            rows,
            broken_after,
            newer,
            untrusted,
        })
    }

    /// 複数の連鎖（別の端末の写しを含む）を1本に並べる（段1設計 6）。
    /// 事件の状況の追記のように端末ごとの stream を1本に並べて読む（core-case の段1設計 決め29）。
    pub fn read_merged(&self, streams: &[String]) -> Result<MergedRead, Event> {
        let mut rows = Vec::new();
        let mut broken = false;
        for s in streams {
            let r = self.read(s)?;
            broken |= r.broken_after.is_some();
            rows.extend(r.rows);
        }
        rows.sort_by(|a, b| self.policy.order(a, b));
        Ok(MergedRead { rows, broken })
    }

    pub fn head(&self, stream: &str) -> Result<Hash, Event> {
        let st = self.load_state(stream)?;
        let mut h = [0u8; 32];
        for (i, slot) in h.iter_mut().enumerate() {
            *slot =
                u8::from_str_radix(&st.last_sha256[i * 2..i * 2 + 2], 16).map_err(|_| sto(2))?;
        }
        Ok(h)
    }

    /// 全行を確かめる。
    pub fn verify(&self, stream: &str) -> Result<ChainReport, Event> {
        self.verify_from(stream, 0, GENESIS_PREV)
    }

    /// 全行を確かめ、報告だけを返す（隔離しない。控えを一時の場所で確かめる。段1設計 決め48）。
    pub fn inspect(&self, stream: &str) -> Result<ChainReport, Event> {
        self.verify_from_opts(stream, 0, GENESIS_PREV, false)
    }

    /// B-035：stream の組（`.jsonl`・`.sig`）を鍵の下で `into` の同じ相対の道へ写す（段1設計 決め47）。
    pub fn snapshot_stream(
        &self,
        stream: &str,
        into: &Path,
    ) -> Result<Vec<crate::snapshot::SnapFile>, Event> {
        let lock = self.lock_for(stream);
        let _guard = lock.lock().unwrap();
        let mut out = Vec::new();
        for (src, ext) in [
            (self.file(stream), "jsonl"),
            (self.head_file(stream), "sig"),
        ] {
            if src.is_file() {
                let rel = format!("{stream}.{ext}");
                out.push(crate::snapshot::link_or_copy(&src, into, &rel, false)?);
            }
        }
        Ok(out)
    }

    /// 検証済みの行（`from_seq` とその保存したバイト列の SHA-256）から先端までを確かめる（第8章 4）。
    /// 検証済みの行が見つからなければ全件。署名・本文の形の不正な行は `<stream>/quarantine/` に移し（段1設計 26）、
    /// prev の不一致は印だけ付けて残す。新しい版の本文の行は確かめずに残す。読み取り専用の間は移さず報告だけ。
    pub(crate) fn verify_from(
        &self,
        stream: &str,
        from_seq: u64,
        from_sha256: &str,
    ) -> Result<ChainReport, Event> {
        self.verify_from_opts(stream, from_seq, from_sha256, true)
    }

    fn verify_from_opts(
        &self,
        stream: &str,
        from_seq: u64,
        from_sha256: &str,
        allow_writes: bool,
    ) -> Result<ChainReport, Event> {
        let lock = self.lock_for(stream);
        let mut guard = lock.lock().unwrap();
        let lines = self.raw_lines(&self.file(stream))?;
        let mut report = ChainReport {
            streams_checked: 1,
            ..Default::default()
        };
        let start = if from_seq == 0 {
            0
        } else {
            lines
                .iter()
                .position(|(b, r)| {
                    r.as_ref().is_some_and(|r| r.seq == from_seq) && sha_hex(b) == from_sha256
                })
                .map(|i| i + 1)
                .unwrap_or(0)
        };
        let trusted = self.trusted_roots();
        match self.check_head_bytes(stream, &lines) {
            Err(_) => report.head_mismatch.push(stream.to_string()),
            // 先端の署名は通るが自分のルートでない（段1設計 決め54）：切り落としとは言えないので別に知らせる
            Ok(h) if !Self::root_trusted(&h, &trusted) => {
                report.untrusted.push((stream.to_string(), 0));
            }
            Ok(_) => {}
        }
        let mut keep: Vec<Vec<u8>> = lines.iter().take(start).map(|(b, _)| b.clone()).collect();
        let mut prev = if start == 0 {
            GENESIS_PREV.to_string()
        } else {
            from_sha256.to_string()
        };
        let mut quarantined: Vec<(u64, Vec<u8>)> = Vec::new();
        for (bytes, row) in lines.iter().skip(start) {
            report.rows_checked += 1;
            let checked = row.as_ref().and_then(|r| {
                let h = Self::check_sig(r).ok()?;
                (!matches!(self.check_body(&r.body), Body::Invalid)).then_some((r, h))
            });
            match checked {
                Some((r, h)) => {
                    if r.prev != prev {
                        report.broken.push((stream.to_string(), r.seq));
                    }
                    // 自分のルートでない行は隔離せず残す（身元を入れた後に使う。段1設計 決め54）
                    if !Self::root_trusted(&h, &trusted) {
                        report.untrusted.push((stream.to_string(), r.seq));
                    }
                    keep.push(bytes.clone());
                }
                None => {
                    let seq = row.as_ref().map(|r| r.seq).unwrap_or(0);
                    quarantined.push((seq, bytes.clone()));
                    report.quarantined.push((stream.to_string(), seq));
                }
            }
            prev = sha_hex(bytes);
        }
        if !quarantined.is_empty() && allow_writes && self.schema.writable() {
            let qdir = self.quarantine_dir(stream);
            std::fs::create_dir_all(&qdir).map_err(|_| sto(6))?;
            for (seq, bytes) in &quarantined {
                core_common::atomic::replace_file(
                    &qdir.join(format!("{seq}-{}.json", uuid::Uuid::now_v7())),
                    bytes,
                )
                .map_err(|_| sto(6))?;
            }
            self.write_lines(stream, &keep)?;
            let st = self.load_state(stream)?;
            self.write_head_locked(stream, &st)?;
            *guard = Some(st);
        } else {
            *guard = Some(Self::state_of(&lines));
        }
        Ok(report)
    }

    /// 1行を隔離する（core-sync が呼ぶ）。移行の失敗の後は断る（STO-013。段2設計 M1）。
    pub fn quarantine(&self, stream: &str, seq: u64) -> Result<(), Event> {
        if !self.schema.writable() {
            return Err(sto(13));
        }
        let lock = self.lock_for(stream);
        let mut guard = lock.lock().unwrap();
        let lines = self.raw_lines(&self.file(stream))?;
        let qdir = self.quarantine_dir(stream);
        std::fs::create_dir_all(&qdir).map_err(|_| sto(6))?;
        let mut keep = Vec::new();
        for (bytes, row) in lines {
            if row.as_ref().is_some_and(|r| r.seq == seq) {
                core_common::atomic::replace_file(
                    &qdir.join(format!("{seq}-{}.json", uuid::Uuid::now_v7())),
                    &bytes,
                )
                .map_err(|_| sto(6))?;
            } else {
                keep.push(bytes);
            }
        }
        self.write_lines(stream, &keep)?;
        let st = self.load_state(stream)?;
        self.write_head_locked(stream, &st)?;
        *guard = Some(st);
        Ok(())
    }

    /// 先端の記録の署名と末尾の行の一致。戻りは確かめた見出し（ルートを見る所が使う。段1設計 決め54）。
    fn check_head_bytes(
        &self,
        stream: &str,
        lines: &[RawLine],
    ) -> Result<jws::ProtectedHeader, Event> {
        let head: Head =
            serde_json::from_slice(&std::fs::read(self.head_file(stream)).map_err(|_| sto(4))?)
                .map_err(|_| sto(4))?;
        let header = jws::verify(&head.sig, &Head::payload(head.seq, &head.last_bytes_sha256))
            .map_err(|_| sto(4))?;
        let st = Self::state_of(lines);
        if head.seq != st.seq || head.last_bytes_sha256 != st.last_sha256 {
            return Err(sto(4));
        }
        Ok(header)
    }

    /// `.sig` の先端と末尾の行の一致（切り落としの検出。STO-004）。本体は `verify_from` の中で見る。
    #[cfg(test)]
    pub(crate) fn check_head(&self, stream: &str) -> Result<(), Event> {
        let lines = self.raw_lines(&self.file(stream))?;
        self.check_head_bytes(stream, &lines).map(|_| ())
    }

    /// 別の端末・控えから来た行を、その端末の stream に揃える（第8章 5.3・5.4）。
    /// 同じ `device`・`seq` は1つ。中身が違えば `<stream>/conflict/` に残して示す。先端に続かない行は足さない。
    /// 移行の失敗の後は断る（STO-013。段2設計 M1）。
    pub fn merge_rows(&self, stream: &str, mut rows: Vec<Row>) -> Result<MergeReport, Event> {
        if !self.schema.writable() {
            return Err(sto(13));
        }
        let lock = self.lock_for(stream);
        let mut guard = lock.lock().unwrap();
        let lines = self.raw_lines(&self.file(stream))?;
        let mut st = Self::state_of(&lines);
        let mut report = MergeReport::default();
        let known: HashMap<(DeviceId, u64), Row> = lines
            .iter()
            .filter_map(|(_, r)| r.clone())
            .map(|r| ((r.device, r.seq), r))
            .collect();
        let mut keep: Vec<Vec<u8>> = lines.into_iter().map(|(b, _)| b).collect();
        rows.sort_by_key(|r| r.seq);
        for r in rows {
            if Self::check_sig(&r).is_err() || st.device.is_some_and(|d| d != r.device) {
                report.rejected.push(r.seq);
                continue;
            }
            if let Some(local) = known.get(&(r.device, r.seq)) {
                if self.policy.resolve(local, &r) == Resolution::KeepBoth {
                    let cdir = self.conflict_dir(stream);
                    std::fs::create_dir_all(&cdir).map_err(|_| sto(6))?;
                    core_common::atomic::replace_file(
                        &cdir.join(format!("{}-{}.json", r.seq, uuid::Uuid::now_v7())),
                        &r.stored_bytes(),
                    )
                    .map_err(|_| sto(6))?;
                    report.conflicts.push(Conflict {
                        stream: stream.to_string(),
                        device: r.device,
                        seq: r.seq,
                    });
                }
                continue;
            }
            if r.seq != st.seq + 1 || r.prev != st.last_sha256 {
                report.skipped.push(r.seq);
                continue;
            }
            let bytes = r.stored_bytes();
            st.seq = r.seq;
            st.last_sha256 = sha_hex(&bytes);
            st.device = Some(r.device);
            keep.push(bytes);
            report.added += 1;
        }
        if report.added > 0 {
            self.write_lines(stream, &keep)?;
            self.write_head_locked(stream, &st)?;
        }
        *guard = Some(st);
        Ok(report)
    }

    /// JSON の中に `signatures` を置く形（承認書等。第2章 5.3）。既にあれば足す。
    pub fn sign_embedded(&self, mut json: Value) -> Result<Value, Event> {
        let obj = json.as_object_mut().ok_or_else(|| sto(2))?;
        let mut sigs: Vec<Jws> = obj
            .remove("signatures")
            .map(|v| serde_json::from_value(v).unwrap_or_default())
            .unwrap_or_default();
        let payload =
            crate::jcs::canonicalize(&json).unwrap_or_else(|_| crate::jcs::canonicalize_ref(&json));
        sigs.push(self.signer.sign(&payload)?);
        json.as_object_mut().unwrap().insert(
            "signatures".to_string(),
            serde_json::to_value(sigs).expect("sigs"),
        );
        Ok(json)
    }

    pub fn verify_embedded(&self, json: &Value) -> Result<EmbeddedSigner, Event> {
        let mut body = json.clone();
        let sigs: Vec<Jws> = body
            .as_object_mut()
            .and_then(|m| m.remove("signatures"))
            .map(|v| serde_json::from_value(v).map_err(|_| sto(2)))
            .transpose()?
            .ok_or_else(|| sto(2))?;
        if sigs.is_empty() {
            return Err(sto(2));
        }
        let payload =
            crate::jcs::canonicalize(&body).unwrap_or_else(|_| crate::jcs::canonicalize_ref(&body));
        let mut first: Option<EmbeddedSigner> = None;
        for s in &sigs {
            let header = jws::verify(s, &payload)?;
            if first.is_none() {
                let certs = jws::x5c_der(&header)?;
                let root = certs[1].clone();
                let notice_code = NoticeCode::from_spki_der(&jws::spki_der_of(&root)?);
                first = Some(EmbeddedSigner {
                    signer_root: root,
                    notice_code,
                });
            }
        }
        Ok(first.unwrap())
    }

    /// その端末の最後の行（段1設計 21・32）：全 stream の末尾から最後に解ける行を読み、その端末の行のうち
    /// 単調な番号（`clock.mono`）が最大の行の（番号、壁の時刻）。1本の stream は1つの端末だけが書き、番号は
    /// 増える一方なので、各 stream の末尾の行がその stream の最大。
    pub fn own_tip(&self, device: &DeviceId) -> Result<Option<OwnTip>, Event> {
        let mut best: Option<OwnTip> = None;
        for s in all_streams(self.paths.data_dir()) {
            let Some(r) = last_row(&self.file(&s))? else {
                continue;
            };
            if r.device != *device {
                continue;
            }
            if best.as_ref().is_none_or(|b| r.clock.mono > b.mono) {
                best = Some(OwnTip {
                    mono: r.clock.mono,
                    wall: r.clock.wall,
                });
            }
        }
        Ok(best)
    }

    pub fn signer(&self) -> &dyn RecordSigner {
        self.signer.as_ref()
    }
    pub fn paths(&self) -> &Paths {
        &self.paths
    }
    pub fn schema(&self) -> &Schema {
        &self.schema
    }
}

/// ファイルの末尾から最後に解ける行。末尾 64 KiB から読み、行が収まらなければ倍にして先頭まで広げる（段2設計）。
fn last_row(path: &Path) -> Result<Option<Row>, Event> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(sto(6)),
    };
    let len = f.metadata().map_err(|_| sto(6))?.len();
    let mut window: u64 = 64 * 1024;
    loop {
        let start = len.saturating_sub(window);
        f.seek(SeekFrom::Start(start)).map_err(|_| sto(6))?;
        let mut buf = Vec::new();
        f.read_to_end(&mut buf).map_err(|_| sto(6))?;
        let mut lines: Vec<&[u8]> = buf
            .split(|b| *b == b'\n')
            .filter(|l| !l.is_empty())
            .collect();
        // 窓の始めが行の途中なら最初の切れ端は捨てる（行の境目なら1行捨てるが、次の窓で読む）
        if start > 0 && !lines.is_empty() {
            lines.remove(0);
        }
        for l in lines.iter().rev() {
            if let Ok(r) = serde_json::from_slice::<Row>(l) {
                return Ok(Some(r));
            }
        }
        if start == 0 {
            return Ok(None);
        }
        window = window.saturating_mul(2);
    }
}

/// 連鎖のファイル（`<stream>.jsonl`）を全部挙げる（`state/`・`migration-backup/`・隔離・衝突のフォルダーを除く）。
/// 起動の時の検証、時刻証明の束ね（core-sign）、同期（core-sync）、`own_tip` が使う。
pub fn all_streams(root: &Path) -> Vec<String> {
    streams_in(root, root)
}

/// `dir` の下の連鎖のファイルだけを挙げる（名前は `root` からの相対。除くフォルダーは `all_streams` と同じ）。
/// 作品の索引は `works/` の下だけを歩く（データの場所の全部を歩かない。段1設計 決め44 の畳み込み）。
pub fn streams_in(root: &Path, dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if p.is_dir() {
                if p.parent() == Some(root) && (name == "state" || name == "migration-backup") {
                    continue;
                }
                if name == "quarantine" || name == "conflict" {
                    continue;
                }
                stack.push(p);
            } else if name.ends_with(".jsonl") {
                let rel = p.strip_prefix(root).unwrap().with_extension("");
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    out.sort();
    out
}

/// 複数の stream の報告を1つに。
pub(crate) fn merge_reports(reports: Vec<ChainReport>) -> ChainReport {
    let mut out = ChainReport::default();
    for r in reports {
        out.absorb(r);
    }
    out
}
