// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 知らせの集約（第10章 3.7、B-291。段1設計 12）。

use std::sync::Arc;

use core_backup::scheduler::Scheduler as BackupScheduler;
use core_case::cases::Cases;
use core_case::model::StatusKind;
use core_guidance::deadlines::{
    AlarmKind, DeadlineDue, DeadlineEvent, Deadlines, StandardCalendar, Trigger,
};
use core_identity::identity::ExpiryStatus;
use serde::{Deserialize, Serialize};

use crate::updater::Updater;
use crate::{keys, App};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct NoticeItem {
    pub id: String,
    pub kind: String,
    /// 文言の鍵（画面が文を当てる）。
    pub key: String,
    pub date: Option<String>,
    pub number: Option<String>,
    #[cfg_attr(feature = "bindings", specta(type = core_common::specta::Unknown))]
    pub detail: serde_json::Value,
    pub read: bool,
}

pub struct Notices;

impl Notices {
    pub fn read_ids(app: &App) -> Vec<String> {
        app.settings
            .get(keys::NOTICES_READ)
            .and_then(|v| v.as_array().cloned())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.get("id").and_then(|i| i.as_str()).map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn mark_read(app: &App, id: &str) -> Result<(), core_common::error::Event> {
        let mut arr = app
            .settings
            .get(keys::NOTICES_READ)
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default();
        if !arr
            .iter()
            .any(|x| x.get("id").and_then(|i| i.as_str()) == Some(id))
        {
            arr.push(serde_json::json!({"id": id, "read_at": crate::rfc3339(crate::now())}));
        }
        app.settings
            .set(keys::NOTICES_READ, serde_json::Value::Array(arr))
    }

    /// 申立て済みの事件の期限（第7章 6.3）。
    pub fn deadlines(app: &Arc<App>) -> Vec<DeadlineDue> {
        Self::deadlines_for(app, None)
    }

    /// 1つの事件（`Some`）か全部（`None`）。
    pub fn deadlines_for(app: &Arc<App>, only: Option<&str>) -> Vec<DeadlineDue> {
        let Ok(bundle) = app.bundle() else {
            return Vec::new();
        };
        let rules = bundle.deadlines();
        let holidays = bundle.holidays();
        let env = app.case_env();
        let cases = Cases::new(&env);
        let mut events = Vec::new();
        for id in cases.ids() {
            if only.is_some_and(|o| o != id) {
                continue;
            }
            let Ok(v) = cases.case(&id) else {
                continue;
            };
            if v.withdrawn {
                continue;
            }
            for s in &v.status {
                let (trigger, country, venue_kind): (Trigger, Option<String>, Option<&str>) =
                    match s.row.kind {
                        StatusKind::Filed => (Trigger::Filed, None, None),
                        StatusKind::Response => (Trigger::Response, None, None),
                        _ => continue,
                    };
                let venue = s.row.filing.as_ref().map(|f| f.venue.clone());
                let (country, venue_kind) = match venue {
                    Some(vn) => {
                        let kind = if vn.starts_with("rdap:") {
                            "hosting"
                        } else {
                            "platform"
                        };
                        (
                            country.unwrap_or_else(|| {
                                v.case
                                    .whois
                                    .as_ref()
                                    .and_then(|w| w.icp.as_ref().map(|_| "CN".to_string()))
                                    .unwrap_or_else(|| "JP".to_string())
                            }),
                            venue_kind.unwrap_or(kind).to_string(),
                        )
                    }
                    None => ("JP".to_string(), "*".to_string()),
                };
                let Some(at) = s.row.at.get(..10).and_then(|d| {
                    time::Date::parse(d, &time::format_description::well_known::Iso8601::DATE).ok()
                }) else {
                    continue;
                };
                events.push(DeadlineEvent {
                    trigger,
                    at,
                    country,
                    venue_kind,
                });
            }
        }
        Deadlines::deadlines(&events, &rules, &holidays, &StandardCalendar)
    }

    pub fn deadline_alarms(app: &Arc<App>) -> Vec<(DeadlineDue, AlarmKind)> {
        Deadlines::alarms_due(crate::today(), &Self::deadlines(app))
    }

    /// 第10章 3.7 の全部を1つの一覧に。
    pub fn all(app: &Arc<App>) -> Vec<NoticeItem> {
        let read = Self::read_ids(app);
        let mut out: Vec<NoticeItem> = Vec::new();
        let mut push = |id: String,
                        kind: &str,
                        key: &str,
                        date: Option<String>,
                        number: Option<String>,
                        detail: serde_json::Value| {
            let is_read = read.contains(&id);
            out.push(NoticeItem {
                id,
                kind: kind.into(),
                key: key.into(),
                date,
                number,
                detail,
                read: is_read,
            });
        };
        // 規約の変更
        if let Some(v) = app.consent.consent_state().version {
            if let Some(c) = app.consent.terms_changed_since(&v, &app.ref_store) {
                push(
                    format!("terms:{}", c.current),
                    "terms",
                    "notice.terms_changed",
                    Some(c.effective_date.clone()),
                    None,
                    serde_json::json!({"consented": c.consented, "current": c.current}),
                );
            }
        }
        // 参照情報（お知らせ・訂正・期限切れ・VEX）
        if let Some(b) = app.ref_store.current() {
            for n in b.notices() {
                if n.expires
                    .as_deref()
                    .is_some_and(|e| e < crate::rfc3339(crate::now()).as_str())
                {
                    continue;
                }
                push(
                    format!("ref:{}", n.id),
                    &n.kind,
                    "notice.reference",
                    Some(n.date.clone()),
                    None,
                    serde_json::json!({"title": n.title, "body": n.body}),
                );
            }
            let v = b.version();
            for c in app.ref_store.corrections_since(v.saturating_sub(1)) {
                push(
                    format!("correction:{}:{}", c.since, c.file),
                    "correction",
                    "notice.reference_corrections",
                    None,
                    None,
                    serde_json::json!({"file": c.file, "since": c.since, "reason": c.reason}),
                );
            }
            if let Some(vex) = b.vex() {
                push(format!("vex:{v}"), "vex", "notice.vex", None, None, vex);
            }
        }
        if app.ref_store.reference_expired() {
            push(
                "ref-expired".into(),
                "reference",
                "notice.reference_expired",
                app.ref_store.reference_expiry(),
                Some("REF-004".into()),
                serde_json::Value::Null,
            );
        }
        // 更新
        if let Some(s) = Updater::new(app).staged() {
            push(
                format!("update:{}", s.version),
                "update",
                "notice.update_ready",
                None,
                None,
                serde_json::json!({"version": s.version}),
            );
        }
        // 控え
        let benv = app.backup_env();
        let days = BackupScheduler::new(&benv).unreachable_days(crate::now());
        if days >= core_backup::UNREACHABLE_NOTICE_DAYS {
            push(
                "backup-unreachable".into(),
                "backup",
                "notice.backup_unreachable",
                None,
                None,
                serde_json::json!({"days": days}),
            );
        }
        // 期限
        for (d, k) in Self::deadline_alarms(app) {
            push(
                format!("deadline:{}:{:?}", d.id, k),
                "deadline",
                match k {
                    AlarmKind::ThreeDaysBefore => "notice.deadline_3days",
                    AlarmKind::Today => "notice.deadline_today",
                },
                Some(d.due.to_string()),
                None,
                serde_json::json!({"id": d.id, "text": d.text}),
            );
        }
        // 空き
        if let Ok(free) = core_store::space::free_space(app.paths.data_dir()) {
            if free < crate::FREE_SPACE_NOTICE {
                push(
                    "free-space".into(),
                    "space",
                    "notice.free_space",
                    None,
                    Some("STO-031".into()),
                    serde_json::json!({"free": free}),
                );
            }
        }
        // 鍵の期限
        match app.identity.expiry_status() {
            ExpiryStatus::Warn19 => push(
                "root-19y".into(),
                "identity",
                "notice.root_19y",
                None,
                Some("AUT-011".into()),
                serde_json::Value::Null,
            ),
            ExpiryStatus::Stop20 => push(
                "root-20y".into(),
                "identity",
                "notice.root_20y",
                None,
                Some("AUT-010".into()),
                serde_json::Value::Null,
            ),
            ExpiryStatus::Ok => {}
        }
        // 時刻証明の待ち
        let pending = app.works.pending_timestamps_count();
        if pending > 0 {
            push(
                "pending-timestamps".into(),
                "timestamp",
                "notice.pending_timestamps",
                None,
                None,
                serde_json::json!({"count": pending}),
            );
        }
        out
    }
}
