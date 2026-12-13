// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-282：G-05・G-06・G-20 の控え（第1章 7.7・13、第8章 5。core-backup の段1設計 決め18〜42、段2設計 12）。

use std::path::{Path, PathBuf};

use core_backup::container::Secret;
use core_backup::destinations::{Dest, DestKind, DestStatus, Destinations, Detected};
use core_backup::job::Job;
use core_backup::kit::EmergencyKit;
use core_backup::manifest::BackupKind as Kind;
use core_backup::passphrase::{PassphrasePolicy, StandardPolicy, Strength};
use core_backup::reader::{MergePolicy, Reader, RestoreReport};
use core_backup::recovery::{set_passphrase, RecoveryKey};
use core_backup::scheduler::Scheduler;
use core_backup::writer::{BackupOutcome, Writer};
use core_common::error::{Category, Event};
use core_common::url::AppUrl;
use serde::{Deserialize, Serialize};

use crate::guard::Guard;
use crate::{inp, App, AppState, Raised, APP_IDENTIFIER};

/// 利用者の控えの処理（作成・取り込み・引き継ぎの開き）の始まり（core-backup の段1設計 決め43、段2設計 19）：
/// 利用者の印を立て、裏の控えを止め、取り消しの印を新しくする。戻りの印は抜ける時に下りる。
fn begin_user_backup(app: &App) -> (Raised<'_>, core_common::progress::Cancel) {
    let active = Raised::raise(&app.backup_user_active);
    app.backup_bg_cancel.lock().unwrap().request();
    let cancel = core_common::progress::Cancel::new();
    *app.backup_cancel.lock().unwrap() = cancel.clone();
    (active, cancel)
}

/// 取り消しを見ながら取れるまで待つ（門の鍵、他の処理の終わり）。
fn wait_for<T>(
    cancel: &core_common::progress::Cancel,
    mut take: impl FnMut() -> Option<T>,
) -> Result<T, Event> {
    loop {
        if cancel.is_requested() {
            return Err(Event::new(Category::BAK, 15));
        }
        if let Some(v) = take() {
            return Ok(v);
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}

/// 書き出し・登録・裏の控えの終わりを待つ（第8章 5.2 の2、第1章 10.5。待つ間も取り消せる）。
fn wait_quiet(app: &App, cancel: &core_common::progress::Cancel) -> Result<(), Event> {
    use std::sync::atomic::Ordering;
    wait_for(cancel, || {
        (!app.export_running.load(Ordering::SeqCst)
            && !app.registering.load(Ordering::SeqCst)
            && !app.backup_bg_running.load(Ordering::SeqCst))
        .then_some(())
    })
}

/// 利用者の処理の受け口：進みを `progress` の知らせ（op）へ、取り消しの印、作成の鍵は待つ。
fn user_job(app: &App, op: &'static str, cancel: &core_common::progress::Cancel) -> Job {
    let events = app.events.clone();
    Job {
        progress: Some(std::sync::Arc::new(
            move |p: core_common::progress::Progress| {
                crate::events::Events(events.as_ref()).progress(op, p.done, p.total, p.eta)
            },
        )),
        cancel: Some(cancel.clone()),
        wait_for_lock: true,
    }
}

/// 控えの設定と鍵を書く短い命令の門：取り込みが門の書きの鍵を持つ（または待つ）間は待たずに BAK-016 で断る
/// （取り込みの間に設定と鍵保管を書かない。core-backup の段1設計 決め41。段2設計の実装の監査 BM22）。
fn not_during_restore(app: &App) -> Result<std::sync::RwLockReadGuard<'_, ()>, Event> {
    match app.data_gate.try_read() {
        Ok(g) => Ok(g),
        Err(std::sync::TryLockError::Poisoned(p)) => Ok(p.into_inner()),
        Err(std::sync::TryLockError::WouldBlock) => Err(Event::new(Category::BAK, 16)),
    }
}

/// 控えの処理の取り消し（段1設計 決め43）。動いている利用者の作成・取り込み・引き継ぎの開きを区切りで止める。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn cancel_backup(app: &App) {
    app.backup_cancel.lock().unwrap().request();
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct DestinationsView {
    pub configured: Vec<DestStatus>,
    pub detected: Vec<Detected>,
    pub has_recovery_key: bool,
    pub has_kit: bool,
    /// この端末に回復の鍵の秘密鍵が揃っていない（合言葉を1度入れる。BAK-013。決め33）。
    pub needs_unlock: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct AddedDestination {
    pub dest: Dest,
    /// 初めての置き場で回復の鍵を作った時だけ（緊急キットの印刷へ）。
    pub recovery_secret: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SecretInput {
    Passphrase { value: String },
    RecoveryKey { value: String },
}

/// 前に開いた引き継ぎ（決め31）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct SuccessorEntry {
    pub name: String,
    pub notice_code: Option<String>,
    pub opened_at: Option<String>,
}

fn has_kit(app: &App) -> bool {
    app.settings
        .get(core_backup::keys::HAS_KIT)
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn backup_destinations(app: &App) -> DestinationsView {
    let env = app.backup_env();
    let d = Destinations::new(&env);
    let has_recovery_key = RecoveryKey::from_settings(&env).is_some();
    DestinationsView {
        configured: d.list(),
        detected: d.detect().unwrap_or_default(),
        has_recovery_key,
        has_kit: has_kit(app),
        needs_unlock: has_recovery_key && RecoveryKey::ready(&env).is_err(),
    }
}

/// 置き場を足す。`Device` は core-sync の `backup_folder(device)` の場所（段1設計 8）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn add_destination(
    app: &App,
    kind: DestKind,
    path: Option<&Path>,
) -> Result<AddedDestination, Event> {
    let _gate = not_during_restore(app)?;
    let env = app.backup_env();
    let path: PathBuf = match (&kind, path) {
        (DestKind::Device { device_id }, _) => {
            let node = app
                .sync_node()
                .ok_or_else(|| Event::new(Category::SYN, 1))?;
            let id = core_common::ids::DeviceId::parse(device_id)?;
            core_sync::sync::Sync::new(&node).backup_folder(id)
        }
        (_, Some(p)) => p.to_path_buf(),
        (_, None) => return Err(inp(20)),
    };
    let had_key = RecoveryKey::from_settings(&env).is_some();
    let (dest, secret) = Destinations::new(&env).add(kind, &path)?;
    let recovery_secret = if !had_key {
        secret.map(|s| s.to_string())
    } else {
        None
    };
    Ok(AddedDestination {
        dest,
        recovery_secret,
    })
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn remove_destination(app: &App, id: &str) -> Result<(), Event> {
    let _gate = not_during_restore(app)?;
    Destinations::new(&app.backup_env()).remove(id)
}

/// 合言葉の強さ（第8章 5.2 の1。B-245）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn check_passphrase(app: &App, passphrase: &str) -> Strength {
    StandardPolicy::load(&app.assets_dir).check(passphrase, has_kit(app))
}

/// 控えに入れる原本の見積もり（数と大きさ。G-05 の「初回の控えに原本を含める」の窓。第8章 5.5、第10章 3.6。段1設計
/// 決め93）。読むだけなので控えの取り込みの門は取らない（core-backup の段2設計 BE5）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn backup_originals_estimate(app: &App) -> core_backup::writer::OriginalsEstimate {
    Writer::new(&app.backup_env()).originals_estimate()
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn set_backup_options(app: &App, include_originals: bool) -> Result<(), Event> {
    let _gate = not_during_restore(app)?;
    app.settings.set(
        core_backup::keys::INCLUDE_ORIGINALS,
        serde_json::Value::Bool(include_originals),
    )
}

/// 「今すぐバックアップ」。合言葉があれば回復の鍵を包み直して添える。差分（連なりが無ければ core-backup が
/// 全体にする。段2設計の監査 BM9）。書き出し・登録の途中なら終わるまで待つ（第8章 5.2 の2）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn create_backup(
    app: &App,
    dest_id: &str,
    passphrase: Option<&str>,
) -> Result<BackupOutcome, Event> {
    let env = app.backup_env();
    if let Some(p) = passphrase {
        if !check_passphrase(app, p).accepted {
            return Err(Event::new(Category::BAK, 2));
        }
    }
    let dest = Destinations::new(&env)
        .all()
        .into_iter()
        .find(|d| d.id == dest_id)
        .ok_or_else(|| Event::new(Category::BAK, 9))?;
    // 利用者の控えの処理（決め43）：裏の控えを止め、門の読みの鍵を1度だけ持ち、他の処理の終わりを待つ
    let (_active, cancel) = begin_user_backup(app);
    app.events().progress("backup", 0, 1, None);
    let r = (|| {
        let _gate = wait_for(&cancel, || match app.data_gate.try_read() {
            Ok(g) => Some(g),
            Err(std::sync::TryLockError::Poisoned(p)) => Some(p.into_inner()),
            Err(std::sync::TryLockError::WouldBlock) => None,
        })?;
        // 回復の鍵と合言葉の包みは門の中で書く（取り込みの間に設定と鍵保管を書かない。決め41。実装の監査 BM22）
        if RecoveryKey::from_settings(&env).is_none() {
            RecoveryKey::setup(&env)?;
        }
        if let Some(p) = passphrase {
            set_passphrase(&env, p)?;
        }
        wait_quiet(app, &cancel)?;
        Writer::new(&env)
            .with_job(user_job(app, "backup", &cancel))
            .create(&dest, Kind::Diff)
    })();
    // 進みの表示を閉じる（成功・失敗・取り消しのどれでも）
    app.events().progress("backup", 1, 1, None);
    if matches!(r, Ok(BackupOutcome::Written { .. })) {
        crate::osbridge::notify_text(app, "backup");
    }
    // 変わった原本を入れなかった時は、原本の確かめを回して知らせと G-12 の印を出す（錠を放した後。段1設計 決め129）
    if let Ok(BackupOutcome::Written { file }) = &r {
        if !file.originals_skipped.is_empty() {
            let _ = crate::jobs::BackgroundJobs::verify_originals(&app.arc());
        }
    }
    r
}

/// B-240：自動の控えは切れない（第10章 10）。戻りは常に真。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn set_backup_schedule(app: &App, on: bool) -> bool {
    Scheduler::new(&app.backup_env()).schedule(on)
}

/// 緊急キット（PDF）。キャッシュに書き、場所を返す（印刷は画面）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn emergency_kit(app: &App) -> Result<PathBuf, Event> {
    let _gate = not_during_restore(app)?;
    let env = app.backup_env();
    let secret = RecoveryKey::secret(&env)?;
    let dests = Destinations::new(&env).all();
    let fonts = app.fonts();
    let pdf = EmergencyKit::emergency_kit(&secret, &dests, &fonts, &app.app_version)?;
    let dir = app.paths.cache_dir().join("kit");
    std::fs::create_dir_all(&dir).map_err(|_| crate::sto(6))?;
    let p = dir.join("emergency-kit.pdf");
    core_common::atomic::replace_file(&p, &pdf).map_err(|_| crate::sto(6))?;
    app.settings
        .set(core_backup::keys::HAS_KIT, serde_json::Value::Bool(true))?;
    Ok(p)
}

use crate::osbridge::os_verify;

/// 控えから戻す（第8章 5.3。決め21〜23・28・41）。選んだファイルの時点まで、同じ連なりの全体と差分を順に当てる。
/// `merge` が無ければ core-backup の分類に従い、違うルートなら BAK-007（呼ぶ側が選び直す）。`stop_at_gap` は
/// BAK-010 の後に欠けの手前までで戻すか。取り込みの間は同期を止め、裏の処理をデータの門で待たせる。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn restore_backup(
    app: &App,
    path: &Path,
    secret: &SecretInput,
    merge: Option<MergePolicy>,
    stop_at_gap: bool,
) -> Result<RestoreReport, Event> {
    // 引き継ぎの窓では戻さない（鍵を入れられる。段2設計の監査 BM8）
    if app.successor.is_some() {
        return Err(inp(19));
    }
    Guard::scope(app, path)?;
    os_verify(app, "restore")?;
    let env = app.backup_env();
    let s = match secret {
        SecretInput::Passphrase { value } => Secret::Passphrase(value),
        SecretInput::RecoveryKey { value } => Secret::RecoveryKey(value),
    };
    // 利用者の控えの処理（決め43）：裏の控えを止め、門の書きの鍵を取れるまで待つ（待つ間も取り消せる）
    let (_active, cancel) = begin_user_backup(app);
    app.events().progress("restore", 0, 1, None);
    let gate = match wait_for(&cancel, || match app.data_gate.try_write() {
        Ok(g) => Some(g),
        Err(std::sync::TryLockError::Poisoned(p)) => Some(p.into_inner()),
        Err(std::sync::TryLockError::WouldBlock) => None,
    }) {
        Ok(g) => g,
        Err(e) => {
            app.events().progress("restore", 1, 1, None);
            return Err(e);
        }
    };
    if let Some(node) = app.sync.lock().unwrap().take() {
        node.shutdown();
    }
    let r = Reader::new(&env)
        .with_job(user_job(app, "restore", &cancel))
        .restore(path, &s, merge, stop_at_gap);
    // 戻した記録は記憶の索引・履歴・開いた作業に無い。捨てて次に使う時に読み直す（core-store の段1設計 決め42）
    app.work_index.invalidate();
    app.history.clear();
    app.open_sessions.lock().unwrap().clear();
    app.open_templates.lock().unwrap().clear();
    drop(gate);
    app.events().progress("restore", 1, 1, None);
    let r = match r {
        Ok(r) => r,
        Err(e) => {
            app.arc().start_sync();
            return Err(e);
        }
    };
    if r.keys_imported {
        app.identity.reload()?;
        app.set_state(if app.consent.is_consented(&app.ref_store) {
            AppState::Normal
        } else {
            AppState::NoConsent
        });
    }
    app.arc().start_sync();
    app.events().notice(
        "notice.restored",
        None,
        vec![("rows", core_common::error::Arg::Number(r.rows_added as i64))],
    );
    // 控えの身元を入れた結果と入れなかった理由（台帳の AUT-013・014 の「入れずに知らせる」。段1設計 決め99）
    crate::jobs::BackgroundJobs::identity_notices(
        &app.arc(),
        r.identity,
        r.identity_error.as_deref(),
    );
    Ok(r)
}

/// 緊急キットの QR（画像）から回復の鍵。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn decode_recovery_qr(app: &App, image: &Path) -> Result<String, Event> {
    // QR の画像を読む口は1つ（範囲・上限の確かめを含む。段2設計 CL73）
    match crate::commands::os::read_qr_image(app, image)? {
        AppUrl::Recovery { age_secret_key } => Ok(age_secret_key.to_string()),
        _ => Err(inp(7)),
    }
}

/// 引き継ぎの窓の名（`[a-z0-9-]` の1〜32字。殻の `--successor` と同じ規則）。
pub fn valid_successor_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 32
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// 引き継ぎの窓の識別子（置き場・単一起動の鍵・鍵保管の service。決め31）。
pub fn successor_identifier(name: &str) -> String {
    format!("{APP_IDENTIFIER}.successor.{name}")
}

/// 本人のアプリから、引き継ぎを別の窓・別の置き場で開く（第1章 13。決め31）。控えのファイルと回復の鍵は
/// 引き継ぎの窓の G-06 で受ける（起動の引数に載せない）。`name` が無ければ新しい名で開く。戻りは名。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn open_successor_window(app: &App, name: Option<String>) -> Result<String, Event> {
    if app.successor.is_some() {
        return Err(inp(19));
    }
    let name = match name {
        Some(n) if valid_successor_name(&n) => n,
        Some(_) => return Err(inp(24)),
        None => {
            os_verify(app, "successor")?;
            uuid::Uuid::now_v7().simple().to_string()[20..].to_string()
        }
    };
    // AppImage は current_exe が一時の mount の中なので、AppImage のファイルの道で起動する
    let exe = std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .or_else(|| std::env::current_exe().ok())
        .ok_or_else(|| crate::sto(6))?;
    std::process::Command::new(exe)
        .arg("--successor")
        .arg(&name)
        .spawn()
        .map_err(|_| crate::sto(6))?;
    Ok(name)
}

/// 前に開いた引き継ぎ（データの置き場の親から `<識別子>.successor.*` を挙げ、各 `state/successor` の印を読む）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn list_successors(app: &App) -> Vec<SuccessorEntry> {
    let Some(parent) = app.paths.data_dir().parent() else {
        return Vec::new();
    };
    let prefix = format!("{APP_IDENTIFIER}.successor.");
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(parent) else {
        return out;
    };
    for e in rd.flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        let Some(name) = n.strip_prefix(&prefix) else {
            continue;
        };
        if !valid_successor_name(name) {
            continue;
        }
        let marker: serde_json::Value = std::fs::read(e.path().join("state").join("successor"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        out.push(SuccessorEntry {
            name: name.to_string(),
            notice_code: marker
                .get("notice_code")
                .and_then(|v| v.as_str())
                .map(String::from),
            opened_at: marker
                .get("opened_at")
                .and_then(|v| v.as_str())
                .map(String::from),
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// 引き継ぎを消す（その置き場・cache・log と鍵保管の項目。引き継ぐ人の記録には触れない）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn remove_successor(app: &App, name: &str) -> Result<(), Event> {
    if app.successor.is_some() || !valid_successor_name(name) {
        return Err(inp(24));
    }
    let id = successor_identifier(name);
    for root in [
        app.paths.data_dir(),
        app.paths.cache_dir(),
        app.paths.log_dir(),
    ] {
        if let Some(parent) = root.parent() {
            let p = parent.join(&id);
            if p.is_dir() {
                std::fs::remove_dir_all(&p).map_err(|_| crate::sto(6))?;
            }
        }
    }
    if core_identity::keystore::OsStore::available() {
        let _ = core_identity::keystore::Keystore::os(&id).wipe_keys();
    }
    Ok(())
}

/// 引き継ぎとして開く（引き継ぎの窓の中だけ。読み取り専用。第1章 13、第8章 5.3。決め31）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn open_as_successor(
    app: &App,
    path: &Path,
    recovery_key: &str,
) -> Result<RestoreReport, Event> {
    if app.successor.is_none() {
        return Err(inp(19));
    }
    Guard::scope(app, path)?;
    // 利用者の控えの処理（決め43）：門の書きの鍵、進みと取り消し
    let (_active, cancel) = begin_user_backup(app);
    app.events().progress("restore", 0, 1, None);
    let r = wait_for(&cancel, || match app.data_gate.try_write() {
        Ok(g) => Some(g),
        Err(std::sync::TryLockError::Poisoned(p)) => Some(p.into_inner()),
        Err(std::sync::TryLockError::WouldBlock) => None,
    })
    .and_then(|_gate| {
        Reader::new(&app.backup_env())
            .with_job(user_job(app, "restore", &cancel))
            .open_as_successor(path, recovery_key)
    });
    app.events().progress("restore", 1, 1, None);
    let r = r?;
    app.work_index.invalidate();
    let _ = app.identity.reload();
    app.set_state(AppState::Successor);
    Ok(r)
}

/// この端末に回復の鍵の秘密鍵が無い時（別の端末で作り直した等）、合言葉で入れる（BAK-013。決め33）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn unlock_backup_key(app: &App, passphrase: &str) -> Result<(), Event> {
    let _gate = not_during_restore(app)?;
    RecoveryKey::unlock(&app.backup_env(), passphrase)
}

/// 回復の鍵を作り直す（第8章 5.1、第10章 10。決め36）。戻りは緊急キットに渡す秘密鍵。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn recreate_recovery_key(app: &App, passphrase: &str) -> Result<String, Event> {
    let _gate = not_during_restore(app)?;
    Ok(RecoveryKey::recreate(&app.backup_env(), passphrase)?.to_string())
}
