// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-081：入力の下書き `identity/draft.json`（`nrsd.identity_draft/1`。第2章 2.1「途中でやめても」）。

use std::path::{Path, PathBuf};

use core_common::error::Event;

use crate::aut;
use crate::validator::IdentityInput;

pub const SCHEMA: &str = "nrsd.identity_draft/1";

#[derive(serde::Serialize, serde::Deserialize)]
struct File {
    schema: String,
    #[serde(flatten)]
    input: IdentityInput,
}

#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Draft;

impl Draft {
    fn path(data_dir: &Path) -> PathBuf {
        data_dir.join("identity").join("draft.json")
    }
    pub fn draft_save(data_dir: &Path, input: &IdentityInput) -> Result<(), Event> {
        let p = Self::path(data_dir);
        std::fs::create_dir_all(p.parent().unwrap()).map_err(|_| aut(1))?;
        let f = File {
            schema: SCHEMA.to_string(),
            input: input.clone(),
        };
        core_common::atomic::replace_file(&p, &serde_json::to_vec_pretty(&f).map_err(|_| aut(1))?)
            .map_err(|_| aut(1))
    }
    pub fn draft_load(data_dir: &Path) -> Option<IdentityInput> {
        let s = std::fs::read_to_string(Self::path(data_dir)).ok()?;
        serde_json::from_str::<File>(&s).ok().map(|f| f.input)
    }
    /// 署名の情報ができたら消す。
    pub fn draft_clear(data_dir: &Path) {
        let _ = std::fs::remove_file(Self::path(data_dir));
    }
}
