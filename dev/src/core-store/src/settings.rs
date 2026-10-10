// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-025：設定（第10章 10、第1章 10.8）。`settings.json`（`nrsd.settings/1`）。

use std::collections::BTreeMap;
use std::sync::Mutex;

use core_common::error::{Category, Event};
use core_common::ids::DeviceId;
use serde_json::Value;
use time::OffsetDateTime;

use crate::paths::Paths;
use crate::Rfc3339;

pub const SCHEMA: &str = "nrsd.settings/1";

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SettingEntry {
    pub value: Value,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: Rfc3339,
    pub device: DeviceId,
}

#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
struct File {
    schema: String,
    entries: BTreeMap<String, SettingEntry>,
}

pub struct Settings {
    paths: Paths,
    device: DeviceId,
    entries: Mutex<BTreeMap<String, SettingEntry>>,
}

impl Settings {
    /// 読めなければ STO-010 を記録して空で続ける（既定で動く）。
    pub fn open(paths: Paths, device: DeviceId) -> Settings {
        let path = paths.data_dir().join("settings.json");
        let entries = match std::fs::read_to_string(&path) {
            Ok(s) => match serde_json::from_str::<File>(&s) {
                Ok(f) => f.entries,
                Err(e) => {
                    tracing::warn!(error_number = "STO-010", error = %e, "settings.json");
                    BTreeMap::new()
                }
            },
            Err(_) => BTreeMap::new(),
        };
        Settings {
            paths,
            device,
            entries: Mutex::new(entries),
        }
    }
    fn save(&self, entries: &BTreeMap<String, SettingEntry>) -> Result<(), Event> {
        let f = File {
            schema: SCHEMA.to_string(),
            entries: entries.clone(),
        };
        let bytes = serde_json::to_vec_pretty(&f).map_err(|_| Event::new(Category::STO, 2))?;
        crate::atomic::atomic_write(&self.paths.data_dir().join("settings.json"), &bytes)
            .map_err(|_| Event::new(Category::STO, 6))
    }
    /// 無ければ既定（`defaults`）。
    pub fn get(&self, key: &str) -> Option<Value> {
        self.entries
            .lock()
            .unwrap()
            .get(key)
            .map(|e| e.value.clone())
            .or_else(|| crate::defaults::default_for(key))
    }
    /// `updated_at` と `device` を付けて保存。
    pub fn set(&self, key: &str, value: Value) -> Result<(), Event> {
        let mut entries = self.entries.lock().unwrap();
        entries.insert(
            key.to_string(),
            SettingEntry {
                value,
                updated_at: OffsetDateTime::now_utc(),
                device: self.device,
            },
        );
        self.save(&entries)
    }
    pub fn is_device_scoped(key: &str) -> bool {
        crate::defaults::is_device_scoped(key)
    }
    /// 端末に依らない項目は新しい方（第10章 10）。端末ごとの項目は今の端末のものを残す。戻りは採った数。
    pub fn merge_remote(&self, remote: BTreeMap<String, SettingEntry>) -> Result<u32, Event> {
        let mut entries = self.entries.lock().unwrap();
        let mut taken = 0;
        for (k, e) in remote {
            if Settings::is_device_scoped(&k) {
                continue;
            }
            let newer = entries
                .get(&k)
                .map(|l| e.updated_at > l.updated_at)
                .unwrap_or(true);
            if newer {
                entries.insert(k, e);
                taken += 1;
            }
        }
        if taken > 0 {
            self.save(&entries)?;
        }
        Ok(taken)
    }
    pub fn all(&self) -> BTreeMap<String, SettingEntry> {
        self.entries.lock().unwrap().clone()
    }
}
