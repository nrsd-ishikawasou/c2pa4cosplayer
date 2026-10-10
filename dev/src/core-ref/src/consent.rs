// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-223：同意の記録（第12章 3.1、DD-12-3）。`consent.json`。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_common::error::Event;
use core_store::schema::Schema;
use serde::{Deserialize, Serialize};

use crate::bundle::Terms;
use crate::r#ref;
use crate::store::Store;

pub const SCHEMA: &str = "nrsd.consent/1";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsentState {
    pub version: Option<String>,
    pub at: Option<String>,
    pub declined: bool,
    pub language: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub consented: String,
    pub current: String,
    pub effective_date: String,
}

pub struct Consent {
    path: PathBuf,
    schema: Arc<Schema>,
}

impl Consent {
    pub fn open(data_dir: &Path, schema: Arc<Schema>) -> Consent {
        Consent {
            path: data_dir.join("consent.json"),
            schema,
        }
    }
    pub fn consent_state(&self) -> ConsentState {
        std::fs::read_to_string(&self.path)
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .filter(|v| self.schema.validate(SCHEMA, v).is_ok())
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default()
    }
    /// 同意（または拒否）を記録する。NRSD には送らない。
    pub fn consent(&self, state: &ConsentState) -> Result<(), Event> {
        let mut v = serde_json::to_value(state).map_err(|_| r#ref(10))?;
        v["schema"] = serde_json::Value::String(SCHEMA.into());
        self.schema.validate(SCHEMA, &v).map_err(|_| r#ref(10))?;
        core_common::atomic::replace_file(
            &self.path,
            &serde_json::to_vec_pretty(&v).map_err(|_| r#ref(10))?,
        )
        .map_err(|_| r#ref(10))
    }
    /// 今の規約（手元の包みの `terms.json`）。
    pub fn terms_current(&self, store: &Store) -> Option<Terms> {
        store.current().and_then(|b| b.terms())
    }
    /// 同意した版と今の版が違えばその差。
    pub fn terms_changed_since(&self, consented: &str, store: &Store) -> Option<Change> {
        let t = self.terms_current(store)?;
        (t.version != consented).then_some(Change {
            consented: consented.to_string(),
            current: t.version,
            effective_date: t.effective_date,
        })
    }
    /// 参照情報の取得に要る同意があるか（今の規約の版に同意し、拒否していない）。
    pub fn is_consented(&self, store: &Store) -> bool {
        let s = self.consent_state();
        if s.declined {
            return false;
        }
        let Some(v) = s.version else { return false };
        match self.terms_current(store) {
            Some(t) => t.version == v,
            None => true,
        }
    }
}
