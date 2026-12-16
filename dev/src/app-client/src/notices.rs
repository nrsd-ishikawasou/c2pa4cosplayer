// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 知らせの集約（第10章 3.7、B-291。段1設計 12）。

use std::sync::Arc;

use core_backup::scheduler::Scheduler as BackupScheduler;
use core_case::cases::Cases;
use core_guidance::deadlines::{Alarm, AlarmKind, DeadlineDue, Deadlines, StandardCalendar};
use core_identity::identity::ExpiryStatus;
use serde::{Deserialize, Serialize};

use crate::updater::Updater;
use crate::{keys, App};

/// VEX の1行（動いている版の区分。第11章 5.3。段1設計 決め60、段2設計 項7）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct VexRow {
    /// `cve`、無ければ `ids` の最初の `text`。
    pub id: String,
    pub title: String,
    pub status: VexStatus,
    /// 当たらない理由（`flags` の `label`、無ければ種類 `impact` の `threats` の `details`）。
    pub reason: Option<String>,
    /// 直した版（種類 `vendor_fix` の `remediations` の `details`）。
    pub fixed_in: Option<String>,
}

/// 動いている版の区分（OASIS CSAF 2.0 の 3.2.3.9 `product_status`）。葉が無い・どれにも無い時は `Unlisted`。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum VexStatus {
    Affected,
    NotAffected,
    Fixed,
    UnderInvestigation,
    Unlisted,
}

/// CSAF 2.0 の文書を、動いている版の行にする（第11章 5.3 の製品の木の名の付け方：`product_name` の枝
/// `c2pa4cosplayer` の下の、`product_version` の枝の名がアプリの版の字句の葉）。
pub fn vex_rows(doc: &serde_json::Value, app_version: &str) -> Vec<VexRow> {
    let pid = vex_product_id(doc.get("product_tree"), app_version);
    let Some(vulns) = doc.get("vulnerabilities").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let lists = |v: &serde_json::Value, name: &str| -> bool {
        let Some(p) = pid.as_deref() else {
            return false;
        };
        v.get("product_status")
            .and_then(|s| s.get(name))
            .and_then(|a| a.as_array())
            .is_some_and(|a| a.iter().any(|x| x.as_str() == Some(p)))
    };
    let mentions = |item: &serde_json::Value| -> bool {
        let Some(p) = pid.as_deref() else {
            return false;
        };
        item.get("product_ids")
            .and_then(|a| a.as_array())
            .is_some_and(|a| a.iter().any(|x| x.as_str() == Some(p)))
    };
    let text = |v: Option<&serde_json::Value>| v.and_then(|x| x.as_str()).map(String::from);
    vulns
        .iter()
        .map(|v| {
            let id = text(v.get("cve"))
                .or_else(|| text(v.get("ids")?.as_array()?.first()?.get("text")))
                .unwrap_or_default();
            let status = if lists(v, "known_affected")
                || lists(v, "first_affected")
                || lists(v, "last_affected")
            {
                VexStatus::Affected
            } else if lists(v, "known_not_affected") {
                VexStatus::NotAffected
            } else if lists(v, "fixed") || lists(v, "first_fixed") {
                VexStatus::Fixed
            } else if lists(v, "under_investigation") {
                VexStatus::UnderInvestigation
            } else {
                VexStatus::Unlisted
            };
            let reason = v
                .get("flags")
                .and_then(|f| f.as_array())
                .and_then(|f| f.iter().find(|x| mentions(x)))
                .and_then(|x| text(x.get("label")))
                .or_else(|| {
                    v.get("threats")?
                        .as_array()?
                        .iter()
                        .find(|t| {
                            t.get("category").and_then(|c| c.as_str()) == Some("impact")
                                && mentions(t)
                        })
                        .and_then(|t| text(t.get("details")))
                });
            let fixed_in = v
                .get("remediations")
                .and_then(|r| r.as_array())
                .and_then(|r| {
                    r.iter().find(|x| {
                        x.get("category").and_then(|c| c.as_str()) == Some("vendor_fix")
                            && mentions(x)
                    })
                })
                .and_then(|x| text(x.get("details")));
            VexRow {
                id,
                title: text(v.get("title")).unwrap_or_default(),
                status,
                reason,
                fixed_in,
            }
        })
        .collect()
}

/// 製品の木（3.1.2）を深さ順にたどり、`c2pa4cosplayer` の下の版の葉の `product_id`。
fn vex_product_id(tree: Option<&serde_json::Value>, version: &str) -> Option<String> {
    fn walk(branches: &[serde_json::Value], under: bool, version: &str) -> Option<String> {
        for b in branches {
            let cat = b.get("category").and_then(|c| c.as_str()).unwrap_or("");
            let name = b.get("name").and_then(|n| n.as_str()).unwrap_or("");
            let here = under || (cat == "product_name" && name == "c2pa4cosplayer");
            if here && cat == "product_version" && name == version {
                if let Some(p) = b
                    .get("product")
                    .and_then(|p| p.get("product_id"))
                    .and_then(|p| p.as_str())
                {
                    return Some(p.to_string());
                }
            }
            if let Some(children) = b.get("branches").and_then(|c| c.as_array()) {
                if let Some(p) = walk(children, here, version) {
                    return Some(p);
                }
            }
        }
        None
    }
    walk(tree?.get("branches")?.as_array()?, false, version)
}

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

/// 参照情報を網で最後に確かめた日時（RFC 3339。まだなら「—」）。G-21 の行と帯の `{date}`（第8章 3.4 の確かめの表の5。段1設計 決め105）。
pub(crate) fn last_ref_check(app: &App) -> String {
    app.sources
        .last_checked(core_net::sources::CheckKind::Ref)
        .map(crate::rfc3339)
        .unwrap_or_else(|| "—".into())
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
        // 届いた記録は既読で行を消す（既読の一覧に残さない。P-14 の段2設計 RY5）
        if let Some(sha) = id.strip_prefix("capture:") {
            crate::osbridge::forget_arrivals(app, |a| a.sha256 == sha);
            return Ok(());
        }
        // 届いたテンプレートも既読で行を消す（段1設計 決め125）
        if let Some(name) = id.strip_prefix("template:") {
            crate::commands::grants::forget_template_arrivals(app, |a| {
                crate::file_name(&a.path) == name
            });
            return Ok(());
        }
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
        let platforms = bundle.platforms();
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
            // 起点は core-guidance が状況の行と申し出た時の窓口の写しから作る（窓口の番号の形はここで読まない）。
            // 暦の日は端末の地方時（core-guidance の段1設計 決め31、core-common の決め38）
            events.extend(Deadlines::events(
                &v,
                &platforms,
                &core_common::clock::local_date,
            ));
        }
        Deadlines::deadlines(&events, &rules, &holidays, &StandardCalendar)
    }

    /// 期限の知らせ（第7章 6.3）：知らせの日が今日以前で期限が今日以後の物（起動していなかった分も残る）。
    pub fn deadline_alarms(app: &Arc<App>) -> Vec<Alarm> {
        Deadlines::alarms(core_common::clock::local_today(), &Self::deadlines(app))
    }

    /// お知らせの番号（事件と期限の番号と知らせの種類。G-21 の一覧の鍵と既読）。
    pub fn alarm_id(a: &Alarm) -> String {
        let kind = match a.kind {
            AlarmKind::ThreeDaysBefore => "3days",
            AlarmKind::Today => "today",
        };
        format!("deadline:{}:{}:{kind}", a.deadline.case_id, a.deadline.key)
    }

    /// 第10章 3.7 の全部を1つの一覧に。
    /// 退けた記録を取り出して覚え、取り出した物があれば帯で知らせる（台帳 STO-002「知らせる」。段1設計 決め102 (e)）。
    /// 取り出すのは自分のデータの置き場の下の物だけ（core-common の `take_set_aside_under`）。
    pub fn drain_set_aside(app: &Arc<App>) {
        let got = core_common::atomic::take_set_aside_under(app.paths.data_dir());
        if got.is_empty() {
            return;
        }
        let names: Vec<String> = got
            .iter()
            .map(|p| {
                p.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            })
            .collect();
        let first = names[0].clone();
        app.set_aside.lock().unwrap().extend(names);
        app.events().notice(
            "notice.records_set_aside",
            Some("STO-002"),
            vec![
                ("n", core_common::error::Arg::Number(got.len() as i64)),
                ("name", core_common::error::Arg::Text(first)),
            ],
        );
    }

    pub fn all(app: &Arc<App>) -> Vec<NoticeItem> {
        Self::drain_set_aside(app);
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
            // 訂正の行ごとに、効く作品の数（第5章 2.4。段1設計 決め51。効く作品の無い行は出さない）
            let mut rows: std::collections::BTreeMap<(u32, String), (u32, String, usize)> =
                std::collections::BTreeMap::new();
            for p in crate::commands::works::corrections_pending(app) {
                rows.entry((p.fixed, p.file.clone()))
                    .or_insert((p.since, p.reason.clone(), 0))
                    .2 += 1;
            }
            for ((fixed, file), (since, reason, n)) in rows {
                push(
                    format!("correction:{fixed}:{file}"),
                    "correction",
                    "notice.reference_corrections",
                    None,
                    None,
                    serde_json::json!({"file": file, "since": since, "fixed": fixed, "reason": reason, "n": n}),
                );
            }
            // VEX は動いている版の区分の行にして渡す（業務の判断。第11章 5.3。段1設計 決め60、段2設計 項7）
            if let Some(vex) = b.vex() {
                let rows = vex_rows(&vex, &app.app_version);
                push(
                    format!("vex:{v}"),
                    "vex",
                    "notice.vex",
                    None,
                    None,
                    serde_json::json!({ "rows": rows }),
                );
            }
            // 手元の包みが同梱の版より新しい（取得した）時（第10章 3.7「参照情報の更新」。段1設計 決め69）
            if v > app.ref_store.bundled_version() {
                push(
                    format!("ref-updated:{v}"),
                    "reference",
                    "notice.reference_updated",
                    None,
                    None,
                    serde_json::json!({ "version": v }),
                );
            }
        }
        if app.ref_store.reference_expired() {
            push(
                "ref-expired".into(),
                "reference",
                "notice.reference_expired",
                app.ref_store.reference_expiry(),
                // 期限切れの参照情報は REF-006（core-ref の決め18。段1設計 決め40）
                Some("REF-006".into()),
                // 最終の確かめの日付（第8章 3.4 の確かめの表の5。段1設計 決め105）
                serde_json::json!({ "date": last_ref_check(app) }),
            );
        }
        // 新しい版の初回の起動の後の変更点（第9章 4.1 の段6・6.4、第10章 3.7。段1設計 決め140）
        if let Some(from) =
            std::fs::read_to_string(app.paths.state_dir().join(crate::startup::UPDATED_FROM))
                .ok()
                .map(|s| s.trim().to_string())
        {
            let newer = match (
                semver::Version::parse(&from),
                semver::Version::parse(&app.app_version),
            ) {
                (Ok(a), Ok(b)) => a < b,
                _ => false,
            };
            if newer {
                let changes = crate::changelog::changes(
                    crate::changelog::CHANGELOG,
                    &app.app_version,
                    app.lang().file_stem(),
                );
                push(
                    format!("app-updated:{}", app.app_version),
                    "update",
                    "notice.app_updated",
                    None,
                    None,
                    serde_json::json!({"from": from, "version": app.app_version, "changes": changes}),
                );
            }
        }
        // 更新。読むだけの場所では準備の行を出さず、移す知らせを出す（第9章 2.1、第10章 3.7。段1設計 決め144 (b)）
        if app.install_read_only {
            push(
                "update_location".into(),
                "update",
                "notice.update_location",
                None,
                None,
                serde_json::json!({}),
            );
        } else if let Some(s) = Updater::new(app).staged() {
            push(
                format!("update:{}", s.version),
                "update",
                "notice.update_ready",
                None,
                None,
                serde_json::json!({"version": s.version}),
            );
        }
        // 更新の取得・検証の状態（第9章 4.1 の段2・3、台帳 UPD-001〜003。段1設計 決め102 (d)）
        let st = app.update_status.lock().unwrap().clone();
        if let Some(v) = &st.preparing {
            push(
                format!("update_preparing:{v}"),
                "update",
                "notice.update_preparing",
                None,
                None,
                serde_json::json!({"version": v}),
            );
        }
        if let Some(r) = &st.waiting {
            // 理由ごとの鍵（文言の1文を60字に収める。ICU の select は字数に入る。ui の段2設計 決め107 に足した）
            let why = match r.as_str() {
                "metered" | "space" => r.as_str(),
                _ => "unreachable",
            };
            push(
                format!("update_waiting:{why}"),
                "update",
                &format!("notice.update_waiting_{why}"),
                None,
                Some("UPD-001".into()),
                serde_json::json!({}),
            );
        }
        match st.failed.as_deref() {
            Some("UPD-002") => push(
                "update_failed".into(),
                "update",
                "notice.update_failed",
                None,
                Some("UPD-002".into()),
                serde_json::json!({}),
            ),
            Some("UPD-003") => push(
                "update_unverified".into(),
                "update",
                "notice.update_unverified",
                None,
                Some("UPD-003".into()),
                serde_json::json!({}),
            ),
            _ => {}
        }
        // この起動の間に退けた記録（台帳 STO-002。段1設計 決め102 (e)）
        let names = app.set_aside.lock().unwrap().clone();
        if let Some(first) = names.first() {
            push(
                format!("records_set_aside:{}", names.len()),
                "records",
                "notice.records_set_aside",
                None,
                Some("STO-002".into()),
                serde_json::json!({"n": names.len(), "name": first}),
            );
        }
        // 控えが止まった（置き場が無い・届かない・失敗し続ける。第8章 5.5。core-backup の段1設計 決め30）。
        // 初回の入力の前と引き継ぎの窓では出さない
        if app.identity.current().is_some() && app.successor.is_none() {
            let benv = app.backup_env();
            let h = BackupScheduler::new(&benv).status(crate::now());
            if h.stale {
                let (reason, number) = match &h.reason {
                    Some(core_backup::scheduler::StaleReason::NoDestination) => {
                        ("no_destination", None)
                    }
                    Some(core_backup::scheduler::StaleReason::NoneReachable) => {
                        ("none_reachable", None)
                    }
                    Some(core_backup::scheduler::StaleReason::Error { number }) => {
                        ("error", Some(number.clone()))
                    }
                    None => ("unknown", None),
                };
                push(
                    "backup-stale".into(),
                    "backup",
                    "notice.backup_stale",
                    None,
                    number.clone(),
                    serde_json::json!({"days": h.days, "reason": reason, "number": number.unwrap_or_default()}),
                );
            }
        }
        // 期限
        for a in Self::deadline_alarms(app) {
            let d = &a.deadline;
            push(
                Self::alarm_id(&a),
                "deadline",
                match a.kind {
                    AlarmKind::ThreeDaysBefore => "notice.deadline_3days",
                    AlarmKind::Today => "notice.deadline_today",
                },
                Some(d.due.to_string()),
                None,
                serde_json::json!({
                    "case_id": d.case_id,
                    "key": d.key,
                    "id": d.id,
                    "text": d.text,
                    "date": d.due.to_string(),
                }),
            );
        }
        // 取り下げた事件の証拠のフォルダーが OS のごみ箱へ移せずに残っている（手で消すまで出す。段1設計 決め128 (b)）
        for (id, dir) in core_case::status::Status::new(&app.case_env()).withdrawn_evidence_left() {
            push(
                format!("evidence_left:{id}"),
                "case",
                "notice.evidence_left",
                None,
                None,
                serde_json::json!({ "path": dir.to_string_lossy(), "case_id": id }),
            );
        }
        // 空き（閾値は core-store の `space::low` の1か所。段1設計 決め40）
        if let Some(free) = core_store::space::low(&app.paths) {
            push(
                "free-space".into(),
                "space",
                "notice.free_space",
                None,
                Some("STO-031".into()),
                serde_json::json!({"free": free}),
            );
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
        // 届いた拡張の記録（押すと G-14 を記録と URL を入れて開く。その記録で登録するか既読で行が消える。P-14 の段1設計 決め16）
        for a in crate::osbridge::arrivals(app) {
            push(
                format!("capture:{}", a.sha256),
                "capture",
                "notice.capture_arrived",
                Some(a.at.clone()),
                None,
                serde_json::json!({
                    "path": a.path.to_string_lossy(),
                    "url": a.page_url,
                    "host": a.label(),
                }),
            );
        }
        // 確認済みの相手から届いたテンプレート（押すと G-25 が取り込む。第13章 H-50。段1設計 決め125）
        for a in crate::commands::grants::template_arrivals(app) {
            let name = crate::file_name(&a.path);
            push(
                format!("template:{name}"),
                "template",
                "notice.template_arrived",
                Some(a.at.clone()),
                None,
                serde_json::json!({
                    "path": a.path.to_string_lossy(),
                    "name": name,
                }),
            );
        }
        out
    }
}
