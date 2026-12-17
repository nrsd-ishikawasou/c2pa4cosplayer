// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-290：G-20（第9章 2.3・5、第10章 10）。

use std::collections::BTreeMap;
use std::path::Path;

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
use crate::wipe::{Wipe, WipeNotice, WipeReport};
use crate::{inp, keys, App, AppState};

/// 設定の値（`serde_json::Value` の包み。TypeScript では `unknown`。段1設計 18）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct JsonValue(pub Value);

#[cfg(feature = "bindings")]
impl specta::Type for JsonValue {
    fn definition(types: &mut specta::Types) -> specta::datatype::DataType {
        <core_common::specta::Unknown as specta::Type>::definition(types)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct SettingView {
    pub key: String,
    #[cfg_attr(feature = "bindings", specta(type = core_common::specta::Unknown))]
    pub value: Value,
    pub is_default: bool,
    pub device_scoped: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct QrView {
    pub url: String,
    pub svg: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct TsaAccount {
    pub id: String,
    pub name: String,
    pub url: String,
}

/// 第10章 10 の全項目（既定を含む）。
#[cfg_attr(feature = "bindings", specta::specta)]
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

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn set_setting(app: &App, key: &str, value: JsonValue) -> Result<(), Event> {
    let value = value.0;
    if key.is_empty() || key.starts_with("device.update.staged") {
        return Err(inp(24));
    }
    // OS の本人の確かめを入から切にする時も確かめる（開いた PC の前の他人が切ってから署名できないように。段1設計 決め35）
    if key == "device.identity.os_auth"
        && value.as_bool() == Some(false)
        && app
            .settings
            .get(key)
            .and_then(|v| v.as_bool())
            .unwrap_or(true)
    {
        crate::osbridge::os_verify(app, "settings")?;
    }
    let undo_steps = (key == "edit.undo_steps").then(|| value.as_u64()).flatten();
    app.settings.set(key, value)?;
    // 取り消しの段数は履歴の上限に当てる（第4章 10.4。段1設計 決め98）
    if let Some(n) = undo_steps {
        app.history
            .set_limit(usize::try_from(n).unwrap_or(usize::MAX));
    }
    Ok(())
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn open_log_dir(app: &App) -> Result<(), Event> {
    let p = app.paths.log_dir().to_string_lossy().to_string();
    app.os.open_url(&format!("file://{p}"))
}

/// アプリのデータの場所を開く（第8章 2.1「配置」。第10章 4 の R-8-2-1・10 の「データ」。段1設計 決め94）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn open_data_dir(app: &App) -> Result<(), Event> {
    let p = app.paths.data_dir().to_string_lossy().to_string();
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
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn device_link_qr(app: &App) -> Result<(QrView, String), Event> {
    let node = app
        .sync_node()
        .ok_or_else(|| Event::new(core_common::error::Category::SYN, 1))?;
    let link = Link::new(&node);
    // 身元のある端末は新しい端末として待たない（SYN-008。core-sync の段2設計 3）
    let qr = qr_view(&link.link_qr()?)?;
    let phrase = link.link_phrase()?;
    Ok((qr, phrase.phrase()))
}

/// polkit の無い Linux で、OS の利用者のパスワードで本人を確かめる（PAM。第2章 7.4）。通れば次の1つの確かめを60秒の間
/// 通す（AUT-016 を受けた画面が呼び、同じ命令をやり直す。段1設計 決め35）。違えば AUT-003。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn verify_os_password(app: &App, password: &str) -> Result<(), Event> {
    crate::osbridge::verify_os_password(app, password)
}

/// 既存の端末が読む（QR の URL か合い言葉）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn link_device(app: &App, source: &str) -> Result<Device, Event> {
    // 鍵を渡す端末のリンクの直前に OS の本人の確かめ（第2章 7.4。段1設計 決め35）
    crate::osbridge::os_verify(app, "link")?;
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

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn devices(app: &App) -> Vec<Device> {
    app.sync_node()
        .map(|n| Link::new(&n).devices())
        .unwrap_or_default()
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn remove_device(app: &App, id: &str) -> Result<bool, Event> {
    let node = app
        .sync_node()
        .ok_or_else(|| Event::new(core_common::error::Category::SYN, 1))?;
    Link::new(&node).remove_device(DeviceId::parse(id)?)
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn portable_kit(app: &App, dest: &Path) -> Result<KitReport, Event> {
    Guard::scope(app, dest)?;
    PortableKit::portable_kit(&app.arc(), dest)
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn import_update_file(app: &App, path: &Path) -> Result<Staged, Event> {
    Guard::scope(app, path)?;
    Updater::new(&app.arc()).import_update_file(path)
}

/// 参照情報の包みをファイルから（TUF の検証は core-ref。timestamp 切れは印だけ）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn import_reference_file(app: &App, path: &Path) -> Result<u32, Event> {
    Guard::scope(app, path)?;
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
#[cfg_attr(feature = "bindings", specta::specta)]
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
        serde_json::to_value(list).map_err(|_| crate::sto(6))?,
    )
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn remove_tsa_account(app: &App, id: &str) -> Result<(), Event> {
    let _ = app.keystore.delete_secret(&format!("tsa-{id}"));
    let mut list = tsa_accounts(app);
    list.retain(|a| a.id != id);
    app.settings.set(
        keys::TSA_ACCOUNTS,
        serde_json::to_value(list).map_err(|_| crate::sto(6))?,
    )
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn retention_notice(app: &App) -> WipeNotice {
    Wipe::retention_notice(&app.arc())
}

/// 第9章 2.3。終わったら呼ぶ側が終了する。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn wipe_device(app: &App, confirm_word: &str) -> Result<WipeReport, Event> {
    Wipe::wipe_device(&app.arc(), confirm_word)
}

/// アプリを終える（第9章 2.3 の5。消せなかった物の一覧を示した後の「終了する」。段1設計 決め120）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn exit_app(app: &App) {
    app.os.exit();
}

/// 長い処理の途中の閉じるで「止めて閉じる」を選んだ（第1章 10.5。段1設計 決め173 (D)）。印を立てるだけで、画面は
/// この後に窓を閉じる（殻は確かめを頼まずに閉じる時の流れへ。流れが処理を止めて待つ）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn confirm_close(app: &App) {
    app.closing_confirmed
        .store(true, std::sync::atomic::Ordering::SeqCst);
}

/// 同意の変更（第12章 DD-12-3）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn consent(app: &App, accept: bool) -> Result<AppState, Event> {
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
