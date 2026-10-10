// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-151：別の端末・控えとの揃え（第4章 8.2。段1設計 16）。

use core_common::error::Event;
use uuid::Uuid;

use crate::model::*;
use crate::sessions::Sessions;
use crate::templates::Templates;
use crate::{now, rfc3339, sto};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MergeReport {
    /// 相手の方を採った（古い方は控えに）。
    pub adopted: Vec<Uuid>,
    /// 手元を残した。
    pub kept: Vec<Uuid>,
    /// 両方を残した。
    pub both: Vec<Uuid>,
}

pub struct Merge;

impl Merge {
    pub fn merge_remote(
        templates: &Templates,
        sessions: &Sessions,
        remote_templates: Vec<Template>,
        remote_sessions: Vec<Session>,
    ) -> Result<MergeReport, Event> {
        let mut report = MergeReport::default();
        for rt in remote_templates {
            match templates.load(&rt.id) {
                Err(_) => {
                    templates.put_raw(&rt)?;
                    report.adopted.push(rt.id);
                }
                Ok(local) => {
                    if rt.version > local.version {
                        templates.keep_version(&local)?;
                        templates.put_raw(&rt)?;
                        report.adopted.push(rt.id);
                    } else if rt.version < local.version
                        || serde_json::to_value(&rt).ok() == serde_json::to_value(&local).ok()
                    {
                        report.kept.push(rt.id);
                    } else {
                        let mut copy = rt.clone();
                        copy.id = Uuid::now_v7();
                        copy.name = format!("{}（取り込み）", rt.name);
                        copy.version = 1;
                        copy.created_at = rfc3339(now());
                        copy.updated_at = copy.created_at.clone();
                        templates.put_raw(&copy)?;
                        report.both.push(rt.id);
                    }
                }
            }
        }
        for mut rs in remote_sessions {
            match sessions.open(&rs.id) {
                Err(_) => {
                    sessions.put_raw(&mut rs)?;
                    report.adopted.push(rs.id);
                }
                Ok(mut local) => {
                    if rs.save_seq > local.save_seq {
                        sessions.keep_version(&local)?;
                        sessions.put_raw(&mut rs)?;
                        report.adopted.push(rs.id);
                    } else if rs.save_seq < local.save_seq || same_session(&rs, &local) {
                        report.kept.push(rs.id);
                    } else {
                        // 同じ連番で中身が違う：相手を控えの版として残す。
                        sessions.keep_remote_version(&mut local, &rs)?;
                        report.both.push(rs.id);
                    }
                }
            }
        }
        Ok(report)
    }
}

fn same_session(a: &Session, b: &Session) -> bool {
    let strip = |s: &Session| {
        let mut v = serde_json::to_value(s).unwrap_or_default();
        if let Some(m) = v.as_object_mut() {
            m.remove("updated_at");
        }
        (v, s.photos.clone())
    };
    strip(a) == strip(b)
}

impl Templates {
    /// 版を上げずにそのまま置く（揃え）。
    pub(crate) fn put_raw(&self, t: &Template) -> Result<(), Event> {
        let v = serde_json::to_value(t).map_err(|_| sto(2))?;
        let bytes = serde_json::to_vec_pretty(&v).expect("json");
        let dir = self.dir_of(&t.id);
        std::fs::create_dir_all(&dir).map_err(|_| sto(6))?;
        core_store::atomic::atomic_write(&dir.join("template.json"), &bytes).map_err(|_| sto(6))
    }
    /// 古い方を版の控えに（`versions/<版>.json`）。
    pub(crate) fn keep_version(&self, t: &Template) -> Result<(), Event> {
        let dir = self.dir_of(&t.id).join("versions");
        std::fs::create_dir_all(&dir).map_err(|_| sto(6))?;
        let bytes = serde_json::to_vec_pretty(t).expect("json");
        core_store::atomic::atomic_write(&dir.join(format!("{}.json", t.version)), &bytes)
            .map_err(|_| sto(6))
    }
}

impl Sessions {
    pub(crate) fn put_raw(&self, s: &mut Session) -> Result<(), Event> {
        let seq = s.save_seq;
        self.save(s)?;
        s.save_seq = seq;
        let v = serde_json::to_value(&*s).map_err(|_| sto(2))?;
        core_store::atomic::atomic_write(
            &self.dir_of(&s.id).join("work.json"),
            &serde_json::to_vec_pretty(&v).expect("json"),
        )
        .map_err(|_| sto(6))
    }
    pub(crate) fn keep_version(&self, s: &Session) -> Result<(), Event> {
        let dir = self.dir_of(&s.id).join("versions");
        std::fs::create_dir_all(&dir).map_err(|_| sto(6))?;
        let bytes = serde_json::to_vec_pretty(s).expect("json");
        core_store::atomic::atomic_write(&dir.join(format!("{}.json", s.save_seq)), &bytes)
            .map_err(|_| sto(6))
    }
    pub(crate) fn keep_remote_version(
        &self,
        local: &mut Session,
        remote: &Session,
    ) -> Result<(), Event> {
        let dir = self.dir_of(&local.id).join("versions");
        std::fs::create_dir_all(&dir).map_err(|_| sto(6))?;
        let bytes = serde_json::to_vec_pretty(remote).expect("json");
        core_store::atomic::atomic_write(
            &dir.join(format!("{}-remote.json", remote.save_seq)),
            &bytes,
        )
        .map_err(|_| sto(6))
    }
}
