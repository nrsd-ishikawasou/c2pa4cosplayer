// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-282：G-05・G-06（第1章 7.7、第8章 5）。

use std::path::{Path, PathBuf};

use core_backup::container::Secret;
use core_backup::destinations::{Dest, DestKind, DestStatus, Destinations, Detected};
use core_backup::kit::EmergencyKit;
use core_backup::manifest::BackupKind as Kind;
use core_backup::passphrase::{PassphrasePolicy, StandardPolicy, Strength};
use core_backup::reader::{MergePolicy, Reader, RestoreReport};
use core_backup::recovery::{set_passphrase, RecoveryKey};
use core_backup::scheduler::Scheduler;
use core_backup::writer::{BackupFile, Writer};
use core_common::error::Event;
use core_common::url::AppUrl;
use serde::{Deserialize, Serialize};

use crate::events::Event as Ev;
use crate::guard::Guard;
use crate::{inp, App, AppState};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct DestinationsView {
    pub configured: Vec<DestStatus>,
    pub detected: Vec<Detected>,
    pub has_recovery_key: bool,
    pub has_kit: bool,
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

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn backup_destinations(app: &App) -> DestinationsView {
    let env = app.backup_env();
    let d = Destinations::new(&env);
    DestinationsView {
        configured: d.list(),
        detected: d.detect().unwrap_or_default(),
        has_recovery_key: RecoveryKey::from_settings(&env).is_some(),
        has_kit: app
            .settings
            .get(core_backup::keys::HAS_KIT)
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
    }
}

/// 置き場を足す。`Device` は core-sync の `backup_folder(device)` の場所（段1設計 8）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn add_destination(
    app: &App,
    kind: DestKind,
    path: Option<&Path>,
) -> Result<AddedDestination, Event> {
    let env = app.backup_env();
    let path: PathBuf = match (&kind, path) {
        (DestKind::Device { device_id }, _) => {
            let node = app
                .sync_node()
                .ok_or_else(|| Event::new(core_common::error::Category::SYN, 1))?;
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
    Destinations::new(&app.backup_env()).remove(id)
}

/// 合言葉の強さ（第8章 5.2 の1。B-245）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn check_passphrase(app: &App, passphrase: &str) -> Strength {
    let has_kit = app
        .settings
        .get(core_backup::keys::HAS_KIT)
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    StandardPolicy::load(&app.assets_dir).check(passphrase, has_kit)
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn set_backup_options(app: &App, include_originals: bool) -> Result<(), Event> {
    app.settings.set(
        core_backup::keys::INCLUDE_ORIGINALS,
        serde_json::Value::Bool(include_originals),
    )
}

/// 「今すぐバックアップ」。合言葉があれば回復の鍵を包み直して添える。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn create_backup(
    app: &App,
    dest_id: &str,
    passphrase: Option<&str>,
) -> Result<BackupFile, Event> {
    let env = app.backup_env();
    if RecoveryKey::from_settings(&env).is_none() {
        RecoveryKey::setup(&env)?;
    }
    if let Some(p) = passphrase {
        let s = check_passphrase(app, p);
        if !s.accepted {
            return Err(Event::new(core_common::error::Category::BAK, 2));
        }
        set_passphrase(&env, p)?;
    }
    let dest = Destinations::new(&env)
        .all()
        .into_iter()
        .find(|d| d.id == dest_id)
        .ok_or_else(|| Event::new(core_common::error::Category::BAK, 9))?;
    app.events().progress("backup", 0, 1, None);
    let r = Writer::new(&env).create(&dest, Kind::Full);
    app.events().progress("backup", 1, 1, None);
    if r.is_ok() {
        app.os.notify("backup", "backup.done");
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

/// 控えから戻す（第8章 5.3）。`merge` が無ければ core-backup の分類に従う（違うルートなら呼ぶ側が選び直す）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn restore_backup(
    app: &App,
    path: &Path,
    secret: &SecretInput,
    merge: Option<MergePolicy>,
) -> Result<RestoreReport, Event> {
    Guard::allow(app, std::slice::from_ref(&path.to_path_buf()));
    let env = app.backup_env();
    let s = match secret {
        SecretInput::Passphrase { value } => Secret::Passphrase(value),
        SecretInput::RecoveryKey { value } => Secret::RecoveryKey(value),
    };
    app.events().progress("restore", 0, 1, None);
    let r = Reader::new(&env).restore(path, &s, merge)?;
    // 戻した連鎖の行は作品の索引の記憶に無い。捨てて次に使う時に畳み込む（core-store の段1設計 決め42）
    app.work_index.invalidate();
    app.events().progress("restore", 1, 1, None);
    if r.keys_imported {
        app.identity.reload()?;
        app.arc().start_sync();
        app.set_state(if app.consent.is_consented(&app.ref_store) {
            AppState::Normal
        } else {
            AppState::NoConsent
        });
    }
    app.events().emit(Ev::Notice {
        key: "notice.restored".into(),
        number: None,
        args: vec![core_common::error::Arg::Number(r.rows_added as i64)],
    });
    Ok(r)
}

/// 緊急キットの QR（画像）から回復の鍵。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn decode_recovery_qr(app: &App, image: &Path) -> Result<String, Event> {
    Guard::scope(app, image)?;
    let img = core_image::Decoder::decode(image)?;
    match core_common::qr::decode(&img.to_pixels8())? {
        AppUrl::Recovery { age_secret_key } => Ok(age_secret_key.to_string()),
        _ => Err(inp(7)),
    }
}

/// 引き継ぎとして開く（読み取り専用。第1章 13、第8章 5.3）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn open_as_successor(
    app: &App,
    path: &Path,
    recovery_key: &str,
) -> Result<RestoreReport, Event> {
    Guard::allow(app, std::slice::from_ref(&path.to_path_buf()));
    let r = Reader::new(&app.backup_env()).open_as_successor(path, recovery_key)?;
    app.set_state(AppState::Successor);
    Ok(r)
}
