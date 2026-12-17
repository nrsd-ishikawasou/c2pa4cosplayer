// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 画面を出した後の裏（第1章 7 の裏の順、S-01b。段1設計 4）。待ち行列は core-net の `Scheduler`（B-044）。

use std::sync::Arc;
use std::time::Duration;

use core_backup::scheduler::Scheduler as BackupScheduler;
use core_case::cases::Cases;
use core_case::registrar::Registrar;
use core_common::error::Event;
use core_net::limits::Target;
use core_net::scheduler::{Job, JobKind};
use core_sign::exporter::Exporter;
use core_sync::sync::Sync as DeviceSync;
use core_sync::transfer::Transfer;

use crate::events::Event as Ev;
use crate::notices::Notices;
use crate::updater::Updater;
use crate::{App, AppState, CHECK_INTERVAL_HOURS};

pub struct BackgroundJobs;

/// 控えを作らない間：書き出し・登録・利用者の控えの処理の途中（第8章 5.2 の2、第1章 10.5。次の回に。core-backup の
/// 段1設計 決め41・43）。裏の控えと閉じる時の控え（段1設計 決め173 (E)）が使う。
pub(crate) fn backup_must_wait(app: &App) -> bool {
    use std::sync::atomic::Ordering;
    app.export_running.load(Ordering::SeqCst)
        || app.registering.load(Ordering::SeqCst)
        || app.backup_user_active.load(Ordering::SeqCst)
}

/// 裏の処理はデータの門の読みの鍵を持って走る（控えの取り込みが書きの鍵で待つ。core-backup の段1設計 決め41）。
fn job(app: &Arc<App>, f: impl Fn() -> Result<(), Event> + Send + Sync + 'static) -> Job {
    let a = app.clone();
    Arc::new(move || {
        // 記録を消した後は裏の仕事を走らせない（消した場所に書き戻させない。段1設計 決め127）
        if a.is_wiped() {
            return Ok(());
        }
        let _gate = a.data_gate.read().unwrap_or_else(|e| e.into_inner());
        f()
    })
}

/// 月1の戻しの確かめに通らなかった控えの帯の鍵（第8章 5.5。段1設計 決め112）。一時の場所の空きの不足（BAK-008）は
/// 確かめていないので、控えが壊れた帯でなく空きを作る帯。
pub(crate) fn verify_notice_key(error: Option<&str>) -> &'static str {
    if error == Some("BAK-008") {
        "notice.backup_verify_space"
    } else {
        "notice.backup_verify_failed"
    }
}

/// 作った控えのどれかが、変わった原本（今のファイルの SHA-256 が作品データと違う物）を入れなかったか（core-backup の
/// 決め27。段1設計 決め129）。
pub(crate) fn skipped_originals(
    results: &[(String, Result<core_backup::writer::BackupOutcome, Event>)],
) -> bool {
    results.iter().any(|(_, r)| {
        matches!(r, Ok(core_backup::writer::BackupOutcome::Written { file })
            if !file.originals_skipped.is_empty())
    })
}

impl BackgroundJobs {
    /// 第1章 7 の裏の順に積む。読み取り専用の状態（移行の失敗・引き継ぎ）と引き継ぎの窓は検証だけ（引き継ぎの窓は
    /// 開く前の初回の前の状態で起動する。core-backup の段2設計の実装の監査 BM19）。
    pub fn schedule_all(app: &Arc<App>, last_exit_was_clean: bool) {
        // 回線の復帰の見張りは裏の処理を積む前に始める（core-net の段1設計 C7・決め18。段1設計 決め36）
        if let Err(e) = app.reach.start_watch() {
            tracing::warn!(error_number = %e.number_text(), "reachability watch");
        }
        let s = &app.scheduler;
        let read_only = app.successor.is_some()
            || matches!(app.state(), AppState::MigrationFailed | AppState::Successor);
        if !last_exit_was_clean {
            let a = app.clone();
            s.schedule(
                JobKind::CleanupAfterCrash,
                Target::Direct,
                job(app, move || {
                    Self::cleanup_after_crash(&a);
                    Ok(())
                }),
            );
        }
        {
            let a = app.clone();
            s.schedule(
                JobKind::VerifyChains,
                Target::Direct,
                job(app, move || {
                    let r = core_store::startup::verify_all_on_startup(
                        &a.paths,
                        &a.chain,
                        &a.work_index,
                    )?;
                    if let Some(i) = &r.index {
                        if i.rebuilt {
                            tracing::warn!(
                                missing = i.missing.len(),
                                stale = i.stale.len(),
                                "work index rebuilt from chains"
                            );
                        }
                    }
                    let r = r.chains;
                    if !r.quarantined.is_empty() || !r.head_mismatch.is_empty() {
                        a.events()
                            .notice("notice.chain_broken", Some("STO-001"), vec![]);
                    }
                    // 自分の鍵で確かめられない行（使わず残す。core-store の段1設計 決め54。段2設計 3）
                    if !r.untrusted.is_empty() {
                        a.events()
                            .notice("notice.chain_untrusted", Some("STO-017"), vec![]);
                    }
                    // 起動の確かめで読めずに退けた記録（台帳 STO-002「知らせる」。段1設計 決め102 (e)）
                    crate::notices::Notices::drain_set_aside(&a);
                    Ok(())
                }),
            );
        }
        if read_only {
            s.start();
            return;
        }
        if app.online {
            let a = app.clone();
            s.schedule(
                JobKind::PendingTimestamps,
                Target::Tsa,
                job(app, move || Self::pending_timestamps(&a)),
            );
            let a = app.clone();
            s.schedule(
                JobKind::ChainHeadTimestamp,
                Target::Tsa,
                job(app, move || Self::chain_head_timestamp(&a)),
            );
            let a = app.clone();
            s.every(
                Duration::from_secs(CHECK_INTERVAL_HOURS as u64 * 3600),
                JobKind::RefAndUpdate,
                Target::Reference,
                job(app, move || Self::ref_and_update(&a)),
            );
        }
        {
            let a = app.clone();
            s.schedule(
                JobKind::VerifyOriginals,
                Target::Direct,
                job(app, move || Self::verify_originals(&a)),
            );
            let a = app.clone();
            s.schedule(
                JobKind::VerifyEvidence,
                Target::Direct,
                job(app, move || Self::verify_evidence(&a)),
            );
            let a = app.clone();
            s.schedule(
                JobKind::Retention,
                Target::Direct,
                job(app, move || Self::retention(&a)),
            );
            let a = app.clone();
            s.every(
                Duration::from_secs(core_backup::INTERVAL_SECS as u64),
                JobKind::Backup,
                Target::Direct,
                job(app, move || Self::backup_due(&a)),
            );
            let a = app.clone();
            s.schedule(
                JobKind::DeviceSync,
                Target::Direct,
                job(app, move || {
                    Self::device_sync(&a);
                    Ok(())
                }),
            );
            let a = app.clone();
            s.every(
                Duration::from_secs(24 * 3600),
                JobKind::Alarms,
                Target::Direct,
                job(app, move || {
                    Self::alarms(&a);
                    Ok(())
                }),
            );
            let a = app.clone();
            s.schedule(
                JobKind::Renewals,
                Target::Direct,
                job(app, move || Self::renewals(&a)),
            );
        }
        // 回線の復帰：保留の時刻証明と同期を積み直す
        {
            let a = app.clone();
            app.reach.on_online(Box::new(move || {
                let b = a.clone();
                a.scheduler.schedule(
                    JobKind::PendingTimestamps,
                    Target::Tsa,
                    job(&a, move || BackgroundJobs::pending_timestamps(&b)),
                );
                let b = a.clone();
                a.scheduler.schedule(
                    JobKind::DeviceSync,
                    Target::Direct,
                    job(&a, move || {
                        BackgroundJobs::device_sync(&b);
                        Ok(())
                    }),
                );
            }));
        }
        s.start();
    }

    /// 束ねた時刻証明と ERS（S-07b。第3章 4）。試験から手で回せる（第17稿 6.2）。
    pub fn chain_head_timestamp(app: &Arc<App>) -> Result<(), Event> {
        let http = app.http.clone();
        let tsa = crate::commands::cases::tsa_set(app, false);
        let _ = app.timestamps.timestamp_chain_head(&http, &tsa);
        let _ = app.timestamps.ers_update(&http, &tsa, crate::today());
        Ok(())
    }

    /// 原本の確かめ（S-07d。第2章 4.2）：自分の端末が今の場所を記録した原本のファイルだけを、変わった時と30日ごとに
    /// 読む（core-sign の決め50。段1設計 決め82）。知らせの数は問題のある作品の数。端末の番号が取れなければ確かめない。
    pub fn verify_originals(app: &Arc<App>) -> Result<(), Event> {
        let Ok(own) = app.keystore.device_id() else {
            return Ok(());
        };
        let issues = app.works.verify_originals(&own.display(), crate::now());
        let mut works: Vec<&str> = issues.iter().map(|i| i.work_id.as_str()).collect();
        works.sort_unstable();
        works.dedup();
        if !works.is_empty() {
            app.events().notice(
                "notice.originals",
                None,
                vec![("n", core_common::error::Arg::Number(works.len() as i64))],
            );
        }
        Ok(())
    }

    /// 証拠のファイルの有無（第6章 7）。
    pub fn verify_evidence(app: &Arc<App>) -> Result<(), Event> {
        let env = app.case_env();
        let missing = Cases::new(&env).verify_evidence_files();
        if !missing.is_empty() {
            app.events().notice(
                "notice.evidence_missing",
                Some("CAS-005"),
                vec![("n", core_common::error::Arg::Number(missing.len() as i64))],
            );
        }
        Ok(())
    }

    /// 保持の掃除と空き（第1章 8.4、S-07d）。
    pub fn retention(app: &Arc<App>) -> Result<(), Event> {
        // 始まりより前の一時の名だけを消す（core-store の段1設計 決め65。段1設計 決め104）
        let _ = core_store::retention::sweep(&app.paths, app.started);
        // 閾値は core-store の `space::low` の1か所（段1設計 決め40）
        if let Some(free) = core_store::space::low(&app.paths) {
            app.events().notice(
                "notice.free_space",
                Some("STO-031"),
                vec![("bytes", core_common::error::Arg::Number(free as i64))],
            );
        }
        Ok(())
    }

    /// 自動の控え（S-07e → S-08a）、月1の確かめとまとめ直し。控えが止まった知らせは知らせの一覧（`Notices`）。
    pub fn backup_due(app: &Arc<App>) -> Result<(), Event> {
        // 引き継ぎの窓は読み取り専用（core-backup の段2設計の実装の監査 BM19）
        if app.successor.is_some() {
            return Ok(());
        }
        let busy = || backup_must_wait(app);
        if busy() {
            return Ok(());
        }
        // 走る間の印を立て、裏の印を新しくしてから、利用者の処理が始まっていないかを見直す（利用者の処理は
        // 印を立ててから裏の印を立てるので、どちらの順でも裏は止まる。段2設計 19）
        let _running = crate::Raised::raise(&app.backup_bg_running);
        let cancel = core_common::progress::Cancel::new();
        *app.backup_bg_cancel.lock().unwrap() = cancel.clone();
        if busy() {
            return Ok(());
        }
        let env = app.backup_env();
        let sch = BackupScheduler::new(&env).with_job(core_backup::job::Job {
            cancel: Some(cancel),
            ..Default::default()
        });
        // 別の端末の Cloud の控えで追いつく（core-backup の段1設計 決め44。作る前に。当てた行は索引に無いので捨て、
        // 取り下げた事件の証拠を片づけ、身元の結果を知らせる）
        let caught = sch.catch_up();
        if caught.iter().any(|c| {
            c.rows_added > 0
                || matches!(
                    c.identity,
                    Some(core_identity::identity::AdoptOutcome::Adopted { .. })
                )
        }) {
            app.work_index.invalidate();
            let _ = core_case::status::Status::new(&app.case_env()).trash_withdrawn_evidence();
        }
        for c in &caught {
            Self::identity_notices(app, c.identity, c.identity_error.as_deref());
        }
        // 変わった原本を入れなかった控えがあれば、原本の確かめを回して知らせと G-12 の印を出す（段1設計 決め129）
        if skipped_originals(&sch.run_due(crate::now())) {
            let _ = Self::verify_originals(app);
        }
        if sch.consolidate_due(crate::now()) {
            let _ = sch.consolidate();
            for r in sch.verify_monthly(crate::now()) {
                if !r.ok {
                    app.events().notice(
                        verify_notice_key(r.error.as_deref()),
                        r.error.as_deref(),
                        vec![],
                    );
                }
            }
        }
        Ok(())
    }

    /// 承認書の更新の提案（第2章 5.1。S-07f）。
    pub fn renewals(app: &Arc<App>) -> Result<(), Event> {
        let g = core_identity::grants::Grants::new(&app.identity);
        let due = g.renewals_due();
        if !due.is_empty() {
            app.events().notice(
                "notice.grant_renewals",
                None,
                vec![("n", core_common::error::Arg::Number(due.len() as i64))],
            );
        }
        Ok(())
    }

    /// 異常終了の後始末（第1章 7.8）。
    pub fn cleanup_after_crash(app: &Arc<App>) {
        let temps = Exporter::cleanup_after_crash(&app.export_queue);
        let _ = core_backup::writer::Writer::cleanup_after_crash(&app.backup_env());
        let sessions = app.sessions().recover();
        let env = app.case_env();
        let refs = crate::commands::cases::case_refs(app).unwrap_or_default();
        // 照合の値と一致した1件の引きで続ける（作品を全部読まない。段1設計 決め80 (f)）
        let resumed = Registrar::new(&env).resume_pending(&refs, &*app.works);
        app.events().notice(
            "notice.unclean_exit",
            None,
            vec![
                (
                    "sessions",
                    core_common::error::Arg::Number(sessions.len() as i64),
                ),
                ("temps", core_common::error::Arg::Number(temps.len() as i64)),
                (
                    "resumed",
                    core_common::error::Arg::Number(resumed.len() as i64),
                ),
            ],
        );
    }

    /// 保留の時刻証明（第1章 7.9）：作品と事件の両方。
    pub fn pending_timestamps(app: &Arc<App>) -> Result<(), Event> {
        let http = app.http.clone();
        let tsa = crate::commands::cases::tsa_set(app, false);
        if tsa.is_empty() {
            return Ok(());
        }
        let mut targets: Vec<core_sign::timestamps::PendingTarget> = app
            .works
            .pending()
            .into_iter()
            .map(|(id, sha)| core_sign::timestamps::PendingTarget {
                kind: "work".into(),
                id,
                message: sha.into_bytes(),
            })
            .collect();
        let env = app.case_env();
        targets.extend(Cases::new(&env).pending_timestamps());
        let works = app.works.clone();
        let report = app
            .timestamps
            .attach_pending_timestamps(&http, &targets, &tsa, |t, resps| {
                if t.kind == "work" {
                    works.record_timestamps(&t.id, resps)
                } else {
                    Cases::new(&env).attach_timestamps(t, resps)
                }
            });
        let remaining = app.works.pending_timestamps_count();
        // 文言の `{n}` は残った待ちの数（知らせの一覧と同じ）
        app.events().notice(
            "notice.pending_timestamps",
            None,
            vec![
                (
                    "attached",
                    core_common::error::Arg::Number(report.attached.len() as i64),
                ),
                ("n", core_common::error::Arg::Number(remaining as i64)),
            ],
        );
        Ok(())
    }

    /// 更新の取り直し（第9章 4.1 の段2。参照情報は取り直さない。段1設計 決め102、段2設計 CL28）：失敗した取得先は
    /// 後ろに回してあるので、24時間の飛ばしをせずに確かめ直して次の取得先の配布物を取る。NET の誤りは裏の予定表が
    /// 1・4・16秒、その後は回線の復帰と1時間ごとに積み直す（core-net の `Target::Distributable`）。
    fn schedule_update_retry(app: &Arc<App>) {
        let a = app.clone();
        app.scheduler.schedule(
            JobKind::RefAndUpdate,
            Target::Distributable,
            job(app, move || {
                let u = Updater::new(&a);
                match u.check_now() {
                    Ok(Some(av)) => u.attempt(&av),
                    Ok(None) => Ok(()),
                    // 案内に届かない間は回線の待ちに任せる
                    Err(e) if e.category == core_common::error::Category::UPD && e.number == 1 => {
                        a.update_status.lock().unwrap().waiting = Some("unreachable".into());
                        Err(Event::new(core_common::error::Category::NET, 1))
                    }
                    Err(e) => Err(e),
                }
            }),
        );
    }

    /// 取得の失敗（どこにも届かない、網からの timestamp の切れ）の後、包みの期限が切れていれば知らせる。
    fn tell_reference_expired(app: &Arc<App>) {
        if app.ref_store.reference_expired() {
            // 期限切れの参照情報は REF-006（core-ref の決め18。段1設計 決め40）。最終の確かめの日付（決め105）
            let date = crate::notices::last_ref_check(app);
            app.events().notice(
                "notice.reference_expired",
                Some("REF-006"),
                vec![("date", core_common::error::Arg::Text(date))],
            );
        }
    }

    /// 更新の案内と参照情報（第1章 7.5・7.6）。同意に依らず更新は確かめ、参照情報は同意ありの時だけ。
    pub fn ref_and_update(app: &Arc<App>) -> Result<(), Event> {
        // Flatpak の版は Flathub が更新する。読むだけの場所では入れ替えられないので確かめない（第9章 2.1。決め144）
        if app.self_update && !app.install_read_only {
            // 確かめ → 取得 → 検証（第9章 4.1 の段1〜3。失敗は状態と知らせ。段1設計 決め102）
            let u = Updater::new(app);
            match u.check() {
                Ok(Some(av)) => {
                    if let Err(e) = u.attempt(&av) {
                        if e.category == core_common::error::Category::NET {
                            Self::schedule_update_retry(app);
                        }
                    }
                }
                Ok(None) => app.update_status.lock().unwrap().waiting = None,
                // 案内に届かない（台帳 UPD-001。G-21 に1行）
                Err(e) if e.category == core_common::error::Category::UPD && e.number == 1 => {
                    app.update_status.lock().unwrap().waiting = Some("unreachable".into())
                }
                Err(_) => {}
            }
        }
        let outcome = app.fetcher.read().unwrap().refresh();
        match outcome {
            core_ref::fetch::Outcome::Updated(v) => {
                app.events().notice(
                    "notice.reference_updated",
                    None,
                    vec![("version", core_common::error::Arg::Number(v as i64))],
                );
                // 訂正が効く作品の数（第5章 2.4。段1設計 決め51：版と使ったファイルで引き、訂正版を作った物は除く）
                let mut works: Vec<String> = crate::commands::works::corrections_pending(app)
                    .into_iter()
                    .map(|p| p.work_id)
                    .collect();
                works.sort();
                works.dedup();
                if !works.is_empty() {
                    app.events().notice(
                        "notice.reference_corrections",
                        None,
                        vec![("n", core_common::error::Arg::Number(works.len() as i64))],
                    );
                }
            }
            core_ref::fetch::Outcome::Stale(_) => Self::tell_reference_expired(app),
            // 網からの TUF の timestamp の切れ（REF-009）は取得の失敗として扱い、次の確かめで試す。利用者に知らせるのは
            // 包みの期限だけ（第8章 3.4 の確かめの表の5、台帳 REF-009。段1設計 決め152）
            core_ref::fetch::Outcome::Rejected(e)
                if e.category == core_common::error::Category::REF && e.number == 9 =>
            {
                tracing::warn!(
                    error_number = "REF-009",
                    "reference timestamp expired, retry at the next check"
                );
                Self::tell_reference_expired(app);
            }
            core_ref::fetch::Outcome::Rejected(e) => {
                app.events()
                    .notice("notice.reference_rejected", Some(&e.number_text()), vec![]);
            }
            _ => {}
        }
        Ok(())
    }

    /// 身元の揃えの結果を知らせる（core-sync の段2設計 2、core-backup の決め44）：別の端末の身元を入れた（作り直しを
    /// 含む）、別々に変わっている（利用者がどちらかで直す）、入れなかった（AUT-013・AUT-014。番号を添える）。
    /// 控え・同期で受けた身元の結果と、入れなかった理由（AUT-013・014）の知らせ（裏の追いつき、同期、手動の戻しの
    /// 3つが使う1つの口。段1設計 決め99）。
    pub(crate) fn identity_notices(
        app: &Arc<App>,
        outcome: Option<core_identity::identity::AdoptOutcome>,
        error: Option<&str>,
    ) {
        use core_identity::identity::AdoptOutcome;
        match outcome {
            Some(AdoptOutcome::Adopted { root_changed: true }) => {
                app.events().notice("notice.identity_rotated", None, vec![])
            }
            Some(AdoptOutcome::Adopted {
                root_changed: false,
            }) => app.events().notice("notice.identity_adopted", None, vec![]),
            Some(AdoptOutcome::Diverged) => {
                app.events()
                    .notice("notice.identity_diverged", None, vec![])
            }
            _ => {}
        }
        if let Some(e) = error {
            app.events()
                .notice("notice.identity_not_adopted", Some(e), vec![]);
        }
    }

    /// 端末の揃えと、相手への待ち行列（第8章 5.4、第2章 5.5）。届いた物は `Inbound` で知らせる。
    pub fn device_sync(app: &Arc<App>) {
        let Some(node) = app.sync_node() else {
            return;
        };
        let report = DeviceSync::new(&node).sync_now();
        let _ = Transfer::new(&node).flush();
        // 受けた行は作品の索引の記憶に無い。捨てて次に使う時に畳み込む（core-store の段1設計 決め42）。身元を入れた
        // （ルートが変わり得る）時も、読める行が変わるので捨てる
        let adopted = matches!(
            report.identity,
            Some(core_identity::identity::AdoptOutcome::Adopted { .. })
        );
        if !report.rows_received.is_empty() || adopted {
            app.work_index.invalidate();
        }
        // 別の端末で取り下げた事件の証拠を OS のごみ箱へ（B-338。core-sync の決め26、(50)）
        if !report.rows_received.is_empty() {
            let _ = core_case::status::Status::new(&app.case_env()).trash_withdrawn_evidence();
        }
        Self::identity_notices(app, report.identity, report.identity_error.as_deref());
        for (dev, n) in &report.rows_received {
            app.events().emit(Ev::PeerEvent {
                peer: crate::events::PeerEventKind::Synced,
                detail: serde_json::json!({"device": dev.display(), "rows": n}),
            });
        }
        crate::commands::grants::drain_inbound(app);
    }

    /// 期限の知らせ（第7章 6.3）。起動の時と日ごとに呼ぶ。知らせの日が今日の物と、起動していなかった日の物の
    /// うち、G-21 で既読でない物を OS の通知と事象で出す。同じ知らせはこの実行の間に1回（core-guidance の
    /// 段1設計 決め19）。
    pub fn alarms(app: &Arc<App>) {
        static NOTIFIED: std::sync::Mutex<std::collections::BTreeSet<String>> =
            std::sync::Mutex::new(std::collections::BTreeSet::new());
        let read = Notices::read_ids(app);
        for a in Notices::deadline_alarms(app) {
            let id = Notices::alarm_id(&a);
            if read.contains(&id) || !NOTIFIED.lock().unwrap().insert(id) {
                continue;
            }
            let d = &a.deadline;
            let text = match app.lang() {
                core_common::text::Lang::Ja => d.text.ja.clone(),
                core_common::text::Lang::ZhHans => d.text.zh.clone(),
                core_common::text::Lang::En => d.text.en.clone(),
            };
            // 題は文言、本文は参照情報の期限の文（第10章 5。段1設計 決め40 (d)）
            let title = core_common::text::text(
                "core.client.notify.deadline.title",
                &Default::default(),
                app.lang(),
            );
            app.os.notify("deadline", &title, &text);
            app.events().emit(Ev::Notice {
                key: match a.kind {
                    core_guidance::deadlines::AlarmKind::ThreeDaysBefore => {
                        "notice.deadline_3days".into()
                    }
                    core_guidance::deadlines::AlarmKind::Today => "notice.deadline_today".into(),
                },
                number: None,
                args: [(
                    "case".to_string(),
                    core_common::error::Arg::Text(d.case_id.clone()),
                )]
                .into_iter()
                .collect(),
            });
        }
    }
}
