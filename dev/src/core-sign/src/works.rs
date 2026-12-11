// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-167・B-169：作品データ（第3章 7.2、第2章 4.2。段1設計 1・15）。連鎖は `works/<年>/<一括処理の番号>`。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_common::error::Event;
use core_store::chain::Chain;
use core_store::work_index::{IndexEntry, Location, SummaryRow, WorkFold, WorkIndex};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::*;
use crate::timestamps::TsResponse;
use crate::{now, rfc3339, sto, APP_NAME};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IssueKind {
    Missing,
    Changed,
    Unreadable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OriginalIssue {
    pub work_id: String,
    pub kind: IssueKind,
    pub recorded_path: String,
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
        self.index.apply(&stream, row.seq, &row.body)?;
        Ok((stream, row.seq))
    }

    /// 作品の組（一括の流れと、その下の端末ごとの追記の流れ。段1設計 決め49、core-store の決め61）の行。作品の行（一括の
    /// 流れの物だけ）を先に全部、次に残りの行を第1章 8.3 の並べ方で返す（時計のずれで追記の行が作品の行より前に並んで
    /// も当たる。索引の畳み込みと同じ当て方）。
    fn rows_of(&self, stream: &str) -> Vec<(u64, WorkRow)> {
        let Ok(read) = self.chain.read_group(stream) else {
            return Vec::new();
        };
        let mut works = Vec::new();
        let mut rest = Vec::new();
        for (s, r) in read.rows {
            let Ok(row) = serde_json::from_value::<WorkRow>(r.body) else {
                continue;
            };
            match (&row, s == stream) {
                (WorkRow::Work(_), true) => works.push((r.seq, row)),
                // 作品の行は一括の流れにだけある（追記の流れの作品の行は使わない）
                (WorkRow::Work(_), false) => {}
                _ => rest.push((r.seq, row)),
            }
        }
        works.extend(rest);
        works
    }

    /// 1本の stream を畳む（当てる先は `targets`。一覧の要約の畳み方と同じ。段1設計 決め46 (b)）。
    fn views_of(&self, stream: &str) -> Vec<WorkView> {
        let mut views: Vec<WorkView> = Vec::new();
        for (seq, row) in self.rows_of(stream) {
            let at = targets(views.iter().map(|v| v.data.id.display.as_str()), &row);
            match row {
                WorkRow::Work(w) => views.push(WorkView {
                    shoot_now: w.shoot.clone(),
                    coholder_now: w.co_rights.as_ref().map(|c| c.handle.clone()),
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
                tracing::warn!(error_number = %e.number_text(), "作品の一覧の要約を読めない");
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
                tracing::warn!(error_number = %e.number_text(), "作品の要約を読めない");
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
        self.index.apply(&follow, appended.seq, &appended.body)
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

    /// B-169：原本の存在と SHA-256 を確かめる（起動の時と控えの時）。
    pub fn verify_originals(&self) -> Vec<OriginalIssue> {
        let mut out = Vec::new();
        for v in self.works(&Query::default()) {
            // 結び付け直した場所（`relinked` の最新）があればそこを見る（第2章 4.2。2026-10-12 L1 で露見）
            let current = v
                .data
                .original
                .versions
                .iter()
                .rev()
                .find(|x| x.kind == "relinked")
                .map(|x| x.path.clone())
                .unwrap_or_else(|| v.data.original.path.clone());
            let p = Path::new(&current);
            if !p.exists() {
                out.push(OriginalIssue {
                    work_id: v.data.id.display.clone(),
                    kind: IssueKind::Missing,
                    recorded_path: v.data.original.path.clone(),
                });
                continue;
            }
            match core_common::hash::sha256_file(p) {
                Ok(h) if core_common::hash::hex(&h) == v.data.original.sha256 => {}
                Ok(_) => out.push(OriginalIssue {
                    work_id: v.data.id.display.clone(),
                    kind: IssueKind::Changed,
                    recorded_path: v.data.original.path.clone(),
                }),
                Err(_) => out.push(OriginalIssue {
                    work_id: v.data.id.display.clone(),
                    kind: IssueKind::Unreadable,
                    recorded_path: v.data.original.path.clone(),
                }),
            }
        }
        out
    }

    /// B-169：同じ SHA-256 のファイルを探す（再帰）。
    pub fn find_original(sha256_hex: &str, roots: &[PathBuf]) -> Option<PathBuf> {
        for r in roots {
            if let Some(p) = find_in(r, sha256_hex) {
                return Some(p);
            }
        }
        None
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
}

impl SummaryValue {
    /// 作品の行から（訂正・時刻証明は畳み方が当てる）。
    fn of(w: &WorkData) -> SummaryValue {
        let k = MatchKey::of_data(w);
        SummaryValue {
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
        "core-sign.work_summary/2"
    }
    fn entry(&self, body: &Value, file: &str, seq: u64) -> Option<IndexEntry> {
        match WorkRow::deserialize(body).ok()? {
            WorkRow::Work(w) => index_entry(&w, file, seq),
            _ => None,
        }
    }
    fn apply(&self, rows: &mut Vec<SummaryRow>, seq: u64, body: &Value) {
        let Ok(row) = WorkRow::deserialize(body) else {
            return;
        };
        let at = targets(
            rows.iter()
                .map(|r| r.value.get("id").and_then(Value::as_str).unwrap_or("")),
            &row,
        );
        match row {
            WorkRow::Work(w) => {
                let mut s = SummaryValue::of(&w);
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
            WorkRow::Published { .. } | WorkRow::OriginalVersion { .. } => {}
        }
    }
}

fn find_in(dir: &Path, sha256_hex: &str) -> Option<PathBuf> {
    let rd = std::fs::read_dir(dir).ok()?;
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if let Some(f) = find_in(&p, sha256_hex) {
                return Some(f);
            }
        } else if let Ok(h) = core_common::hash::sha256_file(&p) {
            if core_common::hash::hex(&h) == sha256_hex {
                return Some(p);
            }
        }
    }
    None
}
