// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 書き出しの待ち行列と一時の名前（`state/export-queue.json`。第3章 9。段1設計 14）。

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use core_common::error::Event;
use core_store::paths::Paths;
use core_store::schema::Schema;
use core_work::PresetId;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::model::SCHEMA_EXPORT_QUEUE;
use crate::sto;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueueItem {
    pub session: Uuid,
    pub preset: PresetId,
    /// 一括処理の ID（書き出しを始めた端末が1回ごとに作る。再開は同じ ID。段1設計 決め30）。古い行には無い。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch_id: Option<Uuid>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueueFile {
    pub schema: String,
    #[serde(default)]
    pub items: Vec<QueueItem>,
    /// 一時の名前（絶対パス）。作る前に書く。
    #[serde(default)]
    pub temps: Vec<String>,
}

impl Default for QueueFile {
    fn default() -> Self {
        QueueFile {
            schema: SCHEMA_EXPORT_QUEUE.to_string(),
            items: Vec::new(),
            temps: Vec::new(),
        }
    }
}

pub struct ExportQueue {
    path: PathBuf,
    lock: Mutex<()>,
    /// 記録の読み口・書き口（B-024。段1設計 決め29）。
    schema: Arc<Schema>,
}

impl ExportQueue {
    pub fn new(paths: &Paths, schema: Arc<Schema>) -> ExportQueue {
        ExportQueue {
            path: paths.state_dir().join("export-queue.json"),
            lock: Mutex::new(()),
            schema,
        }
    }

    /// 読めない記録は読み口が `.bad` に退け（STO-002）、空の待ち行列として続ける。
    pub fn load(&self) -> QueueFile {
        match self.schema.read_record(&self.path, "nrsd.export_queue") {
            Ok(Some(r)) => serde_json::from_value(r.value).unwrap_or_default(),
            _ => QueueFile::default(),
        }
    }

    fn save(&self, f: &QueueFile) -> Result<(), Event> {
        if let Some(p) = self.path.parent() {
            std::fs::create_dir_all(p).map_err(|_| sto(6))?;
        }
        let value = serde_json::to_value(f).map_err(|_| sto(6))?;
        self.schema
            .write_record(&self.path, SCHEMA_EXPORT_QUEUE, &value)
    }

    fn update(&self, f: impl FnOnce(&mut QueueFile)) -> Result<(), Event> {
        let _g = self.lock.lock().unwrap();
        let mut q = self.load();
        f(&mut q);
        self.save(&q)
    }

    pub fn push(&self, session: Uuid, preset: PresetId, batch_id: Uuid) -> Result<(), Event> {
        self.update(|q| {
            if !q
                .items
                .iter()
                .any(|i| i.session == session && i.preset == preset)
            {
                q.items.push(QueueItem {
                    session,
                    preset,
                    batch_id: Some(batch_id),
                });
            }
        })
    }

    pub fn pop_next(&self) -> Result<Option<QueueItem>, Event> {
        let _g = self.lock.lock().unwrap();
        let mut q = self.load();
        if q.items.is_empty() {
            return Ok(None);
        }
        let item = q.items.remove(0);
        self.save(&q)?;
        Ok(Some(item))
    }

    pub fn items(&self) -> Vec<QueueItem> {
        self.load().items
    }

    pub fn add_temp(&self, temp: &Path) -> Result<(), Event> {
        let s = temp.to_string_lossy().to_string();
        self.update(|q| {
            if !q.temps.contains(&s) {
                q.temps.push(s);
            }
        })
    }

    pub fn remove_temp(&self, temp: &Path) -> Result<(), Event> {
        let s = temp.to_string_lossy().to_string();
        self.update(|q| q.temps.retain(|t| *t != s))
    }

    pub fn temps(&self) -> Vec<PathBuf> {
        self.load().temps.into_iter().map(PathBuf::from).collect()
    }
}
