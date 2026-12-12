// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-029：作品データの索引 `works/index.json`（`nrsd.work_index/1`。第8章 2.1）。連鎖から作り直せる。
//! 読み書きは B-024 の読み口・書き口（段1設計 17）。
//! 形（段1設計 決め41〜46、段2設計「2026-12-10 戻しの段2設計」）：写しは作品データの連鎖の畳み込みで、stream ごとに
//! 畳み込んだ時点の `.jsonl` の大きさを持つ。索引は記憶に持ち、`add` は記憶だけを変える。写しを書くのは `flush`
//! （書き出しの一括の終わり）、開く時の畳み込み、照合と作り直し。大きさの記録は、その stream を読んで記憶が連鎖と
//! 合うと確かめた時だけ置く（Kafka Streams の checkpoint と同じ考え。段1設計の先例 (2)）。
//! 作品の行の意味（索引の行の取り方と一覧の要約。段1設計 決め59）は畳み方の口 `WorkFold` で受け（core-sign が実装する）、
//! core-store は作品の行の欄を読まない。

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use core_common::error::{Category, Event};
use core_common::ids::{DeviceId, WorkId};
use serde_json::Value;

use crate::chain::{streams_in, Chain, GroupMember};

/// 作品の流れの行の意味（段1設計 決め59・SI6）：作品の行から索引の行を取り、行を一覧の要約に当てる。core-sign が
/// 実装する（`Chain` が並べ方を `MergePolicy` で受けるのと同じ分け）。
pub trait WorkFold: Send + Sync {
    /// 畳み方の名と版。写しの `summary_fold` と違えば全部の流れを畳み直す（決め59 (b)）。
    fn id(&self) -> &str;
    /// 作品の行なら索引の行（識別番号とハッシュ）。作品でない行は `None`。
    fn entry(&self, body: &Value, file: &str, seq: u64) -> Option<IndexEntry>;
    /// 組の行を一覧の要約の並びへ当てる（`device` は行を書いた端末。原本の場所を記録した端末の見分けに使う。決め62）。
    fn apply(&self, rows: &mut Vec<SummaryRow>, seq: u64, device: &DeviceId, body: &Value);
}

/// 一覧の要約の1行（作品の行の seq と、畳み方が決める値）。
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SummaryRow {
    pub seq: u64,
    pub value: Value,
}

/// 何も取らない畳み方（`open` の既定。控えの一時の写しの確かめのように索引を引かない開き方）。
pub struct NoFold;

impl WorkFold for NoFold {
    fn id(&self) -> &str {
        ""
    }
    fn entry(&self, _body: &Value, _file: &str, _seq: u64) -> Option<IndexEntry> {
        None
    }
    fn apply(&self, _rows: &mut Vec<SummaryRow>, _seq: u64, _device: &DeviceId, _body: &Value) {}
}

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
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct File {
    schema: String,
    by_work_id: BTreeMap<String, Location>,
    /// stream → 畳み込んだ時点の `<stream>.jsonl` の大きさ（バイト）。記録の無い stream は次に読み直す（決め44）。
    streams: BTreeMap<String, u64>,
    /// stream → 一覧の要約の並び（seq の順。決め59）。
    #[serde(default)]
    summaries: BTreeMap<String, Vec<SummaryRow>>,
    /// 索引の行と要約を畳んだ畳み方の名と版（決め59 (b)）。
    #[serde(default)]
    summary_fold: String,
}

/// 索引の記憶（決め42）。
struct State {
    file: File,
    /// `add` で行を足した stream（大きさの記録を持たない。`flush` で読み直す）。
    changed: BTreeSet<String>,
    /// stream → 連鎖から畳んだか `apply` で当てた最後の行の seq（記憶だけ）。`apply` はこれ以下の行を当てない（足した
    /// 行を、`apply` の前に畳み込みが読んで当てた時に二度数えない。決め59 (d)）。
    folded: BTreeMap<String, u64>,
    /// 記憶が写しと違う。
    dirty: bool,
}

/// 1つの stream を読んだ物（段2設計 項3）。
/// 組（一括の流れと、その下の端末ごとの追記の流れ。決め61）の読み。
struct Read {
    /// 組の流れごとの、読む前に測った大きさ（ファイルが無ければ `None`）と最後の seq。
    members: Vec<GroupMember>,
    entries: Vec<IndexEntry>,
    summaries: Vec<SummaryRow>,
}

impl Read {
    /// 読んだ後に組のどの流れも大きさが変わっていない。
    fn stable(&self, ix: &WorkIndex) -> bool {
        self.members
            .iter()
            .all(|m| ix.stream_len(&m.stream) == m.len)
    }
    /// 一括の流れの大きさ（ファイルが無ければ `None`）。
    fn base_len(&self, base: &str) -> Option<u64> {
        self.members
            .iter()
            .find(|m| m.stream == base)
            .and_then(|m| m.len)
    }
}

/// 作品の組の一括の流れの名（決め61）：`works/<年>/<一括>` はその名、`works/<年>/<一括>/<端末>` は前の3つ。ほかの形は
/// その流れ自身を組とする。
fn group_of(stream: &str) -> String {
    let parts: Vec<&str> = stream.split('/').collect();
    match parts.as_slice() {
        ["works", y, b, _] => format!("works/{y}/{b}"),
        _ => stream.to_string(),
    }
}

pub struct WorkIndex {
    chain: Arc<Chain>,
    fold: Arc<dyn WorkFold>,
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
    /// 写しの要約が連鎖から畳んだ物と違った stream（決め59 (f)）。
    pub summaries_differ: Vec<String>,
    /// 合わない物があって作り直した。
    pub rebuilt: bool,
}

fn sto(n: u16) -> Event {
    Event::new(Category::STO, n)
}

impl WorkIndex {
    /// 連鎖から何も取らない畳み方で開く（`NoFold`。索引の行も要約も持たない）。
    pub fn open(chain: Arc<Chain>) -> WorkIndex {
        WorkIndex::open_with(chain, Arc::new(NoFold))
    }
    /// 連鎖から畳み方を渡して開く（paths と schema は連鎖の物。決め42・59）。記憶は最初に使う時に写しを読んで畳み込む。
    pub fn open_with(chain: Arc<Chain>, fold: Arc<dyn WorkFold>) -> WorkIndex {
        WorkIndex {
            chain,
            fold,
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
    /// 流れの組ごとに読む（決め61。流れごとに大きさを先に測ってから読む。段2設計 項3）。読めない組は誤りの側へ。
    /// 組の行は第1章 8.3 の並べ方で1本にし、2回当てる：1回目は一括の流れの作品の行（畳み方の `entry` が有る行）を索引
    /// の行と要約に、2回目は残りの行を要約に（時計のずれで追記の行が作品の行より前に並んでも当たる）。
    fn read_streams(
        &self,
        streams: &BTreeSet<String>,
    ) -> (BTreeMap<String, Read>, Vec<(String, Event)>) {
        let mut out = BTreeMap::new();
        let mut errors = Vec::new();
        let groups: BTreeSet<String> = streams.iter().map(|s| group_of(s)).collect();
        for g in groups {
            match self.chain.read_group(&g) {
                Ok(gr) => {
                    // 索引の行と要約は畳み方で取る（決め59・SI6。core-store は作品の行の欄を読まない）
                    let mut entries = Vec::new();
                    let mut summaries = Vec::new();
                    let mut work_row = vec![false; gr.rows.len()];
                    for (i, (s, row)) in gr.rows.iter().enumerate() {
                        if *s != g {
                            continue;
                        }
                        if let Some(e) = self.fold.entry(&row.body, &g, row.seq) {
                            entries.push(e);
                            self.fold
                                .apply(&mut summaries, row.seq, &row.device, &row.body);
                            work_row[i] = true;
                        }
                    }
                    for (i, (_, row)) in gr.rows.iter().enumerate() {
                        if !work_row[i] {
                            self.fold
                                .apply(&mut summaries, row.seq, &row.device, &row.body);
                        }
                    }
                    out.insert(
                        g,
                        Read {
                            members: gr.members,
                            entries,
                            summaries,
                        },
                    );
                }
                Err(e) => errors.push((g, e)),
            }
        }
        (out, errors)
    }
    /// 鎖の中：読んだ組を記憶に当てる（段2設計 項4、決め61）。読んだ後に組のどれかの流れの大きさが変わった組は当てずに
    /// その流れを `changed` へ。要約と索引の行は一括の流れの名の下、大きさと最後の seq は流れごと。
    fn apply_reads(&self, st: &mut State, reads: BTreeMap<String, Read>) {
        let mut stable = BTreeMap::new();
        for (g, r) in reads {
            if r.stable(self) {
                stable.insert(g, r);
            } else {
                for m in &r.members {
                    st.file.streams.remove(&m.stream);
                    st.changed.insert(m.stream.clone());
                }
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
        }
        for (g, r) in stable {
            for e in &r.entries {
                Self::insert(&mut st.file, e);
            }
            if r.base_len(&g).is_some() {
                st.file.summaries.insert(g.clone(), r.summaries);
            } else {
                st.file.summaries.remove(&g);
            }
            for m in &r.members {
                match m.len {
                    Some(n) => {
                        st.file.streams.insert(m.stream.clone(), n);
                        st.folded.insert(m.stream.clone(), m.last_seq);
                    }
                    None => {
                        st.file.streams.remove(&m.stream);
                        st.folded.remove(&m.stream);
                    }
                }
                st.changed.remove(&m.stream);
            }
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
                folded: BTreeMap::new(),
                dirty: false,
            };
            let fs = self.works_streams();
            // 写しを畳んだ畳み方が開く口の物と違えば、全部の流れを畳み直す（決め59 (b)。古い写しは名が空）
            let refold = st.file.summary_fold != self.fold.id();
            let mut targets: BTreeSet<String> = fs
                .iter()
                .filter(|s| refold || st.file.streams.get(*s).copied() != self.stream_len(s))
                .cloned()
                .collect();
            targets.extend(st.file.streams.keys().filter(|s| !fs.contains(*s)).cloned());
            if refold {
                // ファイルの無い流れを指す索引の行は今と同じく触らない（決め36）
                targets.extend(st.file.summaries.keys().cloned());
                st.file.summary_fold = self.fold.id().to_string();
                st.dirty = true;
            }
            // 写しを書くのは畳み直した流れがある時だけ（作品の無い時に空の写しを作らない。畳み方の名だけの変わりは
            // 次の `flush` で書く）
            if !targets.is_empty() {
                let (reads, errors) = self.read_streams(&targets);
                for (s, e) in &errors {
                    tracing::warn!(stream = %s, error_number = %e.number_text(), "cannot read this stream while folding the index (read again next time)");
                    st.file.streams.remove(s);
                }
                self.apply_reads(&mut st, reads);
                if st.dirty {
                    match self.save(&st.file) {
                        Ok(()) => st.dirty = false,
                        Err(e) => {
                            tracing::warn!(error_number = %e.number_text(), "continue without writing works/index.json (written at the next flush)")
                        }
                    }
                }
            }
            *g = Some(st);
        }
        Ok(g)
    }
    pub fn lookup(&self, work_id: WorkId) -> Result<Option<Location>, Event> {
        let g = self.state()?;
        let st = g.as_ref().expect("state() は記憶を置いて返す");
        Ok(st.file.by_work_id.get(&work_id.display_compact()).cloned())
    }
    /// 索引の行は識別番号 → 流れと行だけ（決め60。全部の作品について問う道は畳み方の要約から）。
    fn insert(f: &mut File, e: &IndexEntry) {
        f.by_work_id
            .insert(e.work_id.display_compact(), e.location.clone());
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
    /// 作品の流れに1行足した時に core-sign が呼ぶ（決め59 (d)）。畳み方で索引の行と一覧の要約に当てる。記憶だけを
    /// 変え、写しは書かない（`add` と同じ。決め44）。`device` は足した行の端末（決め62）。
    pub fn apply(
        &self,
        stream: &str,
        seq: u64,
        device: &DeviceId,
        body: &Value,
    ) -> Result<(), Event> {
        let mut g = self.state()?;
        let st = g.as_mut().expect("state() は記憶を置いて返す");
        // 畳み込みが既に読んで当てた行（記憶を作る時の畳み込みや `flush` が、足した後で当てる前に読んだ）は当てない
        if st.folded.get(stream).is_some_and(|&upto| seq <= upto) {
            return Ok(());
        }
        st.folded.insert(stream.to_string(), seq);
        // 追記の流れ（`<一括>/<端末>`）の行は組の要約に当て、索引の行は一括の流れの作品の行だけ（決め61）
        let g = group_of(stream);
        if g == stream {
            if let Some(e) = self.fold.entry(body, stream, seq) {
                Self::insert(&mut st.file, &e);
            }
        }
        self.fold
            .apply(st.file.summaries.entry(g).or_default(), seq, device, body);
        st.file.streams.remove(stream);
        st.changed.insert(stream.to_string());
        st.dirty = true;
        Ok(())
    }
    /// 一覧の要約の全部（流れの名の順、その中は seq の順。決め59 (e)）。連鎖を読まない。
    pub fn summaries(&self) -> Result<Vec<(Location, Value)>, Event> {
        let g = self.state()?;
        let st = g.as_ref().expect("state() は記憶を置いて返す");
        Ok(st
            .file
            .summaries
            .iter()
            .flat_map(|(s, rows)| {
                rows.iter().map(move |r| {
                    (
                        Location {
                            file: s.clone(),
                            line: r.seq,
                        },
                        r.value.clone(),
                    )
                })
            })
            .collect())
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
        let stable: BTreeMap<String, Read> =
            reads.into_iter().filter(|(_, r)| r.stable(self)).collect();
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
        // 要約：写しの物と、読んだ行から畳み直した物（決め59 (f)。写しに無く畳んだ物も空なら同じ）
        for (s, r) in &stable {
            let stored = st.file.summaries.get(s).map(Vec::as_slice).unwrap_or(&[]);
            if stored != r.summaries.as_slice() {
                rep.summaries_differ.push(s.clone());
            }
        }
        rep.rebuilt =
            !rep.missing.is_empty() || !rep.stale.is_empty() || !rep.summaries_differ.is_empty();
        // 合わなければ置き換える。合っていても、記録の大きさが今と違えば置き直す（記憶が連鎖と合うと確かめたので）
        let recorded = stable.values().all(|r| {
            r.members.iter().all(|m| {
                st.file.streams.get(&m.stream).copied() == m.len && !st.changed.contains(&m.stream)
            })
        });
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
