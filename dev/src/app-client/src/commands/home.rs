// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-283：G-07（第1章 7.8・7.9、第4章 11.5）。

use core_case::cases::{Cases, DomainSummary};
use core_common::error::Event;
use core_sign::works::Query;
use core_work::model::{Session, Stage};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::notices::Notices;
use crate::App;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct SessionBrief {
    pub id: Uuid,
    pub name: String,
    pub stage: Stage,
    pub updated_at: String,
    pub photos: u32,
    pub exported: u32,
    /// 最初の写真の縮小の画像（キャッシュに有る時だけ。ホームを開くたびに作らない。段1設計 決め56）。
    pub thumb: Option<std::path::PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct HomeSummary {
    /// 最近の作品（一覧の要約の新しい10件。全部の作品を読まない。段1設計 決め77）。
    pub recent_works: Vec<core_sign::model::WorkSummary>,
    pub sessions_in_progress: Vec<SessionBrief>,
    pub cases: Vec<DomainSummary>,
    pub unread_notices: u32,
    pub pending_timestamps: u32,
    pub last_backup_at: Option<String>,
    /// 控えの置き場ごとの最後に検証が通った日時（第10章 3.5 の G-07、第8章 5.5。控えのフォルダーは読まない。段1設計 決め97）。
    pub backup_verified: Vec<core_backup::destinations::DestVerified>,
    pub last_exit_was_clean: bool,
}

/// 作業の行。`recover` の作業は見出しだけ（写真の記録を持たない。core-work の WA9）なので、書き出した枚数は作業の
/// 索引の行で数え、縮小の画像は最初の行の写真の記録の SHA-256 で見る（ホームのたびに全部の記録を読まない。段2設計 DC13）。
fn brief(app: &App, s: &Session) -> SessionBrief {
    let sessions = app.sessions();
    let snap = sessions.snapshot(&s.id);
    let thumb = snap
        .photos
        .first()
        .and_then(|r| sessions.photo_record(&s.id, r.index))
        .map(|p| {
            app.paths
                .cache_dir()
                .join("thumbs")
                .join(format!("{}.jpg", p.sha256))
        })
        .filter(|p| p.is_file());
    SessionBrief {
        id: s.id,
        name: s.name.clone(),
        stage: s.stage,
        updated_at: s.updated_at.clone(),
        photos: s.photo_count,
        exported: snap
            .photos
            .iter()
            .filter(|r| !r.exported.is_empty())
            .count() as u32,
        thumb,
    }
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn home_summary(app: &App) -> HomeSummary {
    let mut works = app.works.summaries(&Query::default());
    works.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    works.truncate(10);
    let sessions = app
        .sessions()
        .recover()
        .iter()
        .filter(|s| s.stage != Stage::Exported)
        .map(|s| brief(app, s))
        .collect();
    let env = app.case_env();
    HomeSummary {
        recent_works: works,
        sessions_in_progress: sessions,
        cases: Cases::new(&env).list(false),
        unread_notices: Notices::all(&app.arc()).iter().filter(|n| !n.read).count() as u32,
        pending_timestamps: app.works.pending_timestamps_count(),
        last_backup_at: app
            .settings
            .get(core_backup::keys::LAST_BACKUP_AT)
            .and_then(|v| v.as_str().map(|s| s.to_string())),
        backup_verified: core_backup::destinations::Destinations::new(&app.backup_env()).verified(),
        last_exit_was_clean: app
            .startup_report
            .lock()
            .unwrap()
            .as_ref()
            .is_none_or(|r| r.last_exit_was_clean),
    }
}

/// 「続きから開く」の候補（最後に保存した版で開けることを確かめた作業）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn recover_after_crash(app: &App) -> Vec<SessionBrief> {
    crate::jobs::BackgroundJobs::cleanup_after_crash(&app.arc());
    app.sessions()
        .recover()
        .iter()
        .map(|s| brief(app, s))
        .collect()
}

/// 確定していないテンプレートの下書き（第4章 11.5・8.2。段1設計 決め113）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct TemplateDraft {
    pub id: Uuid,
    pub name: String,
}

/// 前回が正しく閉じられなかった時に、作業と並べて「続きから開く」テンプレートの下書き（G-07 の上端。G-25 で開くと
/// `open_edit` が下書きを開く）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn template_drafts(app: &App) -> Vec<TemplateDraft> {
    app.templates()
        .drafts()
        .into_iter()
        .map(|t| TemplateDraft {
            id: t.id,
            name: t.name,
        })
        .collect()
}

/// 時刻証明の保留の数：作品データの保留と、事件の状況の保留の和（S-07a の2つの対象。2026-10-11 L1 で露見）。画面の命令では
/// ない：G-07 の数は第10章のとおり作品データの索引の要約から引く `home_summary` の欄（作品だけ）。L1 の試験が S-07a の
/// 2つの対象を見るのに使う（段1設計 決め177）。
pub fn pending_timestamps(app: &App) -> u32 {
    let env = app.case_env();
    app.works.pending_timestamps_count()
        + core_case::cases::Cases::new(&env)
            .pending_timestamps()
            .len() as u32
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn session_rename(app: &App, id: &Uuid, name: &str) -> Result<(), Event> {
    let name = name.trim().to_string();
    let sessions = app.sessions();
    // 開いていれば開いている写しで保存する（`save_seq` が写しと記録で揃う。段1設計 決め55、ui の決め52）
    let open = app.open_sessions.lock().unwrap().contains_key(id);
    if open {
        return super::exporting::with_session(app, id, |s| {
            s.name = name.clone();
            sessions.save(s)
        });
    }
    // 開いていなければ使用中の印を取ってから書く（第4章 11.7）
    let _lock = super::exporting::session_lock_for(app, id)?;
    let mut s = sessions.open(id)?.session;
    s.name = name;
    sessions.save(&mut s)
}

/// 作業を消す（第10章 3.6：手直しと履歴を消す。書き出した画像は消えない）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn session_delete(app: &App, id: &Uuid) -> Result<(), Event> {
    // 書き出しが動いている作業は消さない（読むだけ。開いている作業は表の印を使うので印では止まらない。第4章 11.7。
    // 段1設計 決め171、段2設計 IB7）
    if super::exporting::exporting(app, id) {
        return Err(crate::sto(16));
    }
    let sessions = app.sessions();
    let dir = sessions.dir_of(id);
    {
        // 開いている作業なら表の印を使い（取り直さない。core-work の決め27）、消す時に表と印を外す
        let _lock = super::exporting::session_lock_for(app, id)?;
        app.open_sessions.lock().unwrap().remove(id);
        app.open_locks.lock().unwrap().remove(id);
    }
    std::fs::remove_dir_all(&dir).map_err(|_| crate::sto(6))
}

/// 最後の控えの後に記録が変わったか（データの場所のファイルの更新の日時で見る）。
pub fn records_changed_since(app: &App, since_rfc3339: &str) -> bool {
    let Ok(since) = time::OffsetDateTime::parse(
        since_rfc3339,
        &time::format_description::well_known::Rfc3339,
    ) else {
        return true;
    };
    let since: std::time::SystemTime = since.into();
    let mut stack = vec![app.paths.data_dir().to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if p.is_dir() {
                if name != "state" && name != "cache" {
                    stack.push(p);
                }
            } else if name != "settings.json" {
                if let Ok(m) = p.metadata().and_then(|m| m.modified()) {
                    if m > since {
                        return true;
                    }
                }
            }
        }
    }
    false
}
