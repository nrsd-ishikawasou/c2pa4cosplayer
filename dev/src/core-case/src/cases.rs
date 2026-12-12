// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 事件の読み出しと一覧（第6章 8、6.2 の「最後に確かめた日」、7 の証拠の有無、第1章 7.8 の5）。

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

use core_common::clock::ClockStamp;
use core_common::error::Event;
use core_sign::timestamps::{PendingTarget, TsResponse};

use crate::model::*;
use crate::status::Status;
use crate::{cas, sto, CaseEnv};

pub struct Cases<'a> {
    pub env: &'a CaseEnv,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct StatusEntry {
    pub row: StatusRow,
    pub device: String,
    #[cfg_attr(feature = "specta", specta(type = core_common::specta::Num64))]
    pub seq: u64,
    pub clock: ClockStamp,
    /// 行の推定の時刻（壁の時計＋学んだずれ。RFC 3339。第1章 10.7。G-16 は時刻証明の保留の間の登録の行に「推定」の印で
    /// 出す。段1設計 決め50）。
    #[serde(default)]
    pub estimated_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CaseView {
    pub case: Case,
    #[cfg_attr(feature = "specta", specta(type = core_common::specta::Num64))]
    pub seq: u64,
    pub device: String,
    pub clock: ClockStamp,
    pub status: Vec<StatusEntry>,
    pub withdrawn: bool,
    /// `timestamped` の行が無い（第6章 3.2 の保留）。
    pub timestamp_pending: bool,
    pub last_checked: Option<String>,
    pub latest_kind: StatusKind,
    /// 事件の今の状況（「確かめた」と時刻証明の行を除いた最後の種類。ホームの次にすることの一言。段1設計 決め48）。
    pub state_kind: StatusKind,
    /// 連鎖が切れた印（core-store）。
    pub chain_broken: bool,
    /// 一致を原本の SHA-256 で束ねた物（第6章 4.1。記録に書かず、読む時に一致の行から作る。段1設計 決め43 (e)）。
    #[serde(default)]
    pub groups: Vec<crate::matcher::Group>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CaseSummary {
    pub case_id: String,
    pub url: String,
    pub registered_at: String,
    pub latest_kind: StatusKind,
    /// 事件の今の状況（`CaseView::state_kind`）。
    pub state_kind: StatusKind,
    pub last_checked: Option<String>,
    pub priority: bool,
    pub unconfirmed: bool,
    pub withdrawn: bool,
    pub timestamp_pending: bool,
}

/// 一覧の1行（ドメインごと。第6章 8）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DomainSummary {
    pub host: String,
    pub count: u32,
    pub first_registered: String,
    pub last_checked: Option<String>,
    pub priority: bool,
    pub unconfirmed: bool,
    pub cases: Vec<CaseSummary>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missing {
    pub case_id: String,
    pub file: String,
    pub reason: String,
}

impl<'a> Cases<'a> {
    pub fn new(env: &'a CaseEnv) -> Cases<'a> {
        Cases { env }
    }

    /// `cases/<番号>/case.jsonl` のある事件の番号（新しい順）。
    pub fn ids(&self) -> Vec<String> {
        let mut out: Vec<String> = std::fs::read_dir(self.env.cases_dir())
            .map(|rd| {
                rd.flatten()
                    .filter(|e| e.path().join("case.jsonl").exists())
                    .filter_map(|e| e.file_name().to_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        out.sort();
        out.reverse();
        out
    }

    fn status_streams(&self, id: &str) -> Vec<String> {
        let dir = self.env.case_dir(id).join("status");
        let mut v: Vec<String> = std::fs::read_dir(&dir)
            .map(|rd| {
                rd.flatten()
                    .filter_map(|e| e.file_name().to_str().map(String::from))
                    .filter(|n| n.ends_with(".jsonl"))
                    .map(|n| format!("cases/{id}/status/{}", n.trim_end_matches(".jsonl")))
                    .collect()
            })
            .unwrap_or_default();
        v.sort();
        v
    }

    /// B-184：事件記録と状況の追記（全端末）。無ければ CAS-006。
    pub fn case(&self, id: &str) -> Result<CaseView, Event> {
        let read = self.env.chain.read(&format!("cases/{id}/case"))?;
        let row = read.rows.first().ok_or_else(|| cas(6))?;
        let case: Case = serde_json::from_value(row.body.clone()).map_err(|_| sto(2))?;
        // 端末ごとの stream を第1章 8.3 の並べ方で1本に（core-store の `read_merged`。段1設計 決め29）
        let merged = self.env.chain.read_merged(&self.status_streams(id))?;
        let broken = read.broken_after.is_some() || merged.broken;
        let status: Vec<StatusEntry> = merged
            .rows
            .into_iter()
            .filter_map(|row| {
                serde_json::from_value::<StatusRow>(row.body.clone())
                    .ok()
                    .map(|body| StatusEntry {
                        row: body,
                        device: row.device.display(),
                        seq: row.seq,
                        estimated_at: row.clock.estimated_at().map(crate::rfc3339),
                        clock: row.clock,
                    })
            })
            .collect();
        let withdrawn = status.iter().any(|s| s.row.kind == StatusKind::Withdrawn);
        let timestamp_pending = !status
            .iter()
            .any(|s| s.row.kind == StatusKind::Timestamped && s.row.memo.is_none());
        let last_checked = status
            .iter()
            .rev()
            .find(|s| s.row.kind == StatusKind::Checked)
            .map(|s| s.row.at.clone());
        let latest_kind = status
            .iter()
            .rev()
            .find(|s| s.row.kind != StatusKind::Timestamped)
            .map(|s| s.row.kind)
            .unwrap_or(StatusKind::Registered);
        // 今の状況：「確かめた」で申立て済み等が隠れないよう、確かめた行も除く（段1設計 決め48）
        let state_kind = status
            .iter()
            .rev()
            .find(|s| !matches!(s.row.kind, StatusKind::Timestamped | StatusKind::Checked))
            .map(|s| s.row.kind)
            .unwrap_or(StatusKind::Registered);
        let groups = crate::matcher::group_refs(&case.work_refs);
        Ok(CaseView {
            case,
            seq: row.seq,
            device: row.device.display(),
            clock: row.clock.clone(),
            status,
            withdrawn,
            timestamp_pending,
            last_checked,
            latest_kind,
            state_kind,
            chain_broken: broken,
            groups,
        })
    }

    fn summary(v: &CaseView) -> CaseSummary {
        CaseSummary {
            case_id: v.case.case_id.clone(),
            url: v.case.url_normalized.clone(),
            registered_at: crate::rfc3339(v.clock.wall),
            latest_kind: v.latest_kind,
            state_kind: v.state_kind,
            last_checked: v.last_checked.clone(),
            priority: v.case.user_notes.is_commercial(),
            unconfirmed: v.case.match_level == MatchLevel::Unconfirmed,
            withdrawn: v.withdrawn,
            timestamp_pending: v.timestamp_pending,
        }
    }

    /// B-184：ドメインごとに束ねる。優先が上、次に最後に確かめた日の古い順。
    pub fn list(&self, include_withdrawn: bool) -> Vec<DomainSummary> {
        let mut by_host: BTreeMap<String, Vec<CaseSummary>> = BTreeMap::new();
        for id in self.ids() {
            let Ok(v) = self.case(&id) else { continue };
            if v.withdrawn && !include_withdrawn {
                continue;
            }
            by_host
                .entry(v.case.host.clone())
                .or_default()
                .push(Self::summary(&v));
        }
        let mut out: Vec<DomainSummary> = by_host
            .into_iter()
            .map(|(host, mut cases)| {
                cases.sort_by(|a, b| a.registered_at.cmp(&b.registered_at));
                DomainSummary {
                    host,
                    count: cases.iter().filter(|c| !c.withdrawn).count() as u32,
                    first_registered: cases
                        .first()
                        .map(|c| c.registered_at.clone())
                        .unwrap_or_default(),
                    last_checked: cases.iter().filter_map(|c| c.last_checked.clone()).max(),
                    priority: cases.iter().any(|c| c.priority && !c.withdrawn),
                    unconfirmed: cases.iter().any(|c| c.unconfirmed && !c.withdrawn),
                    cases,
                }
            })
            .collect();
        out.sort_by(|a, b| {
            b.priority
                .cmp(&a.priority)
                .then(a.last_checked.cmp(&b.last_checked))
                .then(a.host.cmp(&b.host))
        });
        out
    }

    /// `evidence/` の合計（第6章 2.4 の 1GB）。
    pub fn evidence_size(&self, id: &str) -> u64 {
        std::fs::read_dir(self.env.case_dir(id).join("evidence"))
            .map(|rd| {
                rd.flatten()
                    .filter_map(|e| e.metadata().ok())
                    .filter(|m| m.is_file())
                    .map(|m| m.len())
                    .sum()
            })
            .unwrap_or(0)
    }

    /// 事件が指す証拠のファイル（事件記録の一覧と、`checked` の WARC）。
    pub(crate) fn evidence_files(&self, v: &CaseView) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = v
            .case
            .evidence
            .iter()
            .map(|e| (e.file_name(), e.sha256.clone()))
            .collect();
        for s in &v.status {
            if let Some(c) = &s.row.check {
                out.push((format!("{}.warc.gz", c.warc_sha256), c.warc_sha256.clone()));
            }
        }
        out
    }

    pub fn evidence_path(&self, id: &str, file: &str) -> PathBuf {
        self.env.case_dir(id).join("evidence").join(file)
    }

    /// 1つの事件の証拠のうちファイルの無い物の SHA-256（G-16 の「証拠のファイルがありません」の材料。台帳 CAS-005）。
    /// 有無だけを見る（開くたびに証拠を全部読まない。ハッシュの食い違いは起動の時の確かめ）。取り下げた事件は空。
    /// 段1設計 決め49 (a)。
    pub fn missing_evidence(&self, id: &str) -> Vec<String> {
        let Ok(v) = self.case(id) else {
            return Vec::new();
        };
        if v.withdrawn {
            return Vec::new();
        }
        self.evidence_files(&v)
            .into_iter()
            .filter(|(file, _)| !self.evidence_path(id, file).exists())
            .map(|(_, sha)| sha)
            .collect()
    }

    /// B-195：取り下げていない事件の証拠のファイルの有無（第8章 4、第6章 7）。無ければ CAS-005 の材料。
    pub fn verify_evidence_files(&self) -> Vec<Missing> {
        let mut out = Vec::new();
        for id in self.ids() {
            let Ok(v) = self.case(&id) else { continue };
            if v.withdrawn {
                continue;
            }
            for (file, sha) in self.evidence_files(&v) {
                let p = self.evidence_path(&id, &file);
                if !p.exists() {
                    out.push(Missing {
                        case_id: id.clone(),
                        file,
                        reason: "CAS-005".into(),
                    });
                    continue;
                }
                if let Ok(h) = core_common::hash::sha256_file(&p) {
                    if core_common::hash::hex(&h) != sha {
                        out.push(Missing {
                            case_id: id.clone(),
                            file,
                            reason: "sha256".into(),
                        });
                    }
                }
            }
        }
        out
    }

    /// 保留の時刻証明（第6章 3.2、第3章 4 の後付け）。
    pub fn pending_timestamps(&self) -> Vec<PendingTarget> {
        let mut out = Vec::new();
        for id in self.ids() {
            let Ok(v) = self.case(&id) else { continue };
            if v.withdrawn {
                continue;
            }
            if v.timestamp_pending {
                out.push(PendingTarget {
                    kind: "case".into(),
                    id: id.clone(),
                    message: v
                        .case
                        .collection
                        .evidence_hashes_sha256
                        .clone()
                        .into_bytes(),
                });
            }
            for s in &v.status {
                if s.row.kind == StatusKind::Checked && s.row.timestamps.is_empty() {
                    let done = v.status.iter().any(|t| {
                        t.row.kind == StatusKind::Timestamped
                            && t.row.memo.as_deref() == Some(&format!("{}/{}", s.device, s.seq))
                    });
                    if !done {
                        if let Some(m) = &s.row.evidence_hashes_sha256 {
                            out.push(PendingTarget {
                                kind: "case_check".into(),
                                id: format!("{id}/{}/{}", s.device, s.seq),
                                message: m.clone().into_bytes(),
                            });
                        }
                    }
                }
            }
        }
        out
    }

    /// `Timestamps::attach_pending_timestamps` の `on_attached`。
    pub fn attach_timestamps(&self, t: &PendingTarget, resps: &[TsResponse]) -> Result<(), Event> {
        let message = String::from_utf8(t.message.clone()).map_err(|_| sto(2))?;
        let (id, memo) = match t.kind.as_str() {
            "case" => (t.id.clone(), None),
            "case_check" => {
                let (id, rest) = t.id.split_once('/').ok_or_else(|| sto(2))?;
                (id.to_string(), Some(rest.to_string()))
            }
            _ => return Err(sto(2)),
        };
        let st = Status::new(self.env);
        let row = st.timestamped_row(&message, resps, memo);
        st.append_status(&id, row, None).map(|_| ())
    }
}
