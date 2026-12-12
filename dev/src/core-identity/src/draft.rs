// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-081：入力の下書き `identity/draft.json`（`nrsd.identity_draft/1`。第2章 2.1「途中でやめても」）。
//! 記録の読み口・書き口を通す（段1設計 決め13）ため、`IdentityStore` の口にする（段2設計の内側2）。

use std::path::PathBuf;

use core_common::error::Event;

use crate::identity::IdentityStore;
use crate::validator::IdentityInput;

pub(crate) const SCHEMA: &str = "nrsd.identity_draft/1";

#[derive(serde::Serialize, serde::Deserialize)]
struct File {
    schema: String,
    #[serde(flatten)]
    input: IdentityInput,
}

impl IdentityStore {
    fn draft_path(&self) -> PathBuf {
        self.dir().join("draft.json")
    }
    /// 下書きを置く。読み取り専用の間は STO-013、書けなければ STO-006。
    pub fn draft_save(&self, input: &IdentityInput) -> Result<(), Event> {
        self.write_rec(
            &self.draft_path(),
            SCHEMA,
            &File {
                schema: SCHEMA.to_string(),
                input: input.clone(),
            },
        )
    }
    /// 下書き。無い・読めない（`.bad` に退けた）時は None。
    pub fn draft_load(&self) -> Option<IdentityInput> {
        self.read_rec::<File>(&self.draft_path(), SCHEMA)
            .map(|f| f.input)
    }
    /// 署名の情報ができたら消す。
    pub fn draft_clear(&self) {
        if let Err(e) = std::fs::remove_file(self.draft_path()) {
            if e.kind() != std::io::ErrorKind::NotFound {
                tracing::warn!(error = %e, "cannot remove the draft");
            }
        }
    }
}
