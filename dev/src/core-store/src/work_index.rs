// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-029：作品データの索引 `works/index.json`（`nrsd.work_index/1`。第8章 2.1）。連鎖から作り直せる。
//! 読み書きは B-024 の読み口・書き口（段1設計 17）。
//! 形（段1設計 決め41〜46、段2設計「2026-12-10 戻しの段2設計」）：写しは作品データの連鎖の畳み込みで、stream ごとに
//! 畳み込んだ時点の `.jsonl` の大きさを持つ。索引は記憶に持ち、`add` は記憶だけを変える。写しを書くのは `flush`
//! （書き出しの一括の終わり）、開く時の畳み込み、照合と作り直し。大きさの記録は、その stream を読んで記憶が連鎖と
//! 合うと確かめた時だけ置く（Kafka Streams の checkpoint と同じ考え。段1設計の先例 (2)）。

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use core_common::error::{Category, Event};
use core_common::ids::WorkId;

use crate::chain::{streams_in, Chain};

pub const SCHEMA: &str = "nrsd.work_index/1";
const NAME: &str = "nrsd.work_index";

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Location {
    /// `works/<年>/<一括処理の番号>`（stream の名前）。
    pub file: String,
    /// 連鎖の行の `seq`（段1設計 決め43。stream の中の位置ではない）。
    pub line: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexEntry {
    pub work_id: WorkId,
    pub location: Location,
    pub original_sha256: String,
    pub output_sha256: String,
    /// 使った文言のファイルの SHA-256（第5章 2.4 の訂正版の列挙）。
    pub text_sha256: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct File {
    schema: String,
    by_work_id: BTreeMap<String, Location>,
    by_sha256: BTreeMap<String, Vec<String>>,
    by_text_sha256: BTreeMap<String, Vec<String>>,
    /// stream → 畳み込んだ時点の `<stream>.jsonl` の大きさ（バイト）。記録の無い stream は次に読み直す（決め44）。
    streams: BTreeMap<String, u64>,
}

/// 索引の記憶（決め42）。
struct State {
    file: File,
    /// `add` で行を足した stream（大きさの記録を持たない。`flush` で読み直す）。
    changed: BTreeSet<String>,
    /// 記憶が写しと違う。
    dirty: bool,
}

/// 1つの stream を読んだ物（段2設計 項3）。
struct Read {
    /// 読む前に測った大きさ。ファイルが無ければ `None`。
    len: Option<u64>,
    entries: Vec<IndexEntry>,
}

pub struct WorkIndex {
    chain: Arc<Chain>,
    state: Mutex<Option<State>>,
}

/// 索引と連鎖の照合の結果（第8章 4。全体実装設計書 第17稿 4.1）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IndexReport {
    /// 索引の行の数（照らした数）。
    pub checked: u64,
    /// 索引が指す行に同じ識別番号が無い（stream, line, 識別番号）。
    pub missing: Vec<(String, u64, String)>,
    /// 連鎖にあって索引に無い識別番号。
    pub stale: Vec<String>,
    /// 合わない物があって作り直した。
    pub rebuilt: bool,
}

fn sto(n: u16) -> Event {
    Event::new(Category::STO, n)
}

impl WorkIndex {
    /// 連鎖から開く（paths と schema は連鎖の物。決め42）。記憶は最初に使う時に写しを読んで畳み込む。
    pub fn open(chain: Arc<Chain>) -> WorkIndex {
        WorkIndex {
            chain,
            state: Mutex::new(None),
        }
    }
    fn path(&self) -> PathBuf {
        self.chain
            .paths()
            .data_dir()
            .join("works")
            .join("index.json")
    }
    fn stream_len(&self, stream: &str) -> Option<u64> {
        let p = self
            .chain
            .paths()
            .data_dir()
            .join(format!("{stream}.jsonl"));
        std::fs::metadata(p).ok().map(|m| m.len())
    }
    /// 作品データの stream（`works/` の下。除くフォルダーは連鎖の数え方と同じ）。
    fn works_streams(&self) -> BTreeSet<String> {
        let root = self.chain.paths().data_dir();
        streams_in(root, &root.join("works")).into_iter().collect()
    }
    /// 写しを読む。無い・読めない（`.bad` に退いた）なら空（連鎖から畳み込む）。新しい版は読めれば読み、書き口が断る。
    fn read_snapshot(&self) -> Result<File, Event> {
        let empty = || File {
            schema: SCHEMA.to_string(),
            ..Default::default()
        };
        match self.chain.schema().read_record(&self.path(), NAME) {
            Ok(Some(r)) => Ok(serde_json::from_value(r.value).unwrap_or_else(|_| empty())),
            Ok(None) => Ok(empty()),
            Err(e) if e.category == Category::STO && e.number == 2 => Ok(empty()),
            Err(e) => Err(e),
        }
    }
    fn save(&self, f: &File) -> Result<(), Event> {
        let value = serde_json::to_value(f).map_err(|_| sto(2))?;
        self.chain
            .schema()
            .write_record(&self.path(), SCHEMA, &value)
    }
    /// stream ごとに大きさを先に測ってから連鎖を読む（段2設計 項3）。読めない stream は誤りの側へ。
    fn read_streams(
        &self,
        streams: &BTreeSet<String>,
    ) -> (BTreeMap<String, Read>, Vec<(String, Event)>) {
        let mut out = BTreeMap::new();
        let mut errors = Vec::new();
        for s in streams {
            let len = self.stream_len(s);
            if len.is_none() {
                out.insert(
                    s.clone(),
                    Read {
                        len,
                        entries: Vec::new(),
                    },
                );
                continue;
            }
            match self.chain.read(s) {
                Ok(r) => {
                    let entries = r
                        .rows
                        .iter()
                        .filter_map(|row| Self::entry_of(&row.body, s, row.seq))
                        .collect();
                    out.insert(s.clone(), Read { len, entries });
                }
                Err(e) => errors.push((s.clone(), e)),
            }
        }
        (out, errors)
    }
    /// 鎖の中：読んだ stream を記憶に当てる（段2設計 項4）。読んだ後に大きさの変わった stream は当てずに `changed` へ。
    fn apply_reads(&self, st: &mut State, reads: BTreeMap<String, Read>) {
        let mut stable = BTreeMap::new();
        for (s, r) in reads {
            if self.stream_len(&s) == r.len {
                stable.insert(s, r);
            } else {
                st.file.streams.remove(&s);
                st.changed.insert(s);
            }
        }
        if stable.is_empty() {
            return;
        }
        let gone: BTreeSet<String> = st
            .file
            .by_work_id
            .iter()
            .filter(|(_, l)| stable.contains_key(&l.file))
            .map(|(id, _)| id.clone())
            .collect();
        if !gone.is_empty() {
            st.file.by_work_id.retain(|id, _| !gone.contains(id));
            for map in [&mut st.file.by_sha256, &mut st.file.by_text_sha256] {
                map.retain(|_, ids| {
                    ids.retain(|id| !gone.contains(id));
                    !ids.is_empty()
                });
            }
        }
        for (s, r) in stable {
            for e in &r.entries {
                Self::insert(&mut st.file, e);
            }
            match r.len {
                Some(n) => {
                    st.file.streams.insert(s.clone(), n);
                }
                None => {
                    st.file.streams.remove(&s);
                }
            }
            st.changed.remove(&s);
        }
        st.dirty = true;
    }
    /// 記憶を取る。無ければ写しを読み、大きさの変わった stream を畳み込む（段2設計 項5）。
    fn state(&self) -> Result<MutexGuard<'_, Option<State>>, Event> {
        let mut g = self.state.lock().unwrap();
        if g.is_none() {
            let mut st = State {
                file: self.read_snapshot()?,
                changed: BTreeSet::new(),
                dirty: false,
            };
            let fs = self.works_streams();
            let mut targets: BTreeSet<String> = fs
                .iter()
                .filter(|s| st.file.streams.get(*s).copied() != self.stream_len(s))
                .cloned()
                .collect();
            targets.extend(st.file.streams.keys().filter(|s| !fs.contains(*s)).cloned());
            if !targets.is_empty() {
                let (reads, errors) = self.read_streams(&targets);
                for (s, e) in &errors {
                    tracing::warn!(stream = %s, error_number = %e.number_text(), "索引の畳み込みでこの stream を読めない（次に読み直す）");
                    st.file.streams.remove(s);
                }
                self.apply_reads(&mut st, reads);
                if st.dirty {
                    match self.save(&st.file) {
                        Ok(()) => st.dirty = false,
                        Err(e) => {
                            tracing::warn!(error_number = %e.number_text(), "works/index.json を書かずに続ける（次の flush で書く）")
                        }
                    }
                }
            }
            *g = Some(st);
        }
        Ok(g)
    }
    fn parse_ids(v: Option<&Vec<String>>) -> Vec<WorkId> {
        v.map(|l| l.iter().filter_map(|s| WorkId::parse(s).ok()).collect())
            .unwrap_or_default()
    }
    pub fn lookup(&self, work_id: WorkId) -> Result<Option<Location>, Event> {
        let g = self.state()?;
        let st = g.as_ref().expect("state() は記憶を置いて返す");
        Ok(st.file.by_work_id.get(&work_id.display_compact()).cloned())
    }
    pub fn lookup_by_hash(&self, sha256: &str) -> Result<Vec<WorkId>, Event> {
        let g = self.state()?;
        let st = g.as_ref().expect("state() は記憶を置いて返す");
        Ok(Self::parse_ids(st.file.by_sha256.get(sha256)))
    }
    pub fn lookup_by_text_hash(&self, sha256: &str) -> Result<Vec<WorkId>, Event> {
        let g = self.state()?;
        let st = g.as_ref().expect("state() は記憶を置いて返す");
        Ok(Self::parse_ids(st.file.by_text_sha256.get(sha256)))
    }
    fn insert(f: &mut File, e: &IndexEntry) {
        let id = e.work_id.display_compact();
        f.by_work_id.insert(id.clone(), e.location.clone());
        for h in [&e.original_sha256, &e.output_sha256] {
            let l = f.by_sha256.entry(h.clone()).or_default();
            if !l.contains(&id) {
                l.push(id.clone());
            }
        }
        for h in &e.text_sha256 {
            let l = f.by_text_sha256.entry(h.clone()).or_default();
            if !l.contains(&id) {
                l.push(id.clone());
            }
        }
    }
    /// 作品データを1行足した時に core-sign が呼ぶ（段1設計 11）。記憶だけを変え、写しは書かない（決め44）。
    pub fn add(&self, entry: IndexEntry) -> Result<(), Event> {
        let mut g = self.state()?;
        let st = g.as_mut().expect("state() は記憶を置いて返す");
        Self::insert(&mut st.file, &entry);
        st.file.streams.remove(&entry.location.file);
        st.changed.insert(entry.location.file);
        st.dirty = true;
        Ok(())
    }
    /// 写しを書く（決め44）。`add` で変えた stream を連鎖から読み直して当ててから書く。いつ呼んでもよい
    /// （app-client は書き出しの一括の終わりに呼ぶ）。読めなかった stream は変えたまま残し、最初の誤りを返す。
    pub fn flush(&self) -> Result<(), Event> {
        let mut g = self.state.lock().unwrap();
        let Some(st) = g.as_mut() else {
            return Ok(());
        };
        let changed = std::mem::take(&mut st.changed);
        let (reads, errors) = self.read_streams(&changed);
        for (s, _) in &errors {
            st.changed.insert(s.clone());
        }
        self.apply_reads(st, reads);
        if st.dirty {
            self.save(&st.file)?;
            st.dirty = false;
        }
        match errors.into_iter().next() {
            Some((_, e)) => Err(e),
            None => Ok(()),
        }
    }
    /// 記憶を捨てる（決め42）。次に使う時に写しを読んで畳み込む。復元の後と、同期で行を受けた後に app-client が呼ぶ
    /// （連鎖が正なので、一括の途中に捨てても足した行は畳み込みで戻る）。
    pub fn invalidate(&self) {
        *self.state.lock().unwrap() = None;
    }
    /// 作品データの行（core-sign の `WorkData` の欄）から索引の行を作る。作品でない行（`work_id` だけを持つ）は拾わない。
    fn entry_of(body: &serde_json::Value, file: &str, line: u64) -> Option<IndexEntry> {
        let id = WorkId::parse(body.get("id")?.as_str()?).ok()?;
        let original = body.pointer("/original/sha256")?.as_str()?.to_string();
        let output = body.pointer("/output/sha256")?.as_str()?.to_string();
        let text = body
            .pointer("/rights/text_file_hashes")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.get(1).and_then(|h| h.as_str()).map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        Some(IndexEntry {
            work_id: id,
            location: Location {
                file: file.to_string(),
                line,
            },
            original_sha256: original,
            output_sha256: output,
            text_sha256: text,
        })
    }
    /// 照らす・作り直すために読む stream：works の全部と、記憶の行と記録が指す stream（ファイルの無い物も）。
    fn all_targets(&self) -> Result<BTreeSet<String>, Event> {
        let mut targets = self.works_streams();
        let g = self.state()?;
        let st = g.as_ref().expect("state() は記憶を置いて返す");
        targets.extend(st.file.by_work_id.values().map(|l| l.file.clone()));
        targets.extend(st.file.streams.keys().cloned());
        Ok(targets)
    }
    /// 索引の各行が連鎖の行を指すか、連鎖にあって索引に無い識別番号が無いかを照らし、合わなければ読んだ物に置き換える
    /// （第8章 4。起動の全件の検証の時）。連鎖を読む間は鎖を持たず、読む間に大きさの変わった stream は比べない（決め45）。
    pub fn verify(&self) -> Result<IndexReport, Event> {
        let targets = self.all_targets()?;
        let (reads, errors) = self.read_streams(&targets);
        if let Some((_, e)) = errors.into_iter().next() {
            return Err(e);
        }
        let mut g = self.state()?;
        let st = g.as_mut().expect("state() は記憶を置いて返す");
        let stable: BTreeMap<String, Read> = reads
            .into_iter()
            .filter(|(s, r)| self.stream_len(s) == r.len)
            .collect();
        // 連鎖の側：stream → (seq → 識別番号)
        let in_chain: BTreeMap<&str, BTreeMap<u64, String>> = stable
            .iter()
            .map(|(s, r)| {
                let m = r
                    .entries
                    .iter()
                    .map(|e| (e.location.line, e.work_id.display_compact()))
                    .collect();
                (s.as_str(), m)
            })
            .collect();
        let mut rep = IndexReport::default();
        for (id, loc) in &st.file.by_work_id {
            let Some(rows) = in_chain.get(loc.file.as_str()) else {
                continue;
            };
            rep.checked += 1;
            if rows.get(&loc.line) != Some(id) {
                rep.missing.push((loc.file.clone(), loc.line, id.clone()));
            }
        }
        for rows in in_chain.values() {
            for id in rows.values() {
                if !st.file.by_work_id.contains_key(id) && !rep.stale.contains(id) {
                    rep.stale.push(id.clone());
                }
            }
        }
        rep.rebuilt = !rep.missing.is_empty() || !rep.stale.is_empty();
        // 合わなければ置き換える。合っていても、記録の大きさが今と違えば置き直す（記憶が連鎖と合うと確かめたので）
        let recorded = stable
            .iter()
            .all(|(s, r)| st.file.streams.get(s).copied() == r.len && !st.changed.contains(s));
        if rep.rebuilt || !recorded {
            self.apply_reads(st, stable);
        }
        if st.dirty {
            self.save(&st.file)?;
            st.dirty = false;
        }
        Ok(rep)
    }
    /// 全部の連鎖から作り直す。連鎖を読む間は鎖を持たない（決め46）。戻りは記憶の行の数。
    pub fn rebuild(&self) -> Result<u64, Event> {
        let targets = self.all_targets()?;
        let (reads, errors) = self.read_streams(&targets);
        if let Some((_, e)) = errors.into_iter().next() {
            return Err(e);
        }
        let mut g = self.state()?;
        let st = g.as_mut().expect("state() は記憶を置いて返す");
        self.apply_reads(st, reads);
        if st.dirty {
            self.save(&st.file)?;
            st.dirty = false;
        }
        Ok(st.file.by_work_id.len() as u64)
    }
}
