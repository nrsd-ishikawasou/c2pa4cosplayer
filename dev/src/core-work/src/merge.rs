// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-151：別の端末・控えとの揃え（第4章 8.2。段1設計 16）。

use core_common::error::Event;
use uuid::Uuid;

use crate::model::*;
use crate::sessions::Sessions;
use crate::templates::Templates;
use crate::{now, rfc3339};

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
            // 書き出し先は端末の場所：この端末の値を保ち（無ければ無し）、比べにも入れない（段1設計 決め48、
            // 段2設計 項27・WA14。相手の場所をこの端末で範囲に足さない）
            let local = sessions.load(&rs.id);
            rs.dest = local.as_ref().ok().and_then(|l| l.dest.clone());
            match local {
                Err(_) => {
                    sessions.put_raw(&mut rs)?;
                    report.adopted.push(rs.id);
                }
                Ok(local) => {
                    if rs.save_seq > local.save_seq {
                        sessions.keep_local(&local.id, local.save_seq)?;
                        sessions.put_raw(&mut rs)?;
                        report.adopted.push(rs.id);
                    } else if rs.save_seq < local.save_seq || same_session(&rs, &local) {
                        report.kept.push(rs.id);
                    } else {
                        // 同じ連番で中身が違う：相手を控えの版として残す（段1設計 決め23）。
                        sessions.keep_remote(&local.id, &rs)?;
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
            m.remove("dest");
        }
        (v, s.photos.clone())
    };
    strip(a) == strip(b)
}

impl Templates {
    /// 版を上げずにそのまま置く（揃え。書き口が形を確かめる。段1設計 決め19）。
    pub(crate) fn put_raw(&self, t: &Template) -> Result<(), Event> {
        self.write_json(
            &self.dir_of(&t.id).join("template.json"),
            SCHEMA_TEMPLATE,
            t,
        )
    }
    /// 古い方を版の控えに（`versions/<版>.json`）。
    pub(crate) fn keep_version(&self, t: &Template) -> Result<(), Event> {
        self.write_json(
            &self
                .dir_of(&t.id)
                .join("versions")
                .join(format!("{}.json", t.version)),
            SCHEMA_TEMPLATE,
            t,
        )
    }
}
