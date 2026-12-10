// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 運営者の PC の設定（段1設計 11）：データの場所（第1章 9.1 の規則で識別子の下）の `operator.json`。

use std::path::PathBuf;

use core_common::error::Event;
use serde::{Deserialize, Serialize};

use crate::{r#ref, IDENTIFIER};

/// 主・予備のハードウェアトークン。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum TokenChoice {
    #[default]
    Primary,
    Backup,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct OperatorConfig {
    /// 公開リポジトリの手元の写し。
    pub clone: Option<PathBuf>,
    #[serde(default)]
    pub token: TokenChoice,
    /// トークンの製造番号（主、予備）。無ければ最初に見つかった物を使う。
    #[serde(default)]
    pub token_serial: [Option<u32>; 2],
    /// 更新の電子署名の鍵のファイル（合言葉で暗号化。M-02 の PC）。
    pub update_key: Option<PathBuf>,
    /// TUF の root・targets・release の鍵のファイル（同じ形。M-02 の PC）。
    pub offline_key: Option<PathBuf>,
    /// snapshot・timestamp の鍵のファイル（`tuf-online`。手元では試験だけ）。
    pub online_key: Option<PathBuf>,
}

impl OperatorConfig {
    /// `NRSD_OPERATOR_HOME` があればそれ、無ければ OS ごとの app_local_data_dir の下の識別子。
    pub fn data_dir() -> PathBuf {
        if let Ok(p) = std::env::var("NRSD_OPERATOR_HOME") {
            return PathBuf::from(p);
        }
        let home = std::env::var("HOME").map(PathBuf::from).unwrap_or_default();
        let base = if cfg!(target_os = "windows") {
            std::env::var("LOCALAPPDATA")
                .map(PathBuf::from)
                .unwrap_or(home)
        } else if cfg!(target_os = "macos") {
            home.join("Library").join("Application Support")
        } else {
            std::env::var("XDG_DATA_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|_| home.join(".local").join("share"))
        };
        base.join(IDENTIFIER)
    }

    pub fn path() -> PathBuf {
        Self::data_dir().join("operator.json")
    }

    /// 無ければ初期値。
    pub fn load() -> OperatorConfig {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), Event> {
        let p = Self::path();
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|_| r#ref(14))?;
        }
        let bytes = serde_json::to_vec_pretty(self).map_err(|_| r#ref(14))?;
        core_common::atomic::replace_file(&p, &bytes).map_err(|_| r#ref(14))
    }

    pub fn clone_dir(&self) -> Result<PathBuf, Event> {
        self.clone.clone().ok_or_else(|| r#ref(14))
    }
}
