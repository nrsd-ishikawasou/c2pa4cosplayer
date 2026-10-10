// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-290：G-20（第9章 2.3・5、第10章 10）。

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use core_common::error::Event;
use core_common::ids::DeviceId;
use core_common::url::AppUrl;
use core_sync::codephrase::CodePhrase;
use core_sync::link::{Link, LinkSource};
use core_sync::peers::Device;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::guard::Guard;
use crate::kit::{KitReport, PortableKit};
use crate::updater::{Staged, Updater};
use crate::wipe::{RetentionNotice, Wipe, WipeReport};
use crate::{inp, keys, App, AppState};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SettingView {
    pub key: String,
    pub value: Value,
    pub is_default: bool,
    pub device_scoped: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QrView {
    pub url: String,
    pub svg: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TsaAccount {
    pub id: String,
    pub name: String,
    pub url: String,
}

/// 第10章 10 の全項目（既定を含む）。
pub fn get_settings(app: &App) -> Vec<SettingView> {
    let set = app.settings.all();
    let mut keys: Vec<String> = set.keys().cloned().collect();
    for k in core_store::defaults::KEYS {
        if !keys.iter().any(|x| x == k) {
            keys.push(k.to_string());
        }
    }
    keys.sort();
    keys.into_iter()
        .map(|k| {
            let (value, is_default) = match set.get(&k) {
                Some(e) => (e.value.clone(), false),
                None => (
                    core_store::defaults::default_for(&k).unwrap_or(Value::Null),
                    true,
                ),
            };
            SettingView {
                device_scoped: core_store::settings::Settings::is_device_scoped(&k),
                key: k,
                value,
                is_default,
            }
        })
        .collect()
}

pub fn set_setting(app: &App, key: &str, value: Value) -> Result<(), Event> {
    if key.is_empty() || key.starts_with("device.update.staged") {
        return Err(inp(1));
    }
    app.settings.set(key, value)
}

pub fn open_log_dir(app: &App) -> Result<(), Event> {
    let p = app.paths.log_dir().to_string_lossy().to_string();
    app.os.open_url(&format!("file://{p}"))
}

fn qr_view(url: &AppUrl) -> Result<QrView, Event> {
    let code = core_common::qr::encode(url)?;
    Ok(QrView {
        url: url.to_url(),
        svg: code.to_svg(),
    })
}

/// 新しい端末に出す QR（第8章 5.4）。合い言葉も返す（QR を見せ合えない時）。
pub fn device_link_qr(app: &App) -> Result<(QrView, String), Event> {
    let node = app
        .sync_node()
        .ok_or_else(|| Event::new(core_common::error::Category::SYN, 1))?;
    let link = Link::new(&node);
    let qr = qr_view(&link.link_qr())?;
    let phrase = link.link_phrase()?;
    Ok((qr, phrase.phrase()))
}

/// 既存の端末が読む（QR の URL か合い言葉）。
pub fn link_device(app: &App, source: &str) -> Result<Device, Event> {
    let node = app
        .sync_node()
        .ok_or_else(|| Event::new(core_common::error::Category::SYN, 1))?;
    let src = if source.starts_with(core_common::url::APP_SCHEME) {
        LinkSource::Qr(AppUrl::parse(source)?)
    } else {
        LinkSource::Phrase(CodePhrase::parse(source)?)
    };
    Link::new(&node).link_from(src)
}

pub fn devices(app: &App) -> Vec<Device> {
    app.sync_node()
        .map(|n| Link::new(&n).devices())
        .unwrap_or_default()
}

pub fn remove_device(app: &App, id: &str) -> Result<bool, Event> {
    let node = app
        .sync_node()
        .ok_or_else(|| Event::new(core_common::error::Category::SYN, 1))?;
    Link::new(&node).remove_device(DeviceId::parse(id)?)
}

pub fn portable_kit(app: &Arc<App>, dest: &Path) -> Result<KitReport, Event> {
    Guard::allow(app, std::slice::from_ref(&dest.to_path_buf()));
    PortableKit::portable_kit(app, dest)
}

pub fn import_update_file(app: &Arc<App>, path: &Path) -> Result<Staged, Event> {
    Guard::allow(app, std::slice::from_ref(&path.to_path_buf()));
    Updater::new(app).import_update_file(path)
}

/// 参照情報の包みをファイルから（TUF の検証は core-ref。timestamp 切れは印だけ）。
pub fn import_reference_file(app: &Arc<App>, path: &Path) -> Result<u32, Event> {
    Guard::allow(app, std::slice::from_ref(&path.to_path_buf()));
    let bytes = std::fs::read(path).map_err(|_| crate::sto(6))?;
    match app.fetcher.read().unwrap().import_bundle(&bytes) {
        core_ref::fetch::Outcome::Updated(v) => Ok(v),
        core_ref::fetch::Outcome::UpToDate => Ok(app.ref_store.current_version()),
        core_ref::fetch::Outcome::Rejected(e) => Err(e),
        _ => Err(Event::new(core_common::error::Category::REF, 1)),
    }
}

pub fn tsa_accounts(app: &App) -> Vec<TsaAccount> {
    app.settings
        .get(keys::TSA_ACCOUNTS)
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}

/// 有料の TSA（第3章 4.3）：資格情報は鍵保管、`settings.json` には番号と名前だけ。
pub fn set_tsa_account(
    app: &App,
    id: &str,
    name: &str,
    url: &str,
    user: &str,
    passphrase: &str,
) -> Result<(), Event> {
    url::Url::parse(url).map_err(|_| inp(7))?;
    app.keystore.set_secret(
        &format!("tsa-{id}"),
        format!("{user}:{passphrase}").as_bytes(),
    )?;
    let mut list = tsa_accounts(app);
    list.retain(|a| a.id != id);
    list.push(TsaAccount {
        id: id.into(),
        name: name.into(),
        url: url.into(),
    });
    app.settings.set(
        keys::TSA_ACCOUNTS,
        serde_json::to_value(list).map_err(|_| inp(1))?,
    )
}

pub fn remove_tsa_account(app: &App, id: &str) -> Result<(), Event> {
    let _ = app.keystore.delete_secret(&format!("tsa-{id}"));
    let mut list = tsa_accounts(app);
    list.retain(|a| a.id != id);
    app.settings.set(
        keys::TSA_ACCOUNTS,
        serde_json::to_value(list).map_err(|_| inp(1))?,
    )
}

pub fn retention_notice(app: &Arc<App>) -> RetentionNotice {
    Wipe::retention_notice(app)
}

/// 第9章 2.3。終わったら呼ぶ側が終了する。
pub fn wipe_device(app: &Arc<App>, confirm_word: &str) -> Result<WipeReport, Event> {
    Wipe::wipe_device(app, confirm_word)
}

/// 同意の変更（第12章 DD-12-3）。
pub fn consent(app: &Arc<App>, accept: bool) -> Result<AppState, Event> {
    let version = app
        .consent
        .terms_current(&app.ref_store)
        .map(|t| t.version)
        .unwrap_or_else(|| "0".into());
    super::startup::record_consent(app, &version, accept)
}

/// 設定の値の一覧を鍵で引く（画面の便宜）。
pub fn settings_map(app: &App) -> BTreeMap<String, Value> {
    get_settings(app)
        .into_iter()
        .map(|s| (s.key, s.value))
        .collect()
}
