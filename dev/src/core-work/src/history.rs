// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-142：取り消しとやり直し（第4章 10。段1設計 8）。`history.log` は1段1行の追記。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use core_common::error::Event;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::jsonpatch::{self, Op};
use crate::{now, rfc3339, sto};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum HistoryTarget {
    Session(Uuid),
    Template(Uuid),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct HistoryStep {
    #[cfg_attr(feature = "specta", specta(type = core_common::specta::Num64))]
    pub seq: u64,
    pub at: String,
    pub label: String,
    pub forward: Vec<Op>,
    pub back: Vec<Op>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coalesce_key: Option<String>,
    /// 記録した時刻（畳む判定。秒）。
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(type = core_common::specta::Num64))]
    pub at_unix: i64,
}

#[derive(Default)]
struct Track {
    steps: Vec<HistoryStep>,
    /// 次に取り消す段の数（`position == steps.len()` なら全部が効いている）。
    position: usize,
    log: Option<PathBuf>,
}

/// 作業・テンプレートごとの履歴（記憶）と `history.log`。
pub struct History {
    tracks: Mutex<HashMap<HistoryTarget, Track>>,
    /// 段の上限（設定 `edit.undo_steps`）。
    pub limit: usize,
    /// 畳む時間（秒。第4章 10.2 の1秒）。
    pub coalesce_secs: i64,
}

impl History {
    pub fn new(limit: usize) -> History {
        History {
            tracks: Mutex::new(HashMap::new()),
            limit: limit.clamp(50, 1000),
            coalesce_secs: 1,
        }
    }

    /// `history.log` を読む（無ければ空）。行が上限の2倍を超えていれば上限の分だけに書き直す（第4章 11.3）。
    pub fn open(&self, target: HistoryTarget, log: &Path) -> Result<(), Event> {
        let mut steps: Vec<HistoryStep> = Vec::new();
        if let Ok(text) = std::fs::read_to_string(log) {
            for line in text.lines() {
                if line.trim().is_empty() {
                    continue;
                }
                match serde_json::from_str::<HistoryStep>(line) {
                    Ok(s) => steps.push(s),
                    Err(e) => {
                        tracing::warn!(error = %e, "history.log line");
                    }
                }
            }
        }
        if steps.len() > self.limit * 2 {
            let keep = steps.len() - self.limit;
            steps.drain(..keep);
            Self::rewrite(log, &steps)?;
        }
        let position = steps.len();
        self.tracks.lock().unwrap().insert(
            target,
            Track {
                steps,
                position,
                log: Some(log.to_path_buf()),
            },
        );
        Ok(())
    }

    fn rewrite(log: &Path, steps: &[HistoryStep]) -> Result<(), Event> {
        let mut text = String::new();
        for s in steps {
            text.push_str(&serde_json::to_string(s).expect("step"));
            text.push('\n');
        }
        core_store::atomic::atomic_write(log, text.as_bytes()).map_err(|_| sto(6))
    }

    fn append(log: &Path, step: &HistoryStep) -> Result<(), Event> {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log)
            .map_err(|_| sto(6))?;
        let mut line = serde_json::to_string(step).expect("step");
        line.push('\n');
        f.write_all(line.as_bytes()).map_err(|_| sto(6))?;
        f.sync_all().map_err(|_| sto(6))
    }

    /// 1段を記録する（`before` → `after` の差分）。取り消した後の段は消える。畳めれば前の段に畳む。
    pub fn record(
        &self,
        target: &HistoryTarget,
        before: &Value,
        after: &Value,
        label: &str,
        coalesce_key: Option<&str>,
    ) -> Result<(), Event> {
        let forward = jsonpatch::diff(before, after);
        if forward.is_empty() {
            return Ok(());
        }
        let back = jsonpatch::diff(after, before);
        let mut tracks = self.tracks.lock().unwrap();
        let t = tracks.entry(target.clone()).or_default();
        let t_now = now();
        let at_unix = t_now.unix_timestamp();
        let rewrite_needed = t.position < t.steps.len();
        t.steps.truncate(t.position);
        // 畳む（第4章 10.2）。
        if let (Some(k), Some(last)) = (coalesce_key, t.steps.last_mut()) {
            if last.coalesce_key.as_deref() == Some(k)
                && at_unix - last.at_unix <= self.coalesce_secs
            {
                last.forward = jsonpatch::diff(&apply_back(after, &last.back), after);
                last.at = rfc3339(t_now);
                last.at_unix = at_unix;
                last.label = label.to_string();
                let steps = t.steps.clone();
                if let Some(log) = &t.log {
                    Self::rewrite(log, &steps)?;
                }
                t.position = t.steps.len();
                return Ok(());
            }
        }
        let seq = t.steps.last().map(|s| s.seq + 1).unwrap_or(1);
        let step = HistoryStep {
            seq,
            at: rfc3339(t_now),
            label: label.to_string(),
            forward,
            back,
            coalesce_key: coalesce_key.map(|k| k.to_string()),
            at_unix,
        };
        t.steps.push(step.clone());
        if t.steps.len() > self.limit {
            let drop = t.steps.len() - self.limit;
            t.steps.drain(..drop);
        }
        t.position = t.steps.len();
        if let Some(log) = t.log.clone() {
            if rewrite_needed || t.steps.len() == self.limit {
                Self::rewrite(&log, &t.steps)?;
            } else {
                Self::append(&log, &step)?;
            }
        }
        Ok(())
    }

    /// 取り消す。当てた後の記録を返す（無ければ `None`）。
    pub fn undo(&self, target: &HistoryTarget, doc: &mut Value) -> Option<HistoryStep> {
        let mut tracks = self.tracks.lock().unwrap();
        let t = tracks.get_mut(target)?;
        if t.position == 0 {
            return None;
        }
        let step = t.steps[t.position - 1].clone();
        if !jsonpatch::apply(doc, &step.back) {
            return None;
        }
        t.position -= 1;
        Some(step)
    }

    pub fn redo(&self, target: &HistoryTarget, doc: &mut Value) -> Option<HistoryStep> {
        let mut tracks = self.tracks.lock().unwrap();
        let t = tracks.get_mut(target)?;
        if t.position >= t.steps.len() {
            return None;
        }
        let step = t.steps[t.position].clone();
        if !jsonpatch::apply(doc, &step.forward) {
            return None;
        }
        t.position += 1;
        Some(step)
    }

    /// 新しい順（説明の文）。`active` は効いている段。
    pub fn list(&self, target: &HistoryTarget) -> Vec<(HistoryStep, bool)> {
        let tracks = self.tracks.lock().unwrap();
        let Some(t) = tracks.get(target) else {
            return Vec::new();
        };
        t.steps
            .iter()
            .enumerate()
            .rev()
            .map(|(i, s)| (s.clone(), i < t.position))
            .collect()
    }

    /// その段まで戻る（またはやり直す）。
    pub fn goto(&self, target: &HistoryTarget, seq: u64, doc: &mut Value) -> bool {
        let want = {
            let tracks = self.tracks.lock().unwrap();
            let Some(t) = tracks.get(target) else {
                return false;
            };
            match t.steps.iter().position(|s| s.seq == seq) {
                Some(i) => i + 1,
                None => return false,
            }
        };
        loop {
            let pos = self.tracks.lock().unwrap().get(target).map(|t| t.position);
            match pos {
                Some(p) if p > want => {
                    if self.undo(target, doc).is_none() {
                        return false;
                    }
                }
                Some(p) if p < want => {
                    if self.redo(target, doc).is_none() {
                        return false;
                    }
                }
                _ => return true,
            }
        }
    }

    pub fn position(&self, target: &HistoryTarget) -> (usize, usize) {
        let tracks = self.tracks.lock().unwrap();
        tracks
            .get(target)
            .map(|t| (t.position, t.steps.len()))
            .unwrap_or((0, 0))
    }
}

fn apply_back(after: &Value, back: &[Op]) -> Value {
    let mut v = after.clone();
    jsonpatch::apply(&mut v, back);
    v
}
