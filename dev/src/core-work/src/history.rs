// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-142：取り消しとやり直し（第4章 10。段1設計 8）。`history.log` は1段1行の追記。

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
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

/// 段の説明（第4章 10.3「何を・どの写真に」。段1設計 決め38）。文にせず文言の鍵と引数で持ち、画面が今の言語で
/// 文にする（第10章 の言語の切り替えは再起動なしで反映する。履歴は開き直しても残る 10.6）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct StepLabel {
    /// 何を：操作の文言の鍵（`core.work.step.*`）。
    pub key: String,
    /// 文言の引数（`name`：操作を当てたまとまり・層の、当てる前の名前）。
    #[serde(default)]
    pub args: BTreeMap<String, String>,
    /// どの写真に。
    pub scope: StepScope,
}

/// どの写真に（段1設計 決め38）。画面は `core.work.step.scope.*` で包む。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StepScope {
    /// テンプレートを直す状態（写真に依らない）。
    Template,
    /// 作業のすべての写真（作業のテンプレートの写しへの操作）。
    All,
    /// 写真1枚（ファイルの名前。拡張子なし）。
    Photo { name: String },
    /// 選んだ写真の枚数（まとめての手直し・自動配置）。
    Photos { count: u32 },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct HistoryStep {
    #[cfg_attr(feature = "specta", specta(type = core_common::specta::Num64))]
    pub seq: u64,
    pub at: String,
    pub label: StepLabel,
    pub forward: Vec<Op>,
    pub back: Vec<Op>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coalesce_key: Option<String>,
    /// 記録した時刻（畳む判定。ミリ秒。段1設計 決め22）。
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(type = core_common::specta::Num64))]
    pub at_ms: i64,
}

/// `history.log` の位置の行（取り消し・やり直しの後の今の位置。第4章 10.6・15.2。段2設計 Y1）。
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PositionLine {
    position: usize,
}

#[derive(Default)]
struct Track {
    steps: Vec<HistoryStep>,
    /// 次に取り消す段の数（`position == steps.len()` なら全部が効いている）。
    position: usize,
    log: Option<PathBuf>,
}

/// 履歴のファイルの名（作業・テンプレートのフォルダーの中。1段1行の追記。段1設計 決め39）。
/// 控えの写し（core-backup）はこの名のファイルを追記の記録として、最後の改行まで写す。
pub const LOG_FILE: &str = "history.log";

/// 作業・テンプレートごとの履歴（記憶）と `history.log`。
pub struct History {
    tracks: Mutex<HashMap<HistoryTarget, Track>>,
    /// 段の上限（設定 `edit.undo_steps`。50〜1,000。後から変えられる。段1設計 決め55）。
    limit: AtomicUsize,
    /// 畳む時間（ミリ秒。第4章 10.2 の1秒）。
    pub coalesce_ms: i64,
    /// 今の時刻（ミリ秒）。試験で差し替える。
    clock: fn() -> i64,
}

fn now_ms() -> i64 {
    (now().unix_timestamp_nanos() / 1_000_000) as i64
}

impl History {
    /// 記憶の履歴を全部捨てる（控えを取り込んだ後。記録が入れ替わり、記憶の段が古くなる。core-backup の段1設計
    /// 決め41）。`history.log` は消さない（次に開く時に読み直す）。
    pub fn clear(&self) {
        self.tracks.lock().unwrap().clear();
    }

    /// 1つの対象の段を記憶から除く（別名で保存で履歴の対象を新しいテンプレートへ移す時。段2設計 項19）。
    pub fn forget(&self, target: &HistoryTarget) {
        self.tracks.lock().unwrap().remove(target);
    }

    pub fn new(limit: usize) -> History {
        History {
            tracks: Mutex::new(HashMap::new()),
            limit: AtomicUsize::new(limit.clamp(50, 1000)),
            coalesce_ms: 1_000,
            clock: now_ms,
        }
    }

    /// 段の上限。
    pub fn limit(&self) -> usize {
        self.limit.load(Ordering::Relaxed)
    }
    /// 段の上限を変える（設定の取り消しの段数。第4章 10.4「設定で50〜1,000段を選べる」）。下げた時は、次に段を
    /// 足す時に古い段から消す。
    pub fn set_limit(&self, n: usize) {
        self.limit.store(n.clamp(50, 1000), Ordering::Relaxed);
    }

    #[cfg(test)]
    pub(crate) fn with_clock(mut self, clock: fn() -> i64) -> History {
        self.clock = clock;
        self
    }

    /// `history.log` を読む（無ければ空）。段の行は同じ `seq` の後の行が前の行に代わり（畳み）、位置の行は最後の物
    /// が効く。行が上限の2倍を超えていれば上限の分だけに書き直す（第4章 11.3。段1設計 決め22）。
    pub fn open(&self, target: HistoryTarget, log: &Path) -> Result<(), Event> {
        let mut steps: Vec<HistoryStep> = Vec::new();
        let mut position: Option<usize> = None;
        let mut lines = 0usize;
        if let Ok(text) = std::fs::read_to_string(log) {
            for line in text.lines() {
                if line.trim().is_empty() {
                    continue;
                }
                lines += 1;
                if let Ok(p) = serde_json::from_str::<PositionLine>(line) {
                    position = Some(p.position);
                    continue;
                }
                match serde_json::from_str::<HistoryStep>(line) {
                    Ok(s) => match steps.iter_mut().find(|x| x.seq == s.seq) {
                        Some(x) => *x = s,
                        None => steps.push(s),
                    },
                    Err(e) => {
                        tracing::warn!(error = %e, "history.log line");
                    }
                }
            }
        }
        let mut position = position.unwrap_or(steps.len()).min(steps.len());
        let limit = self.limit();
        if lines > limit * 2 {
            let drop = steps.len().saturating_sub(limit);
            steps.drain(..drop);
            position = position.saturating_sub(drop);
            Self::rewrite(log, &steps, position)?;
        }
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

    /// 書き直し（B-017）。全部の段が効いていなければ位置の行も書く。
    fn rewrite(log: &Path, steps: &[HistoryStep], position: usize) -> Result<(), Event> {
        let mut text = String::new();
        for s in steps {
            text.push_str(&serde_json::to_string(s).expect("step"));
            text.push('\n');
        }
        if position < steps.len() {
            text.push_str(&serde_json::to_string(&PositionLine { position }).expect("pos"));
            text.push('\n');
        }
        core_common::atomic::replace_file(log, text.as_bytes()).map_err(|_| sto(6))
    }

    /// 1行の追記（行ごとに書き切る）。
    fn append_line<T: Serialize>(log: &Path, value: &T) -> Result<(), Event> {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log)
            .map_err(|_| sto(6))?;
        let mut line = serde_json::to_string(value).expect("line");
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
        label: &StepLabel,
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
        let at_ms = (self.clock)();
        // 取り消した後の新しい段は先の段を捨てる。ファイルからも消すので書き直す（段1設計 決め22）
        let rewrite_needed = t.position < t.steps.len();
        t.steps.truncate(t.position);
        // 畳む（第4章 10.2：同じ鍵で1秒以内）。畳んだ段は同じ `seq` の行を追記する
        let mut changed: Option<HistoryStep> = None;
        if let (Some(k), Some(last)) = (coalesce_key, t.steps.last_mut()) {
            if last.coalesce_key.as_deref() == Some(k) && at_ms - last.at_ms <= self.coalesce_ms {
                // 最初の段の前の文書（今の `before` は前の段の後）から両向きを作り直す。後の入力だけが変えた所も
                // 戻すため（段2設計 Y11）
                let first_before = apply_back(before, &last.back);
                last.forward = jsonpatch::diff(&first_before, after);
                last.back = jsonpatch::diff(after, &first_before);
                last.at = rfc3339(t_now);
                last.at_ms = at_ms;
                last.label = label.clone();
                changed = Some(last.clone());
            }
        }
        let step = match changed {
            Some(s) => s,
            None => {
                let seq = t.steps.last().map(|s| s.seq + 1).unwrap_or(1);
                let step = HistoryStep {
                    seq,
                    at: rfc3339(t_now),
                    label: label.clone(),
                    forward,
                    back,
                    coalesce_key: coalesce_key.map(|k| k.to_string()),
                    at_ms,
                };
                t.steps.push(step.clone());
                // 上限を超えた段は記憶の上だけで捨てる（ファイルは開く時に書き直す。第4章 11.3）
                let limit = self.limit();
                if t.steps.len() > limit {
                    let drop = t.steps.len() - limit;
                    t.steps.drain(..drop);
                }
                step
            }
        };
        t.position = t.steps.len();
        if let Some(log) = t.log.clone() {
            if rewrite_needed {
                Self::rewrite(&log, &t.steps, t.position)?;
            } else {
                Self::append_line(&log, &step)?;
            }
        }
        Ok(())
    }

    /// 今の位置を追記する（開き直しても同じ所から取り消せる。第4章 10.6。段2設計 Y1）。
    fn record_position(t: &Track) {
        if let Some(log) = &t.log {
            if let Err(e) = Self::append_line(
                log,
                &PositionLine {
                    position: t.position,
                },
            ) {
                tracing::warn!(error = ?e, "history.log position");
            }
        }
    }

    /// 取り消す。当てた後の記録を返す（無ければ `None`）。
    pub fn undo(&self, target: &HistoryTarget, doc: &mut Value) -> Option<HistoryStep> {
        let mut tracks = self.tracks.lock().unwrap();
        let t = tracks.get_mut(target)?;
        if t.position == 0 {
            return None;
        }
        let step = t.steps[t.position - 1].clone();
        // 履歴の外で変わった所は残す（段2設計 Y10）
        jsonpatch::apply_guarded(doc, &step.back, &step.forward);
        t.position -= 1;
        Self::record_position(t);
        Some(step)
    }

    pub fn redo(&self, target: &HistoryTarget, doc: &mut Value) -> Option<HistoryStep> {
        let mut tracks = self.tracks.lock().unwrap();
        let t = tracks.get_mut(target)?;
        if t.position >= t.steps.len() {
            return None;
        }
        let step = t.steps[t.position].clone();
        jsonpatch::apply_guarded(doc, &step.forward, &step.back);
        t.position += 1;
        Self::record_position(t);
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
