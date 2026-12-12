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

/// ファイルの中身。無ければ空。読めなければ STO-002。
fn read_or_empty(path: &Path) -> Result<Vec<u8>, Event> {
    match std::fs::read(path) {
        Ok(b) => Ok(b),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(_) => Err(sto(2)),
    }
}

/// 改行で分けた行（空の行は飛ばす）と解いた Row。解けない行は None。
fn split_lines(bytes: &[u8]) -> Vec<RawLine> {
    bytes
        .split(|b| *b == b'\n')
        .filter(|l| !l.is_empty())
        .map(|l| (l.to_vec(), serde_json::from_slice::<Row>(l).ok()))
        .collect()
}

/// 確定した行の長さ（最後の改行まで。段1設計 決め58 (f)）。
fn committed_len(bytes: &[u8]) -> usize {
    bytes.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1)
}

/// 確定した行の終わりの位置（段1設計 決め58 (c)・(f)、SD8・SD12・SD13）：最後の改行までのうち、末尾から続く JSON の
/// オブジェクトとして解けない行（電源断の書きかけ：途中で切れた JSON、ゼロ、ごみ。改行のバイトを含み得る）を除いた長さ。
/// その後ろは書きかけで、行に数えない。オブジェクトとして解けるが行の形でない行は書きかけでなく、壊れた行（検証が
/// 隔離して知らせる）。
fn torn_cut(bytes: &[u8]) -> usize {
    let mut keep = committed_len(bytes);
    while keep > 0 {
        let start = bytes[..keep - 1]
            .iter()
            .rposition(|b| *b == b'\n')
            .map_or(0, |i| i + 1);
        if serde_json::from_slice::<serde_json::Map<String, Value>>(&bytes[start..keep - 1]).is_ok()
        {
            break;
        }
        keep = start;
    }
    keep
}

/// ファイルを `len` に切り詰めて書き切る（書きかけを退けた後。第1章 10.2 の追記の項の2）。
fn truncate_to(path: &Path, len: usize) -> Result<(), Event> {
    let f = std::fs::OpenOptions::new()
        .write(true)
        .open(path)
        .map_err(|_| sto(6))?;
    f.set_len(len as u64).map_err(|_| sto(6))?;
    f.sync_all().map_err(|_| sto(6))
}

/// 16進の SHA-256 を `Hash` に。
fn hash_of_hex(s: &str) -> Result<Hash, Event> {
    let mut h = [0u8; 32];
    for (i, slot) in h.iter_mut().enumerate() {
        let pair = s.get(i * 2..i * 2 + 2).ok_or_else(|| sto(2))?;
        *slot = u8::from_str_radix(pair, 16).map_err(|_| sto(2))?;
    }
    Ok(h)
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

/// 流れの組の読み（`read_group`。決め61）：行は流れの名と一緒に第1章 8.3 の並べ方で1本。
#[derive(Clone, Debug, Default)]
pub struct GroupRead {
    pub rows: Vec<(String, Row)>,
    /// 読めた流れ（とファイルの無い `base`）。読む前に測った大きさ（無ければ `None`）と最後の seq。
    pub members: Vec<GroupMember>,
    /// どれかの流れに「連鎖が切れた」印がある。
    pub broken: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GroupMember {
    pub stream: String,
    pub len: Option<u64>,
    pub last_seq: u64,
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
    /// 末尾の書きかけ（電源断の残り。確定していない行）を退けた stream。壊れた行には数えず、知らせない（第1章
    /// 10.2・14.2。段1設計 SD12）。
    pub torn: Vec<String>,
}

impl ChainReport {
    fn absorb(&mut self, other: ChainReport) {
        self.streams_checked += other.streams_checked;
        self.rows_checked += other.rows_checked;
        self.quarantined.extend(other.quarantined);
        self.broken.extend(other.broken);
        self.head_mismatch.extend(other.head_mismatch);
        self.untrusted.extend(other.untrusted);
        self.torn.extend(other.torn);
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
    /// 自分より新しい版の本文の行がある（その stream には足さない。STO-005）。追記の道の状態だけが数える（段1設計 決め58）。
    has_newer: bool,
    /// 状態を作った時の流れのファイルの長さ。追記の前に今の長さと比べ、違えば読み直す（段1設計 SD2）。追記の道の
    /// 状態のほかは0（次の追記で読み直す）。
    file_len: u64,
    /// 末尾の行のバイトの長さ（改行を除く）。追記の前に末尾の行を読み、`last_sha256` と比べる（段1設計 SD7）。
    last_len: u64,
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

    /// 確定した行だけ（`torn_cut` まで）。錠を取らずに読む口が使う：行は改行を含まないので、書いている途中の行の頭は
    /// 最後の改行の後ろにだけ現れ、電源断の書きかけは末尾から続く解けない行になる（段1設計 決め58 (f)・SD9・SD12）。
    fn settled_lines(&self, path: &Path) -> Result<Vec<RawLine>, Event> {
        let bytes = read_or_empty(path)?;
        Ok(split_lines(&bytes[..torn_cut(&bytes)]))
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
            has_newer: false,
            file_len: 0,
            last_len: 0,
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
                    core_common::fault_here!(
                        Category::STO,
                        "the migration function for a chain body refused it"
                    )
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

    /// 確定した行（末尾の書きかけを除く）からの状態（段1設計 SD14）。
    fn load_state(&self, stream: &str) -> Result<StreamState, Event> {
        Ok(Self::state_of(&self.settled_lines(&self.file(stream))?))
    }

    /// 追記の道の状態（段1設計 決め58・SD8、段2設計 2026-12-11 の項1・2）。ファイルを1回読み、末尾の書きかけ（最後の
    /// 改行の後ろの残りと、その前に続く解けない行。電源断の後の書きかけ・ごみ・ゼロの埋まりは改行のバイトを含み得る）を
    /// `quarantine/` に移して、解ける最後の行の境まで切り詰めてから作る。解ける行の署名は見ない（書きかけは完全な JSON
    /// にならない。署名の通らない行は検証の道が隔離して知らせる。STO-001）。
    fn append_state(&self, stream: &str) -> Result<StreamState, Event> {
        let path = self.file(stream);
        let bytes = read_or_empty(&path)?;
        let keep = torn_cut(&bytes);
        let lines = split_lines(&bytes[..keep]);
        let mut st = Self::state_of(&lines);
        if keep < bytes.len() {
            self.set_aside_torn(stream, st.seq, &bytes[keep..])?;
            truncate_to(&path, keep)?;
        }
        st.has_newer = lines
            .iter()
            .any(|(_, r)| r.as_ref().is_some_and(|r| self.is_newer_body(&r.body)));
        st.file_len = keep as u64;
        st.last_len = lines.last().map_or(0, |(b, _)| b.len() as u64);
        Ok(st)
    }

    /// 記憶の状態が流れのファイルの今と合うか（段1設計 決め58 (a)・SD2・SD7）：長さと、末尾の行（とその前の改行）の
    /// バイトのハッシュ。同じ根のほかの連鎖（身元の連鎖と app の連鎖）の書き直しや控えからの戻しで、同じ長さのまま
    /// 中身が変わっても見分ける。読むのは末尾の1行だけ。
    fn state_is_current(path: &Path, st: &StreamState) -> bool {
        use std::io::{Read as _, Seek as _, SeekFrom};
        if st.file_len == 0 || st.last_len == 0 || st.last_len + 1 > st.file_len {
            return false;
        }
        let Ok(mut f) = std::fs::File::open(path) else {
            return false;
        };
        if f.metadata().map(|m| m.len()).ok() != Some(st.file_len) {
            return false;
        }
        let lead = u64::from(st.file_len > st.last_len + 1);
        let n = st.last_len + 1 + lead;
        if f.seek(SeekFrom::Start(st.file_len - n)).is_err() {
            return false;
        }
        let mut buf = vec![0u8; n as usize];
        if f.read_exact(&mut buf).is_err() {
            return false;
        }
        let (before, line) = buf.split_at(lead as usize);
        (lead == 0 || before == b"\n")
            && line.last() == Some(&b'\n')
            && sha_hex(&line[..line.len() - 1]) == st.last_sha256
    }

    /// 行を流れの末尾に足して書き切る（段1設計 決め58 (b)。前の行のバイトは書き換えない）。ファイルを新しく作った時は
    /// 親のフォルダーも書き切る（第1章 10.2 の4）。
    fn append_line(&self, path: &Path, bytes: &[u8]) -> Result<(), Event> {
        use std::io::Write as _;
        let parent = path.parent();
        if let Some(p) = parent {
            std::fs::create_dir_all(p).map_err(|_| sto(6))?;
        }
        let created = !path.exists();
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .map_err(|_| sto(6))?;
        let mut buf = Vec::with_capacity(bytes.len() + 1);
        buf.extend_from_slice(bytes);
        buf.push(b'\n');
        f.write_all(&buf).map_err(|_| sto(6))?;
        f.sync_all().map_err(|_| sto(6))?;
        #[cfg(unix)]
        if created {
            if let Some(dir) = parent.and_then(|p| std::fs::File::open(p).ok()) {
                dir.sync_all().map_err(|_| sto(6))?;
            }
        }
        #[cfg(not(unix))]
        let _ = created;
        Ok(())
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
        // 記憶の状態を使い、ファイルの全部を読まない。無いか、今のファイルと合わなければ（ほかの連鎖が足した・書き
        // 直した、控えから戻した）1回読み直す（段1設計 決め58 (a)、SD2・SD7）。断る時も記憶は残す
        let path = self.file(stream);
        let mut st = match guard.as_ref() {
            Some(s) if Self::state_is_current(&path, s) => s.clone(),
            _ => {
                let s = self.append_state(stream)?;
                *guard = Some(s.clone());
                s
            }
        };
        if st.has_newer {
            return Err(sto(5));
        }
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
        self.append_line(&path, &bytes)?;
        st.seq = row.seq;
        st.last_sha256 = sha_hex(&bytes);
        st.device = Some(own);
        st.file_len += bytes.len() as u64 + 1;
        st.last_len = bytes.len() as u64;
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
    /// 錠を取らずに読むので、確定した行（`torn_cut` まで）だけを読む（書いている途中の行と電源断の書きかけを「切れた」と
    /// しない。段1設計 SD9・SD12。書きかけは起動の検証と追記が退ける）。
    pub fn read(&self, stream: &str) -> Result<ChainRead, Event> {
        let lines = self.settled_lines(&self.file(stream))?;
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

    /// 流れの組を読む：`base` の流れと、そのフォルダーの下の端末ごとの流れ（`<base>/<端末>`。作品の追記の流れ。決め61）。
    /// 流れごとに大きさを先に測ってから読み（索引の読み直しと同じ順。段2設計 項3）、行は流れの名と一緒に
    /// `read_merged` と同じ並べ方で1本にする。`base` が読めなければ誤り、下の流れが読めなければその流れを飛ばす
    /// （大きさも記録しないので、索引は次に開く時に読み直す）。
    pub fn read_group(&self, base: &str) -> Result<GroupRead, Event> {
        let root = self.paths.data_dir();
        let mut streams = vec![base.to_string()];
        streams.extend(streams_in(root, &root.join(base)));
        let mut out = GroupRead::default();
        for s in streams {
            let len = std::fs::metadata(self.file(&s)).ok().map(|m| m.len());
            if len.is_none() {
                out.members.push(GroupMember {
                    stream: s,
                    len: None,
                    last_seq: 0,
                });
                continue;
            }
            match self.read(&s) {
                Ok(r) => {
                    out.broken |= r.broken_after.is_some();
                    let last_seq = r.rows.iter().map(|row| row.seq).max().unwrap_or(0);
                    out.members.push(GroupMember {
                        stream: s.clone(),
                        len,
                        last_seq,
                    });
                    out.rows
                        .extend(r.rows.into_iter().map(|row| (s.clone(), row)));
                }
                Err(e) if s == base => return Err(e),
                Err(e) => {
                    tracing::warn!(stream = %s, error_number = %e.number_text(), "cannot read a stream under the group (read again next time)");
                }
            }
        }
        out.rows.sort_by(|a, b| self.policy.order(&a.1, &b.1));
        Ok(out)
    }

    /// 流れの先端（最後の行のバイト列の SHA-256）。錠を取らずに読むので、確定した行（`torn_cut` まで）の最後の行
    /// （段1設計 SD9・SD12）。
    pub fn head(&self, stream: &str) -> Result<Hash, Event> {
        let lines = self.settled_lines(&self.file(stream))?;
        hash_of_hex(&Self::state_of(&lines).last_sha256)
    }

    /// 流れの組（`.jsonl`・`.sig`）を流れの錠の下で `into/<rel>.jsonl`・`into/<rel>.sig` へ写す（段1設計 決め58 (g)・
    /// SD9。core-case の証拠の束）。`.jsonl` は確定した行（`torn_cut` まで）だけを写すので、書いている途中の行と書きかけは
    /// 入らず、`.sig` と同じ時点になる。戻りは写した行の先端（`head` と同じ見方）。流れのファイルが無ければ写さずに None。
    pub fn copy_stream(&self, stream: &str, into: &Path, rel: &str) -> Result<Option<Hash>, Event> {
        let lock = self.lock_for(stream);
        let _guard = lock.lock().unwrap();
        let bytes = match std::fs::read(self.file(stream)) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(sto(7)),
        };
        let committed = &bytes[..torn_cut(&bytes)];
        let dest = into.join(format!("{rel}.jsonl"));
        if let Some(p) = dest.parent() {
            std::fs::create_dir_all(p).map_err(|_| sto(6))?;
        }
        core_common::atomic::replace_file(&dest, committed).map_err(|_| sto(6))?;
        let sig = self.head_file(stream);
        if sig.is_file() {
            std::fs::copy(&sig, into.join(format!("{rel}.sig"))).map_err(|_| sto(6))?;
        }
        let lines = split_lines(committed);
        hash_of_hex(&Self::state_of(&lines).last_sha256).map(Some)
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
        // 流れは末尾に足して書く（段1設計 決め58）ので、結ぶと後の追記が写しにも入る。写して最後の改行で切る。
        // 先端は置き換えで書くので結んでよい
        for (src, ext, append_only) in [
            (self.file(stream), "jsonl", true),
            (self.head_file(stream), "sig", false),
        ] {
            if src.is_file() {
                let rel = format!("{stream}.{ext}");
                out.push(crate::snapshot::link_or_copy(
                    &src,
                    into,
                    &rel,
                    append_only,
                )?);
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
        // 末尾の書きかけ（電源断の残り。確定していない行）は追記の道と同じ見分けで切り分け、壊れた行には数えない
        // （段1設計 SD10・SD12、第1章 14.2）
        let path = self.file(stream);
        let all = read_or_empty(&path)?;
        let cut = torn_cut(&all);
        let lines = split_lines(&all[..cut]);
        let mut report = ChainReport {
            streams_checked: 1,
            ..Default::default()
        };
        if cut < all.len() {
            report.torn.push(stream.to_string());
        }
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
        // 先端は書きかけを除いた行と比べる（段1設計 SD10）
        let tip = Self::state_of(&lines);
        match self.check_head_bytes(stream, tip.seq, &tip.last_sha256) {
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
        let torn = &all[cut..];
        if (!quarantined.is_empty() || !torn.is_empty()) && allow_writes && self.schema.writable() {
            let qdir = self.quarantine_dir(stream);
            std::fs::create_dir_all(&qdir).map_err(|_| sto(6))?;
            for (seq, bytes) in &quarantined {
                core_common::atomic::replace_file(
                    &qdir.join(format!("{seq}-{}.json", uuid::Uuid::now_v7())),
                    bytes,
                )
                .map_err(|_| sto(6))?;
            }
            if !torn.is_empty() {
                self.set_aside_torn(stream, tip.seq, torn)?;
            }
            if quarantined.is_empty() {
                // 書きかけだけ：確定した行は書き換えず、切り詰める（追記の道と同じ）
                truncate_to(&path, cut)?;
            } else {
                self.write_lines(stream, &keep)?;
                let st = self.load_state(stream)?;
                self.write_head_locked(stream, &st)?;
            }
        }
        // 追記の記憶は次の追記で読み直す（段1設計 決め58 (a)）
        *guard = None;
        Ok(report)
    }

    /// 末尾の書きかけを `quarantine/<前の行の seq + 1>-<uuid>.json` に1つにまとめて残す（段1設計 決め58 (c)・SD12。
    /// 操作の記録には値を書かず大きさだけ）。
    fn set_aside_torn(&self, stream: &str, last_seq: u64, torn: &[u8]) -> Result<(), Event> {
        let qdir = self.quarantine_dir(stream);
        std::fs::create_dir_all(&qdir).map_err(|_| sto(6))?;
        core_common::atomic::replace_file(
            &qdir.join(format!("{}-{}.json", last_seq + 1, uuid::Uuid::now_v7())),
            torn,
        )
        .map_err(|_| sto(6))?;
        tracing::warn!(
            op = "chain_torn_tail",
            bytes = torn.len(),
            "set aside a half-written tail of a chain stream"
        );
        Ok(())
    }

    /// 1行を隔離する（core-sync が呼ぶ）。移行の失敗の後は断る（STO-013。段2設計 M1）。
    pub fn quarantine(&self, stream: &str, seq: u64) -> Result<(), Event> {
        if !self.schema.writable() {
            return Err(sto(13));
        }
        let lock = self.lock_for(stream);
        let mut guard = lock.lock().unwrap();
        // 末尾の書きかけは行に数えず、書き直す前に隔離の場所へ残す（段1設計 SD14）
        let all = read_or_empty(&self.file(stream))?;
        let cut = torn_cut(&all);
        let lines = split_lines(&all[..cut]);
        if cut < all.len() {
            self.set_aside_torn(stream, Self::state_of(&lines).seq, &all[cut..])?;
        }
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
        seq: u64,
        last_sha256: &str,
    ) -> Result<jws::ProtectedHeader, Event> {
        let head: Head =
            serde_json::from_slice(&std::fs::read(self.head_file(stream)).map_err(|_| sto(4))?)
                .map_err(|_| sto(4))?;
        let header = jws::verify(&head.sig, &Head::payload(head.seq, &head.last_bytes_sha256))
            .map_err(|_| sto(4))?;
        if head.seq != seq || head.last_bytes_sha256 != last_sha256 {
            return Err(sto(4));
        }
        Ok(header)
    }

    /// `.sig` の先端と末尾の行の一致（切り落としの検出。STO-004）。本体は `verify_from` の中で見る。確定した行
    /// （`torn_cut` まで）の最後の行と比べる（段1設計 SD9・SD10）。
    #[cfg(test)]
    pub(crate) fn check_head(&self, stream: &str) -> Result<(), Event> {
        let lines = self.settled_lines(&self.file(stream))?;
        let tip = Self::state_of(&lines);
        self.check_head_bytes(stream, tip.seq, &tip.last_sha256)
            .map(|_| ())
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
        // 末尾の書きかけは行に数えない（先端を断片にしない）。行を足して書き直す時は先に隔離の場所へ残す（段1設計 SD14）
        let all = read_or_empty(&self.file(stream))?;
        let cut = torn_cut(&all);
        let lines = split_lines(&all[..cut]);
        let mut st = Self::state_of(&lines);
        let base_seq = st.seq;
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
            if cut < all.len() {
                self.set_aside_torn(stream, base_seq, &all[cut..])?;
            }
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
