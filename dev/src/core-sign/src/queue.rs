// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 書き出しの待ち行列と一時の名前（`state/export-queue.json`。第3章 9。段1設計 14）。

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use core_common::error::Event;
use core_store::paths::Paths;
use core_work::PresetId;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::model::SCHEMA_EXPORT_QUEUE;
use crate::sto;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueueItem {
    pub session: Uuid,
    pub preset: PresetId,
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
}

impl ExportQueue {
    pub fn new(paths: &Paths) -> ExportQueue {
        ExportQueue {
            path: paths.state_dir().join("export-queue.json"),
            lock: Mutex::new(()),
        }
    }

    pub fn load(&self) -> QueueFile {
        std::fs::read_to_string(&self.path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    fn save(&self, f: &QueueFile) -> Result<(), Event> {
        if let Some(p) = self.path.parent() {
            std::fs::create_dir_all(p).map_err(|_| sto(6))?;
        }
        core_store::atomic::atomic_write(&self.path, &serde_json::to_vec_pretty(f).expect("queue"))
            .map_err(|_| sto(6))
    }

    fn update(&self, f: impl FnOnce(&mut QueueFile)) -> Result<(), Event> {
        let _g = self.lock.lock().unwrap();
        let mut q = self.load();
        f(&mut q);
        self.save(&q)
    }

    pub fn push(&self, session: Uuid, preset: PresetId) -> Result<(), Event> {
        self.update(|q| {
            if !q
                .items
                .iter()
                .any(|i| i.session == session && i.preset == preset)
            {
                q.items.push(QueueItem { session, preset });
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
