// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-167・B-169：作品データ（第3章 7.2、第2章 4.2。段1設計 1・15）。連鎖は `works/<年>/<一括処理の番号>`。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_common::clock::ClockStamp;
use core_common::error::Event;
use core_common::ids::DeviceId;
use core_store::chain::Chain;
use core_store::work_index::{IndexEntry, Location, SummaryRow, WorkFold, WorkIndex};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::*;
use crate::timestamps::TsResponse;
use crate::{now, rfc3339, sto, APP_NAME};

/// 原本の確かめの問題（第2章 4.2。段1設計 決め50）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum IssueKind {
    Missing,
    Changed,
    Unreadable,
}

/// 原本の確かめの問題のある作品の行（G-12 の印。段1設計 決め50 (d)）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct OriginalIssue {
    pub work_id: String,
    pub kind: IssueKind,
    /// 確かめた場所（今の場所）。
    pub recorded_path: String,
    pub sha256: String,
    /// `original`・`raw`・`redeveloped`。
    pub file_kind: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Query {
    pub work_id: Option<String>,
    pub original_sha256: Option<String>,
    pub shoot: Option<String>,
    /// `created_at` の範囲（RFC 3339、両端を含む）。
    pub from: Option<String>,
    pub to: Option<String>,
}

pub struct Works {
    chain: Arc<Chain>,
    index: Arc<WorkIndex>,
    data_dir: PathBuf,
}

/// 現像前の RAW の拡張子（第2章 4.2）。
pub const RAW_EXTENSIONS: [&str; 9] = [
    "cr2", "cr3", "nef", "arw", "raf", "orf", "rw2", "dng", "pef",
];

impl Works {
    pub fn new(chain: Arc<Chain>, index: Arc<WorkIndex>, data_dir: &Path) -> Works {
        Works {
            chain,
            index,
            data_dir: data_dir.to_path_buf(),
        }
    }

    pub fn stream_of(year: i32, batch_id: &str) -> String {
        format!("works/{year}/{batch_id}")
    }

    /// `works/<年>/*.jsonl` の stream の名前。
    pub fn streams(&self) -> Vec<String> {
        let mut out = Vec::new();
        let root = self.data_dir.join("works");
        let Ok(years) = std::fs::read_dir(&root) else {
            return out;
        };
        for y in years.flatten() {
            if !y.path().is_dir() {
                continue;
            }
            let Ok(files) = std::fs::read_dir(y.path()) else {
                continue;
            };
            for f in files.flatten() {
                let name = f.file_name().to_string_lossy().to_string();
                if let Some(stem) = name.strip_suffix(".jsonl") {
                    out.push(format!("works/{}/{stem}", y.file_name().to_string_lossy()));
                }
            }
        }
        out.sort();
        out
    }

    /// 作品の行を追記し、索引に当てる（索引の行と一覧の要約は畳み方 `WorkSummaryFold` が作る。段1設計 決め46 (e)）。
    pub fn append_work(&self, data: &WorkData, year: i32) -> Result<(String, u64), Event> {
        data.id.work_id().ok_or_else(|| sto(2))?;
        let stream = Self::stream_of(year, &data.batch_id);
        let body =
            serde_json::to_value(WorkRow::Work(Box::new(data.clone()))).map_err(|_| sto(2))?;
        let row = self.chain.append(&stream, body)?;
        self.index.apply(&stream, row.seq, &row.device, &row.body)?;
        Ok((stream, row.seq))
    }

    /// 作品の組（一括の流れと、その下の端末ごとの追記の流れ。段1設計 決め49、core-store の決め61）の行。作品の行（一括の
    /// 流れの物だけ）を先に全部、次に残りの行を第1章 8.3 の並べ方で返す（時計のずれで追記の行が作品の行より前に並んで
    /// も当たる。索引の畳み込みと同じ当て方）。
    /// 行を書いた端末（番号の表示）も返す（原本の場所を記録した端末。段1設計 決め50）。行の時刻も返す（作った日時の推定と
    /// 時計の印。決め58）。
    fn rows_of(&self, stream: &str) -> Vec<(u64, String, ClockStamp, WorkRow)> {
        let Ok(read) = self.chain.read_group(stream) else {
            return Vec::new();
        };
        let mut works = Vec::new();
        let mut rest = Vec::new();
        for (s, r) in read.rows {
            let Ok(row) = serde_json::from_value::<WorkRow>(r.body) else {
                continue;
            };
            let device = r.device.display();
            match (&row, s == stream) {
                (WorkRow::Work(_), true) => works.push((r.seq, device, r.clock, row)),
                // 作品の行は一括の流れにだけある（追記の流れの作品の行は使わない）
                (WorkRow::Work(_), false) => {}
                _ => rest.push((r.seq, device, r.clock, row)),
            }
        }
        works.extend(rest);
        works
    }

    /// 1本の stream を畳む（当てる先は `targets`。一覧の要約の畳み方と同じ。段1設計 決め46 (b)）。
    fn views_of(&self, stream: &str) -> Vec<WorkView> {
        let mut views: Vec<WorkView> = Vec::new();
        for (seq, device, clock, row) in self.rows_of(stream) {
            let at = targets(views.iter().map(|v| v.data.id.display.as_str()), &row);
            match row {
                WorkRow::Work(w) => views.push(WorkView {
                    created_estimated: clock.estimated_at().map(crate::rfc3339),
                    clock_jumped: clock.jumped,
                    shoot_now: w.shoot.clone(),
                    coholder_now: w.co_rights.as_ref().map(|c| c.handle.clone()),
                    scope_unreadable: core_rights::PermittedScope::parse(&w.rights.scope_id)
                        .is_err(),
                    originals: originals_of_work(&w, &device),
                    data: *w,
                    corrections: Vec::new(),
                    published: Vec::new(),
                    stream: stream.to_string(),
                    seq,
                }),
                WorkRow::Correction { correction, .. } => {
                    for i in at {
                        let v = &mut views[i];
                        v.shoot_now = display_after("shoot", v.shoot_now.take(), &correction);
                        // 共同の権利者の名は共同の権利の書面がある作品だけ（段1設計 決め47）
                        if v.data.co_rights.is_some() {
                            v.coholder_now =
                                display_after("coholder", v.coholder_now.take(), &correction);
                        }
                        v.corrections.push(correction.clone());
                    }
                }
                WorkRow::Published { published, .. } => {
                    for i in at {
                        views[i].published.push(published.clone());
                    }
                }
                WorkRow::Timestamp { tsa, .. } => {
                    for i in at {
                        views[i].data.tsa = tsa.clone();
                    }
                }
                WorkRow::OriginalVersion { version, .. } => {
                    for i in at {
                        apply_original_version(&mut views[i].originals, &version, &device);
                        views[i].data.original.versions.push(version.clone());
                    }
                }
            }
        }
        views
    }

    /// B-167：検索。
    pub fn works(&self, q: &Query) -> Vec<WorkView> {
        let mut out = Vec::new();
        for s in self.streams() {
            for v in self.views_of(&s) {
                let d = &v.data;
                if Self::matches(
                    q,
                    &d.id.display,
                    &d.id.hex,
                    &d.original.sha256,
                    v.shoot_now.as_deref(),
                    &d.created_at,
                ) {
                    out.push(v);
                }
            }
        }
        out
    }

    /// `Query` の絞り（`works` と `summaries` が共有する。撮影の名前は訂正の後。段1設計 決め46 (c)・(d)）。
    fn matches(
        q: &Query,
        display: &str,
        hex: &str,
        original_sha256: &str,
        shoot: Option<&str>,
        created_at: &str,
    ) -> bool {
        !(q.work_id
            .as_ref()
            .is_some_and(|id| id != display && id != hex)
            || q.original_sha256
                .as_ref()
                .is_some_and(|h| h != original_sha256)
            || q.shoot.as_ref().is_some_and(|s| shoot != Some(s.as_str()))
            || q.from.as_ref().is_some_and(|f| created_at < f.as_str())
            || q.to.as_ref().is_some_and(|t| created_at > t.as_str()))
    }

    /// B-167：作品の一覧の要約（段1設計 決め46 (d)）。作品データの索引の写しから引き、連鎖の行を読まない。絞りは
    /// `works` と同じ。索引を読めなければ警告して空（`works` が読めない流れを飛ばすのと同じ扱い）。
    pub fn summaries(&self, q: &Query) -> Vec<WorkSummary> {
        let rows = match self.index.summaries() {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!(error_number = %e.number_text(), "cannot read the work list summary");
                return Vec::new();
            }
        };
        rows.into_iter()
            .filter_map(|(_, v)| serde_json::from_value::<WorkSummary>(v).ok())
            .filter(|s| {
                let hex = core_common::ids::WorkId::parse(&s.id)
                    .map(|w| WorkIdRecord::of(w).hex)
                    .unwrap_or_default();
                Self::matches(
                    q,
                    &s.id,
                    &hex,
                    &s.original_sha256,
                    s.shoot.as_deref(),
                    &s.created_at,
                )
            })
            .collect()
    }

    /// 要約を写しの値として読む（段1設計 決め48。連鎖の行を読まない。読めなければ `summaries` と同じく警告して空）。
    fn summary_values(&self) -> Vec<SummaryValue> {
        match self.index.summaries() {
            Ok(rows) => rows
                .into_iter()
                .filter_map(|(_, v)| serde_json::from_value::<SummaryValue>(v).ok())
                .collect(),
            Err(e) => {
                tracing::warn!(error_number = %e.number_text(), "cannot read the work summary");
                Vec::new()
            }
        }
    }

    /// 照合の候補の値（段1設計 決め48 (b)・(d)。作品ごとに1つ）。
    pub fn match_keys(&self) -> Vec<MatchKey> {
        first_per_work(
            self.summary_values()
                .into_iter()
                .map(SummaryValue::match_key),
            |k| &k.id,
        )
    }

    /// 訂正版の判定の値（段1設計 決め48 (b)・(d)。作品ごとに1つ）。
    pub fn errata_keys(&self) -> Vec<ErrataKey> {
        first_per_work(
            self.summary_values()
                .into_iter()
                .map(SummaryValue::errata_key),
            |k| &k.id,
        )
    }

    /// 作品データに記録した出力の場所か（訂正の行で足した場所も。段1設計 決め48 (b)）。比べは `std::path::absolute`。
    pub fn is_output_location(&self, dir: &Path) -> bool {
        let Ok(abs) = std::path::absolute(dir) else {
            return false;
        };
        self.summary_values().iter().any(|s| {
            s.locations
                .iter()
                .any(|l| std::path::absolute(l).ok().as_ref() == Some(&abs))
        })
    }

    pub fn work(&self, id: &str) -> Option<WorkView> {
        // 索引で stream を引く。無ければ全部を見る。
        let wid = core_common::ids::WorkId::parse(id).ok();
        if let Some(Ok(Some(loc))) = wid.map(|w| self.index.lookup(w)) {
            if let Some(v) = self
                .views_of(&loc.file)
                .into_iter()
                .find(|v| v.data.id.display == id)
            {
                return Some(v);
            }
        }
        self.works(&Query {
            work_id: Some(id.to_string()),
            ..Default::default()
        })
        .into_iter()
        .next()
    }

    /// 作品に続く行（訂正・公開・時刻証明・原本の版）を追記し、索引の要約に当てる（段1設計 決め46 (e)）。
    fn append_to(&self, view: &WorkView, row: WorkRow) -> Result<(), Event> {
        let body = serde_json::to_value(row).map_err(|_| sto(2))?;
        // 書く端末の、その一括の追記の流れ（第1章 8.3 の書き手の端末ごとに1本。別の端末の作品にも足せる。段1設計 決め49）
        let device = self.chain.signer().try_device_id()?;
        let follow = format!("{}/{}", view.stream, device.display());
        let appended = self.chain.append(&follow, body)?;
        self.index
            .apply(&follow, appended.seq, &appended.device, &appended.body)
    }

    /// B-167：表示の訂正（`kind: correction`）。元の行は変えない。
    pub fn correct(&self, id: &str, changed: Vec<Changed>, app_version: &str) -> Result<(), Event> {
        let v = self.work(id).ok_or_else(|| sto(2))?;
        self.append_to(
            &v,
            WorkRow::Correction {
                schema: SCHEMA_WORK.to_string(),
                work_id: id.to_string(),
                correction: Correction {
                    action: "edited".into(),
                    when: rfc3339(now()),
                    software_agent: format!("{APP_NAME}/{app_version}"),
                    changed,
                },
            },
        )
    }

    pub fn record_published(&self, id: &str, published: Published) -> Result<(), Event> {
        let v = self.work(id).ok_or_else(|| sto(2))?;
        self.append_to(
            &v,
            WorkRow::Published {
                schema: SCHEMA_WORK.to_string(),
                work_id: id.to_string(),
                published,
            },
        )
    }

    /// 保留の時刻証明を付ける（`kind: timestamp`）。
    pub fn record_timestamps(&self, id: &str, responses: &[TsResponse]) -> Result<(), Event> {
        let v = self.work(id).ok_or_else(|| sto(2))?;
        let mut tsa = v.data.tsa.clone();
        tsa.state = TsaState::Attached;
        use base64::Engine as _;
        for r in responses {
            tsa.responses.push(TsResponseRecord {
                tsa_id: r.tsa_id.clone(),
                gen_time: rfc3339(r.info.gen_time),
                response_b64: base64::engine::general_purpose::STANDARD.encode(&r.response_der),
                root_sha256: Some(r.root_sha256.clone()),
            });
        }
        self.append_to(
            &v,
            WorkRow::Timestamp {
                schema: SCHEMA_WORK.to_string(),
                work_id: id.to_string(),
                tsa,
            },
        )
    }

    /// 保留の時刻証明の数（一覧の要約から。連鎖の行を読まない。段1設計 決め46 (f)）。
    pub fn pending_timestamps_count(&self) -> u32 {
        self.summaries(&Query::default())
            .iter()
            .filter(|s| s.tsa_state == TsaState::Pending)
            .count() as u32
    }

    /// 保留の作品（識別番号と出力の SHA-256。同じ識別番号は1つ）。一覧の要約から（決め46 (f)）。
    pub fn pending(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        for s in self.summaries(&Query::default()) {
            if s.tsa_state == TsaState::Pending && !out.iter().any(|(id, _)| *id == s.id) {
                out.push((s.id, s.output_sha256));
            }
        }
        out
    }

    /// B-169：原本の新しい版（現像し直し・RAW）。
    pub fn record_original_version(
        &self,
        id: &str,
        sha256: &str,
        path: &Path,
        kind: &str,
    ) -> Result<(), Event> {
        let v = self.work(id).ok_or_else(|| sto(2))?;
        self.append_to(
            &v,
            WorkRow::OriginalVersion {
                schema: SCHEMA_WORK.to_string(),
                work_id: id.to_string(),
                version: OriginalVersion {
                    sha256: sha256.to_string(),
                    path: path.to_string_lossy().to_string(),
                    kind: kind.to_string(),
                    at: rfc3339(now()),
                },
            },
        )
    }

    /// B-167：原本を結び付ける（SHA-256 が記録と一致する時だけ）。合わなければ STO-015。
    pub fn link_original(&self, id: &str, path: &Path) -> Result<(), Event> {
        let v = self.work(id).ok_or_else(|| sto(2))?;
        let h = core_common::hash::sha256_file(path).map_err(|_| sto(15))?;
        let hex = core_common::hash::hex(&h);
        if hex == v.data.original.sha256 || v.data.original.versions.iter().any(|x| x.sha256 == hex)
        {
            self.record_original_version(id, &hex, path, "relinked")
        } else {
            Err(sto(15))
        }
    }

    /// 自分の端末が今の場所を記録した原本のファイル（SHA-256 ごとに1つと、それを使う作品の識別番号。要約から、連鎖を
    /// 読まない。段1設計 決め50 (b)、core-backup の決め47）。
    pub fn own_original_files(&self, own: &str) -> Vec<(OriginalFile, Vec<String>)> {
        let mut out: Vec<(OriginalFile, Vec<String>)> = Vec::new();
        for s in self.summary_values() {
            for f in s.originals.iter().filter(|f| f.device == own) {
                match out.iter_mut().find(|(o, _)| o.sha256 == f.sha256) {
                    Some((_, ids)) => {
                        if !ids.contains(&s.summary.id) {
                            ids.push(s.summary.id.clone());
                        }
                    }
                    None => out.push((f.clone(), vec![s.summary.id.clone()])),
                }
            }
        }
        out
    }

    /// 作品の参照情報の版（重ならない並び。控えが版の包みを入れる。要約から。core-backup の決め47）。
    pub fn ref_versions(&self) -> Vec<u32> {
        let mut v: Vec<u32> = self
            .summary_values()
            .iter()
            .map(|s| s.ref_version)
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    /// B-169：原本の存在と SHA-256 を確かめる（第2章 4.2 の起動の時と控えの時。段1設計 決め50）。自分の端末が今の場所を
    /// 記録した原本のファイルだけを SHA-256 ごとに1度、変わった時と30日ごとにだけ読み、端末の記録
    /// `state/originals_check.json` を書き直す。`now` は引数（工程全体の時計を進めない）。
    pub fn verify_originals(&self, own: &str, now: time::OffsetDateTime) -> Vec<OriginalIssue> {
        let files = self.own_original_files(own);
        let checks = crate::originals::Checks::new(self.chain.clone());
        let prev = checks.read();
        let mut next = std::collections::BTreeMap::new();
        for (f, _) in &files {
            next.insert(
                f.sha256.clone(),
                crate::originals::check_one(f, prev.get(&f.sha256), now),
            );
        }
        checks.write(&next);
        issues_of(&files, &next)
    }

    /// 端末の記録の問題のある原本の作品ごとの行（G-12 の印。連鎖もファイルも読まない。段1設計 決め50 (d)）。
    pub fn original_issues(&self, own: &str) -> Vec<OriginalIssue> {
        let files = self.own_original_files(own);
        let checks = crate::originals::Checks::new(self.chain.clone()).read();
        issues_of(&files, &checks)
    }

    /// 端末の記録で問題のある原本（自分の端末が今の場所を記録した物）と、それを使う作品の識別番号、前に確かめた時の
    /// 大きさ（知らなければ無し。段1設計 決め51）。
    pub fn missing_originals(&self, own: &str) -> Vec<(OriginalFile, Vec<String>, Option<u64>)> {
        let checks = crate::originals::Checks::new(self.chain.clone()).read();
        self.own_original_files(own)
            .into_iter()
            .filter_map(|(f, ids)| {
                let c = checks.get(&f.sha256).filter(|c| c.path == f.path)?;
                c.state.issue()?;
                let size = (c.size > 0).then_some(c.size);
                Some((f, ids, size))
            })
            .collect()
    }

    /// B-169：`dir` の下で求める原本（SHA-256 と前に確かめた時の大きさ）を探す（第2章 4.2。段1設計 決め51）。隠しフォルダー
    /// （名が `.` で始まる）とシンボリックリンクは辿らない。大きさが求める物のどれかと同じファイル（大きさを知らない物が
    /// あれば全部のファイル）だけ SHA-256 を計算する。全部見つかるか取り消されたら止まる。`progress` は見たファイルの数。
    pub fn find_originals(
        dir: &Path,
        wanted: &[(String, Option<u64>)],
        cancel: &core_common::progress::Cancel,
        progress: &dyn Fn(u64),
    ) -> Vec<(String, PathBuf)> {
        let mut left: Vec<(String, Option<u64>)> = wanted.to_vec();
        let mut found = Vec::new();
        let mut stack = vec![dir.to_path_buf()];
        let mut seen: u64 = 0;
        while let Some(d) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else {
                continue;
            };
            for e in rd.flatten() {
                if left.is_empty() || cancel.is_requested() {
                    return found;
                }
                let p = e.path();
                let Ok(meta) = std::fs::symlink_metadata(&p) else {
                    continue;
                };
                if meta.file_type().is_symlink() {
                    continue;
                }
                if meta.is_dir() {
                    if !e.file_name().to_string_lossy().starts_with('.') {
                        stack.push(p);
                    }
                    continue;
                }
                if !meta.is_file() {
                    continue;
                }
                seen += 1;
                progress(seen);
                let size = meta.len();
                if !left.iter().any(|(_, s)| s.is_none_or(|s| s == size)) {
                    continue;
                }
                let Ok(h) = core_common::hash::sha256_file(&p) else {
                    continue;
                };
                let hex = core_common::hash::hex(&h);
                if let Some(i) = left.iter().position(|(sha, _)| *sha == hex) {
                    let (sha, _) = left.remove(i);
                    found.push((sha, p));
                }
            }
        }
        found
    }

    /// 同じフォルダーの同じ基底の名前の RAW（第2章 4.2）。
    pub fn paired_raw(photo: &Path) -> Option<PathBuf> {
        let stem = photo.file_stem()?.to_str()?;
        let dir = photo.parent()?;
        let rd = std::fs::read_dir(dir).ok()?;
        rd.flatten().map(|e| e.path()).find(|p| {
            p.file_stem().and_then(|s| s.to_str()) == Some(stem)
                && p.extension()
                    .and_then(|e| e.to_str())
                    .map(|e| RAW_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
                    .unwrap_or(false)
        })
    }

    pub fn chain(&self) -> &Chain {
        &self.chain
    }

    pub fn to_json(v: &WorkView) -> Value {
        serde_json::to_value(&v.data).unwrap_or_default()
    }
}

/// 行が当たる作品の位置（段1設計 決め46 (b)。`views_of` と一覧の要約の畳み方が共有する）：作品の行は無し（足す側）、
/// 時刻証明は同じ識別番号の全部（同じ写真の重複。第3章 9。2026-10-12 L1 で露見：片方が保留のまま残った）、訂正・
/// 公開・原本の版は最初の1つ。
fn targets<'a>(ids: impl Iterator<Item = &'a str>, row: &WorkRow) -> Vec<usize> {
    if matches!(row, WorkRow::Work(_)) {
        return Vec::new();
    }
    let all = matches!(row, WorkRow::Timestamp { .. });
    let want = row.work_id();
    let mut out = Vec::new();
    for (i, id) in ids.enumerate() {
        if id == want {
            out.push(i);
            if !all {
                break;
            }
        }
    }
    out
}

/// 表示の訂正の欄（第3章 7.2 の `correction`。撮影の名前と共同の権利者の名。許可範囲は訂正しない：第5章 2.4。段1設計
/// 決め47）。app-client の訂正の命令はこの欄だけを受ける。
pub const DISPLAY_FIELDS: [&str; 2] = ["shoot", "coholder"];

/// 表示の訂正を1つの欄に当てる（`changed` の同じ欄を順に。文字なら値、`null` なら無し、ほかの形は当てない。段1設計
/// 決め46 (c)・47）。
fn display_after(field: &str, mut now: Option<String>, c: &Correction) -> Option<String> {
    for ch in c.changed.iter().filter(|ch| ch.field == field) {
        match &ch.after {
            Value::String(s) => now = Some(s.clone()),
            Value::Null => now = None,
            _ => {}
        }
    }
    now
}

/// 作品の行の索引の行（識別番号 → 流れと行。core-store の決め60）。
fn index_entry(w: &WorkData, file: &str, seq: u64) -> Option<IndexEntry> {
    Some(IndexEntry {
        work_id: w.id.work_id()?,
        location: Location {
            file: file.to_string(),
            line: seq,
        },
    })
}

/// 作品データの訂正の行で、記録した訂正版の参照情報の版の欄の名（第5章 2.4）。
pub const ERRATA_FIELD: &str = "rights.errata";
/// 作品データの訂正の行で、足した出力の場所の欄の名（第5章 2.4、第3章 7.2）。
pub const LOCATIONS_FIELD: &str = "output.locations";

/// 訂正の行の出力の場所を当てる（`output.locations` の値の並びのうち、まだ無い場所を後ろに足す。第3章 7.2）。要約の
/// 畳み方と作品の見え方の両方がこれを使う（段1設計 決め48 (c)）。
pub fn locations_after(now: &mut Vec<String>, c: &Correction) {
    for ch in c.changed.iter().filter(|ch| ch.field == LOCATIONS_FIELD) {
        for p in ch.after.as_array().into_iter().flatten() {
            if let Some(s) = p.as_str() {
                // パスとして比べる（前の app-client の当て方と同じ。末尾の区切りの有無は同じ場所）
                if !now.iter().any(|x| Path::new(x) == Path::new(s)) {
                    now.push(s.to_string());
                }
            }
        }
    }
}

/// 訂正の行の記録した訂正版の版を当てる（`rights.errata` の数の大きい方。第5章 2.4。段1設計 決め48 (c)）。
pub fn errata_after(now: u32, c: &Correction) -> u32 {
    c.changed
        .iter()
        .filter(|ch| ch.field == ERRATA_FIELD)
        .filter_map(|ch| ch.after.as_u64())
        .fold(now, |m, v| m.max(v as u32))
}

/// 作品の出力の場所（書き出しの時の場所に、訂正の行で足した場所を後ろに並べる。第3章 7.2）。
pub fn output_locations(v: &WorkView) -> Vec<String> {
    let mut out = v.data.output.locations.clone();
    for c in &v.corrections {
        locations_after(&mut out, c);
    }
    out
}

/// 作品の行の原本のファイル（本体と、作品の行に入っている版を順に当てた物。`device` は作品の行の端末。段1設計 決め50 (a)）。
pub fn originals_of_work(w: &WorkData, device: &str) -> Vec<OriginalFile> {
    let mut files = vec![OriginalFile {
        sha256: w.original.sha256.clone(),
        kind: "original".into(),
        path: w.original.path.clone(),
        device: device.to_string(),
    }];
    for v in &w.original.versions {
        apply_original_version(&mut files, v, device);
    }
    files
}

/// 原本の版の行を当てる（段1設計 決め50 (a)）：`relinked` は同じ SHA-256 のファイルの今の場所と記録した端末を替える。
/// `raw`・`redeveloped` は同じ SHA-256 が無ければ足し、あれば場所と端末を替える。
pub fn apply_original_version(files: &mut Vec<OriginalFile>, v: &OriginalVersion, device: &str) {
    match files.iter_mut().find(|f| f.sha256 == v.sha256) {
        Some(f) => {
            f.path = v.path.clone();
            f.device = device.to_string();
        }
        None if v.kind != "relinked" => files.push(OriginalFile {
            sha256: v.sha256.clone(),
            kind: v.kind.clone(),
            path: v.path.clone(),
            device: device.to_string(),
        }),
        None => {}
    }
}

/// 端末の記録で問題のある原本を、それを使う作品ごとの行にする（記録の場所が今の場所と同じ物だけ。結び付け直した後の
/// 古い記録で印を付けない）。
fn issues_of(
    files: &[(OriginalFile, Vec<String>)],
    checks: &std::collections::BTreeMap<String, crate::originals::CheckEntry>,
) -> Vec<OriginalIssue> {
    let mut out = Vec::new();
    for (f, ids) in files {
        let Some(c) = checks.get(&f.sha256).filter(|c| c.path == f.path) else {
            continue;
        };
        let Some(kind) = c.state.issue() else {
            continue;
        };
        for id in ids {
            out.push(OriginalIssue {
                work_id: id.clone(),
                kind,
                recorded_path: f.path.clone(),
                sha256: f.sha256.clone(),
                file_kind: f.kind.clone(),
            });
        }
    }
    out
}

/// 作品データに記録した訂正版の参照情報の版（無ければ 0）。
pub fn errata_recorded(v: &WorkView) -> u32 {
    v.corrections.iter().fold(0, errata_after)
}

/// 作品ごとに1つ（重複の行は最初の作品と同じ識別番号の別の行。第3章 9。最初の行を残す。段1設計 決め48 (d)）。
fn first_per_work<T>(items: impl IntoIterator<Item = T>, id: impl Fn(&T) -> &str) -> Vec<T> {
    let mut seen = std::collections::HashSet::new();
    items
        .into_iter()
        .filter(|x| seen.insert(id(x).to_string()))
        .collect()
}

/// 作品について問う口（段1設計 決め48、core-case の決め43）：照合の候補の値と、識別番号の作品。本番は `Works`（要約と
/// 索引の引きで、全部の作品を読まない）、作品の並びは並びから答える（試験と、作品を既に持つ呼び手）。
pub trait WorkSource {
    fn match_keys(&self) -> Vec<MatchKey>;
    fn work(&self, id: &str) -> Option<WorkView>;
}

impl WorkSource for Works {
    fn match_keys(&self) -> Vec<MatchKey> {
        Works::match_keys(self)
    }
    fn work(&self, id: &str) -> Option<WorkView> {
        Works::work(self, id)
    }
}

impl WorkSource for [WorkView] {
    fn match_keys(&self) -> Vec<MatchKey> {
        first_per_work(self.iter().map(MatchKey::of), |k| &k.id)
    }
    fn work(&self, id: &str) -> Option<WorkView> {
        self.iter().find(|w| w.data.id.display == id).cloned()
    }
}

impl WorkSource for Vec<WorkView> {
    fn match_keys(&self) -> Vec<MatchKey> {
        self.as_slice().match_keys()
    }
    fn work(&self, id: &str) -> Option<WorkView> {
        self.as_slice().work(id)
    }
}

impl<const N: usize> WorkSource for [WorkView; N] {
    fn match_keys(&self) -> Vec<MatchKey> {
        self.as_slice().match_keys()
    }
    fn work(&self, id: &str) -> Option<WorkView> {
        self.as_slice().work(id)
    }
}
/// 要約の写しの値（画面へ送る `WorkSummary` の欄に、全部の作品について問う道の値を足した物。段1設計 決め48 (a)）。
/// 一覧（`summaries`）は `WorkSummary` として読み、足した欄は読み捨てる。
#[derive(Serialize, Deserialize)]
struct SummaryValue {
    #[serde(flatten)]
    summary: WorkSummary,
    #[serde(default)]
    pdq: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pdq_quality: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    iscc_content: Option<String>,
    stream: Stream,
    #[serde(default)]
    locations: Vec<String>,
    #[serde(default)]
    ref_version: u32,
    #[serde(default)]
    enclosure: bool,
    #[serde(default)]
    text_files: Vec<String>,
    #[serde(default)]
    errata_done: u32,
    /// 原本のファイル（今の場所と記録した端末。段1設計 決め50）。
    #[serde(default)]
    originals: Vec<OriginalFile>,
}

impl SummaryValue {
    /// 作品の行から（訂正・時刻証明・原本の版の行は畳み方が当てる）。`device` は作品の行の端末。
    fn of(w: &WorkData, device: &str) -> SummaryValue {
        let k = MatchKey::of_data(w);
        SummaryValue {
            originals: originals_of_work(w, device),
            summary: WorkSummary::of(w),
            pdq: k.pdq,
            pdq_quality: k.pdq_quality,
            iscc_content: k.iscc_content,
            stream: k.stream,
            locations: w.output.locations.clone(),
            ref_version: w.rights.ref_version,
            enclosure: w.rights.enclosure_hashes.is_some(),
            text_files: w
                .rights
                .text_file_hashes
                .iter()
                .map(|(p, _)| p.clone())
                .collect(),
            errata_done: 0,
        }
    }
    fn match_key(self) -> MatchKey {
        MatchKey {
            id: self.summary.id,
            created_at: self.summary.created_at,
            original_sha256: self.summary.original_sha256,
            pdq: self.pdq,
            pdq_quality: self.pdq_quality,
            iscc_content: self.iscc_content,
            stream: self.stream,
        }
    }
    fn errata_key(self) -> ErrataKey {
        ErrataKey {
            id: self.summary.id,
            enclosure: self.enclosure,
            ref_version: self.ref_version,
            text_files: self.text_files,
            errata_done: self.errata_done,
        }
    }
}

/// 作品データの索引の畳み方（core-store の `WorkFold`。段1設計 決め46 (b)・48、core-store の決め59・SI6）：作品の行から
/// 索引の行と要約を作り、時刻証明と訂正の行を `views_of` と同じ当て方で要約に当てる。本文は写さずに解く。
pub struct WorkSummaryFold;

impl WorkFold for WorkSummaryFold {
    fn id(&self) -> &str {
        "core-sign.work_summary/3"
    }
    fn entry(&self, body: &Value, file: &str, seq: u64) -> Option<IndexEntry> {
        match WorkRow::deserialize(body).ok()? {
            WorkRow::Work(w) => index_entry(&w, file, seq),
            _ => None,
        }
    }
    fn apply(&self, rows: &mut Vec<SummaryRow>, seq: u64, device: &DeviceId, body: &Value) {
        let Ok(row) = WorkRow::deserialize(body) else {
            return;
        };
        let at = targets(
            rows.iter()
                .map(|r| r.value.get("id").and_then(Value::as_str).unwrap_or("")),
            &row,
        );
        let device = device.display();
        match row {
            WorkRow::Work(w) => {
                let mut s = SummaryValue::of(&w, &device);
                // 時刻証明は同じ識別番号の全部に当たる（段1設計 決め46）。重複の行が先に付いた時刻証明の後に足された時も、
                // 作品の見え方（作品の行を先に全部当てる）と同じく付いた状態にする（決め49）
                if w.duplicate_of.is_some() {
                    let attached = rows.iter().any(|r| {
                        r.value.get("id").and_then(Value::as_str) == Some(s.summary.id.as_str())
                            && r.value.get("tsa_state")
                                == serde_json::to_value(TsaState::Attached).ok().as_ref()
                    });
                    if attached {
                        s.summary.tsa_state = TsaState::Attached;
                    }
                }
                if let Ok(value) = serde_json::to_value(s) {
                    rows.push(SummaryRow { seq, value });
                }
            }
            WorkRow::Timestamp { tsa, .. } => {
                let state = serde_json::to_value(tsa.state).unwrap_or(Value::Null);
                for i in at {
                    rows[i].value["tsa_state"] = state.clone();
                }
            }
            WorkRow::Correction { correction, .. } => {
                // 撮影の名前・出力の場所・記録した訂正版の版（作品の見え方と同じ当て方。段1設計 決め48 (c)）
                for i in at {
                    let Ok(mut s) = serde_json::from_value::<SummaryValue>(rows[i].value.clone())
                    else {
                        continue;
                    };
                    s.summary.shoot = display_after("shoot", s.summary.shoot.take(), &correction);
                    locations_after(&mut s.locations, &correction);
                    s.errata_done = errata_after(s.errata_done, &correction);
                    if let Ok(v) = serde_json::to_value(s) {
                        rows[i].value = v;
                    }
                }
            }
            WorkRow::OriginalVersion { version, .. } => {
                // 原本の版（RAW・現像し直し・結び付け直し）を作品の見え方と同じ当て方で（段1設計 決め50 (a)）
                for i in at {
                    let Ok(mut s) = serde_json::from_value::<SummaryValue>(rows[i].value.clone())
                    else {
                        continue;
                    };
                    apply_original_version(&mut s.originals, &version, &device);
                    if let Ok(v) = serde_json::to_value(s) {
                        rows[i].value = v;
                    }
                }
            }
            WorkRow::Published { .. } => {}
        }
    }
}
