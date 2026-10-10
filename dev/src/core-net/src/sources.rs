// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-041：取得先の並び（第1章 4.2）。`state/fetch-state.json`（`nrsd.fetch_state/1`）。

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use core_common::error::{Category, Event};
use time::OffsetDateTime;
use url::Url;

use crate::Rfc3339;

pub const SCHEMA: &str = "nrsd.fetch_state/1";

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
pub struct FetchState {
    pub schema: String,
    pub sources: Vec<Source>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub last_ref_check: Option<Rfc3339>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub last_update_check: Option<Rfc3339>,
}

pub struct Sources {
    path: PathBuf,
    state: Mutex<FetchState>,
}

fn sto(n: u16) -> Event {
    Event::new(Category::STO, n)
}

impl Sources {
    /// `defaults` は呼ぶ側（core-ref）の初期の並び。ファイルがあればその並びが勝ち、無い取得先は後ろに足す。
    pub fn open(state_dir: &Path, defaults: &[Url]) -> Sources {
        let path = state_dir.join("fetch-state.json");
        let mut state: FetchState = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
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
            state: Mutex::new(state),
        }
    }
    fn save(&self, st: &FetchState) -> Result<(), Event> {
        if let Some(p) = self.path.parent() {
            std::fs::create_dir_all(p).map_err(|_| sto(6))?;
        }
        core_common::atomic::replace_file(
            &self.path,
            &serde_json::to_vec_pretty(st).map_err(|_| sto(2))?,
        )
        .map_err(|_| sto(6))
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
        let now = OffsetDateTime::now_utc();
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
            .map(|t| OffsetDateTime::now_utc() - t < within)
            .unwrap_or(false)
    }
}
