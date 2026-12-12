// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-025：設定（第10章 10、第1章 10.8）。`settings.json`（`nrsd.settings/1`）。読み書きは B-024 の読み口・書き口
//! （段1設計 17：新しい版の上には書かない、読めない物は `.bad` に退ける、移行の失敗の後は書かない）。

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use core_common::error::{Category, Event};
use core_common::ids::DeviceId;
use serde_json::Value;

use crate::paths::Paths;
use crate::schema::Schema;
use crate::Rfc3339;

pub const SCHEMA: &str = "nrsd.settings/1";
const NAME: &str = "nrsd.settings";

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

/// 端末の番号を返す口（段1設計 決め56）。鍵保管が読めない間は誤りを返し、設定はその間書かない。
pub type DeviceSource = Arc<dyn Fn() -> Result<DeviceId, Event> + Send + Sync>;

pub struct Settings {
    paths: Paths,
    device: DeviceSource,
    schema: Arc<Schema>,
    entries: Mutex<BTreeMap<String, SettingEntry>>,
}

impl Settings {
    /// 決まった端末の番号で開く（`open_with` を値を返す口で包む）。
    pub fn open(paths: Paths, device: DeviceId, schema: Arc<Schema>) -> Settings {
        Settings::open_with(paths, Arc::new(move || Ok(device)), schema)
    }
    /// 読めなければ（`.bad` に退いた）STO-010 を記録して空で続ける（既定で動く）。新しい版は読めるだけ読み、書き口が断る。
    /// 端末の番号は書く時に `device` から取る（決め56）。
    pub fn open_with(paths: Paths, device: DeviceSource, schema: Arc<Schema>) -> Settings {
        let path = paths.data_dir().join("settings.json");
        let entries = match schema.read_record(&path, NAME) {
            Ok(Some(r)) => match r.value.get("entries").cloned().map(serde_json::from_value) {
                Some(Ok(e)) => e,
                _ => {
                    tracing::warn!(
                        error_number = "STO-010",
                        newer = r.newer,
                        "cannot read an item of settings.json"
                    );
                    BTreeMap::new()
                }
            },
            Ok(None) => BTreeMap::new(),
            Err(e) => {
                tracing::warn!(error_number = "STO-010", cause = %e.number_text(), "settings.json");
                BTreeMap::new()
            }
        };
        Settings {
            paths,
            device,
            schema,
            entries: Mutex::new(entries),
        }
    }
    fn save(&self, entries: &BTreeMap<String, SettingEntry>) -> Result<(), Event> {
        let f = File {
            schema: SCHEMA.to_string(),
            entries: entries.clone(),
        };
        let value = serde_json::to_value(&f).map_err(|_| Event::new(Category::STO, 2))?;
        self.schema
            .write_record(&self.paths.data_dir().join("settings.json"), SCHEMA, &value)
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
    /// `updated_at` と `device` を付けて保存。保存が通ってから記憶を変える（断られた時に食い違わない）。
    /// 端末の番号は項目の錠の前に口から取り、取れなければ書かずにその誤りを返す（段1設計 決め56、段2設計 SC1）。
    pub fn set(&self, key: &str, value: Value) -> Result<(), Event> {
        let device = (self.device)()?;
        let mut entries = self.entries.lock().unwrap();
        let mut next = entries.clone();
        next.insert(
            key.to_string(),
            SettingEntry {
                value,
                updated_at: core_common::clock::now(),
                device,
            },
        );
        self.save(&next)?;
        *entries = next;
        Ok(())
    }
    pub fn is_device_scoped(key: &str) -> bool {
        crate::defaults::is_device_scoped(key)
    }
    /// 端末に依らない項目は新しい方（第10章 10）。端末ごとの項目は今の端末のものを残す。戻りは採った数。
    pub fn merge_remote(&self, remote: BTreeMap<String, SettingEntry>) -> Result<u32, Event> {
        let mut entries = self.entries.lock().unwrap();
        let mut next = entries.clone();
        let mut taken = 0;
        for (k, e) in remote {
            if Settings::is_device_scoped(&k) {
                continue;
            }
            let newer = next
                .get(&k)
                .map(|l| e.updated_at > l.updated_at)
                .unwrap_or(true);
            if newer {
                next.insert(k, e);
                taken += 1;
            }
        }
        if taken > 0 {
            self.save(&next)?;
            *entries = next;
        }
        Ok(taken)
    }
    /// 端末に依らない項目を相手の物で置き換える（新しい端末と、違う個人のルートの控えでの置き換えの取り込み。
    /// 段1設計 決め50）。相手に無い端末に依らない項目は消し、端末ごとの項目は今の端末のものを残す。戻りは採った数。
    pub fn adopt_remote(&self, remote: BTreeMap<String, SettingEntry>) -> Result<u32, Event> {
        let mut entries = self.entries.lock().unwrap();
        let mut next: BTreeMap<String, SettingEntry> = entries
            .iter()
            .filter(|(k, _)| Settings::is_device_scoped(k))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let mut taken = 0;
        for (k, e) in remote {
            if Settings::is_device_scoped(&k) {
                continue;
            }
            next.insert(k, e);
            taken += 1;
        }
        self.save(&next)?;
        *entries = next;
        Ok(taken)
    }
    pub fn all(&self) -> BTreeMap<String, SettingEntry> {
        self.entries.lock().unwrap().clone()
    }
}
