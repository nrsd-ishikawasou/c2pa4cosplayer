// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-041：取得先の並び（第1章 4.2）。`state/fetch-state.json`（`nrsd.fetch_state/1`）。

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use core_common::error::{Category, Event};
use core_common::record_check::{read_lower, write_lower, RecordCheck};
use url::Url;

use crate::Rfc3339;

pub const SCHEMA: &str = "nrsd.fetch_state/1";
const NAME: &str = "nrsd.fetch_state";
const VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Source {
    pub base: Url,
    pub failures: u32,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub last_checked: Option<Rfc3339>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckKind {
    Ref,
    Update,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct FetchState {
    schema: String,
    sources: Vec<Source>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    last_ref_check: Option<Rfc3339>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    last_update_check: Option<Rfc3339>,
}

pub struct Sources {
    path: PathBuf,
    check: Arc<dyn RecordCheck>,
    /// この起動の間は書かない理由の番号（新しい版 STO-005、古い版 STO-013、読み出し・退けの失敗と形の食い違い
    /// STO-006）。記憶の並びは使い続ける（段1設計 13）。
    hold: Option<u16>,
    state: Mutex<FetchState>,
}

fn sto(n: u16) -> Event {
    Event::new(Category::STO, n)
}

impl Sources {
    /// `defaults` は呼ぶ側（core-ref）の初期の並び。ファイルがあればその並びが勝ち、無い取得先は後ろに足す。
    /// 読み書きは core-common の下の層の記録の口（読めない物は `.bad`、新しい版・古い版・読み取り専用の間は書かない。
    /// 段1設計 13、core-common の段1設計 37）。
    pub fn open(state_dir: &Path, defaults: &[Url], check: Arc<dyn RecordCheck>) -> Sources {
        let path = state_dir.join("fetch-state.json");
        let r = read_lower(&path, NAME, VERSION, check.as_ref());
        // 古い版：起動の移行（第9章 4.4）はこの記録も上げるので、移行の後に開けば残らない。残るのは移行が
        // 上げられなかった時（STO-013）。版1しか無い今は起きない。移行より前に記録を読み書きしない起動の順は
        // app-client の通しで直す（core-store の決め33）。
        let mut hold = if r.newer {
            Some(5)
        } else if r.older {
            Some(13)
        } else if r.read_only {
            Some(6)
        } else {
            None
        };
        let mut state: FetchState = match r.value.filter(|_| hold.is_none()) {
            None => FetchState::default(),
            Some(v) => match serde_json::from_value(v) {
                Ok(s) => s,
                Err(e) => {
                    // 形の検証に通って struct に読めない：形と struct の食い違い（異常検出）。消さず、書かない。
                    core_common::fault_here!(
                        Category::STO,
                        "fetch-state.json passed its schema but cannot be read"
                    )
                    .raise();
                    tracing::warn!(error = %e, "fetch-state.json decode failed; not writing");
                    hold = Some(6);
                    FetchState::default()
                }
            },
        };
        for d in defaults {
            if !state.sources.iter().any(|s| &s.base == d) {
                state.sources.push(Source {
                    base: d.clone(),
                    failures: 0,
                    last_checked: None,
                });
            }
        }
        state.schema = SCHEMA.to_string();
        Sources {
            path,
            check,
            hold,
            state: Mutex::new(state),
        }
    }
    /// 書き口（読み取り専用の間 STO-013、開いた時の書かない理由、置く先が新しい版 STO-005、自分の出力の形の誤り
    /// STO-002）。呼び手は戻りを捨てるので、書かなかった事はここで記録に残す。
    fn save(&self, st: &FetchState) -> Result<(), Event> {
        let r = self.try_save(st);
        if let Err(e) = &r {
            tracing::warn!(error_number = %e.number_text(), path = %self.path.display(), "not writing the fetch state");
        }
        r
    }
    fn try_save(&self, st: &FetchState) -> Result<(), Event> {
        if !self.check.writable() {
            return Err(sto(13));
        }
        if let Some(n) = self.hold {
            return Err(sto(n));
        }
        let value = serde_json::to_value(st).map_err(|_| sto(2))?;
        write_lower(&self.path, SCHEMA, &value, self.check.as_ref())
    }
    pub fn ordered(&self) -> Vec<Source> {
        self.state.lock().unwrap().sources.clone()
    }
    fn move_back(&self, base: &Url) -> Result<(), Event> {
        let mut st = self.state.lock().unwrap();
        if let Some(i) = st.sources.iter().position(|s| &s.base == base) {
            let mut s = st.sources.remove(i);
            s.failures += 1;
            st.sources.push(s);
        }
        self.save(&st)
    }
    /// 取得に失敗した取得先を後ろへ。
    pub fn report_failure(&self, base: &Url) -> Result<(), Event> {
        self.move_back(base)
    }
    /// 取得した中身が検証に通らなかった取得先を後ろへ。
    pub fn report_bad_content(&self, base: &Url) -> Result<(), Event> {
        self.move_back(base)
    }
    /// 取得が成った取得先の `last_checked` と、種類ごとの最後の確かめ。
    pub fn mark_checked(&self, base: &Url, kind: CheckKind) -> Result<(), Event> {
        let now = core_common::clock::now();
        let mut st = self.state.lock().unwrap();
        if let Some(s) = st.sources.iter_mut().find(|s| &s.base == base) {
            s.last_checked = Some(now);
        }
        match kind {
            CheckKind::Ref => st.last_ref_check = Some(now),
            CheckKind::Update => st.last_update_check = Some(now),
        }
        self.save(&st)
    }
    pub fn last_checked(&self, kind: CheckKind) -> Option<Rfc3339> {
        let st = self.state.lock().unwrap();
        match kind {
            CheckKind::Ref => st.last_ref_check,
            CheckKind::Update => st.last_update_check,
        }
    }
    /// 24時間以内に済んでいれば飛ばす（第1章 7）。
    pub fn checked_within(&self, kind: CheckKind, within: time::Duration) -> bool {
        self.last_checked(kind)
            .map(|t| core_common::clock::now() - t < within)
            .unwrap_or(false)
    }
}
