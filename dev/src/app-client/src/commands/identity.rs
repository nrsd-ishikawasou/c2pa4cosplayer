// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-281：G-03・G-04（第2章 2.1、第10章 3.6 の合言葉の窓）。

use core_backup::passphrase::{PassphrasePolicy, StandardPolicy, Strength};
use core_common::algo::WhatwgNormalizer;
use core_common::error::Event;
use core_identity::keystore::KeystoreStatus;
use core_identity::validator::{Field, IdentityInput as Input, Normalized, Validator};
use core_rights::{NoticeLevel, NoticeText, RightsText};
use serde::{Deserialize, Serialize};

use crate::{inp, App, AppState};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct FieldErrorView {
    /// 画面の欄の名（`handle`、`role`、`accounts[<番号>]`、一覧の誤りは `accounts`。段1設計 決め100 (d)）。
    pub field: String,
    pub number: String,
    /// 形の合わない主な投稿先の URL の例（INP-011。第2章 2.3。core-identity の決め39）。
    #[serde(default)]
    pub example: Option<String>,
}

/// core-identity の欄を画面の欄の名に（G-03 の `fieldError` の引き方。Debug の字を画面に出さない。8.6）。
fn field_name(f: &Field) -> String {
    match f {
        Field::Handle => "handle".into(),
        Field::Role => "role".into(),
        Field::Account(i) => format!("accounts[{i}]"),
        Field::Accounts => "accounts".into(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct Validated {
    pub ok: bool,
    pub handle: Option<String>,
    pub accounts: Vec<String>,
    pub errors: Vec<FieldErrorView>,
    /// 受け付けるが主な投稿先でない告知先アカウントの、入力の並びの番号（画面が確かめの一言を出す。第2章 2.3）。
    #[serde(default)]
    pub unknown_hosts: Vec<u32>,
}

fn rules(app: &App) -> Vec<core_common::url::PlatformRule> {
    app.ref_store
        .current()
        .map(|b| b.platform_rules())
        .unwrap_or_default()
}

fn normalize(app: &App, input: &Input) -> Result<Normalized, Vec<FieldErrorView>> {
    Validator::validate_input(input, &WhatwgNormalizer, &rules(app)).map_err(|errs| {
        errs.into_iter()
            .map(|e| FieldErrorView {
                field: field_name(&e.field),
                number: e.reason.number_text(),
                example: e.reason.args.iter().find_map(|a| match a {
                    core_common::error::Arg::Text(t) => Some(t.clone()),
                    _ => None,
                }),
            })
            .collect()
    })
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn validate_identity_input(app: &App, input: &Input) -> Validated {
    // 誤りの時も知らないホストの一言は出す（入力から別に数える。段2設計 CL13）
    let unknown_hosts = Validator::unknown_hosts(input, &WhatwgNormalizer, &rules(app))
        .into_iter()
        .map(|i| i as u32)
        .collect();
    match normalize(app, input) {
        Ok(n) => Validated {
            ok: true,
            handle: Some(n.handle),
            accounts: n.accounts.iter().map(|a| a.url.canonical.clone()).collect(),
            errors: vec![],
            unknown_hosts,
        },
        Err(errors) => Validated {
            ok: false,
            handle: None,
            accounts: vec![],
            errors,
            unknown_hosts,
        },
    }
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn identity_draft_save(app: &App, input: &Input) -> Result<(), Event> {
    app.identity.draft_save(input)
}
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn identity_draft_load(app: &App) -> Option<Input> {
    app.identity.draft_load()
}

/// 初回の3段：確かめ → 鍵と証明書 → 告知コード（第2章 2.1）。通れば状態を通常（同意なし）に。
/// `create_identity` の戻り（段1設計 19）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct IdentityCreated {
    pub notice_code: String,
    pub handle: String,
    pub signing_serial: String,
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn create_identity(app: &App, input: &Input) -> Result<IdentityCreated, Event> {
    // 形の確かめは画面が先に行う。通らない入力は引数の誤り（段1設計 決め44）
    let n = normalize(app, input).map_err(|_| inp(24))?;
    let id = app.identity.create(&n)?;
    app.identity.draft_clear();
    app.arc().start_sync();
    app.set_state(if app.consent.is_consented(&app.ref_store) {
        AppState::Normal
    } else {
        AppState::NoConsent
    });
    Ok(IdentityCreated {
        notice_code: id.notice_code.display(),
        handle: id.handle,
        signing_serial: id.signing_serial,
    })
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn keystore_status(app: &App) -> KeystoreStatus {
    app.keystore.status()
}

/// Linux の合言葉のファイルを新しく始める（第2章 7.5。core-identity の段1設計 決め17）：強さは core-backup の規則
/// （B-245）で確かめてから。既にあるファイルは上書きせず、解除と同じになる。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn set_keystore_passphrase(app: &App, passphrase: &str) -> Result<Strength, Event> {
    let strength = StandardPolicy::load(&app.assets_dir).check(passphrase, false);
    if !strength.accepted {
        return Err(Event::new(core_common::error::Category::BAK, 2));
    }
    app.keystore.create(passphrase)?;
    app.arc().start_sync();
    Ok(strength)
}

/// 合言葉で守る保管へ替えられるか（第2章 7.5・8 の1行目。段1設計 決め106 (b)）：Linux で、署名の情報が無く、今の鍵保管が
/// OS の鍵保管の時だけ真。G-03 は鍵保管に書けない時（AUT-001・002）にこれを聞いてボタンを出す。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn keystore_can_use_file(app: &App) -> bool {
    cfg!(target_os = "linux")
        && app.keystore.status() == KeystoreStatus::Os
        && app.identity.current().is_none()
}

/// 鍵保管を合言葉で守るファイルへ替える（決め106 (b)。core-identity の決め40）。替えた後の状態（`file_unset`）を返し、
/// G-03 は既にある合言葉の欄の道（`set_keystore_passphrase` → `create_identity`）に進む。替えられない時は AUT-018。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn use_passphrase_keystore(app: &App) -> Result<KeystoreStatus, Event> {
    if !keystore_can_use_file(app) {
        return Err(Event::new(core_common::error::Category::AUT, 18));
    }
    let next = app
        .keystore
        .switch_to_file(core_identity::keystore::FileStore::new(
            app.paths.data_dir(),
        ))?;
    drop_portal_marker(app.paths.data_dir())?;
    Ok(next)
}

/// Flatpak の版で portal が取れずに合言葉の保管を選んだ時、鍵の無い portal の印が残っていると、次の起動で合言葉の鍵の
/// ファイルを portal の字で解こうとして読めない。印を消す（無ければ何もしない。core-identity の段1設計 決め43）。
pub(crate) fn drop_portal_marker(data_dir: &std::path::Path) -> Result<(), Event> {
    let marker = core_identity::keystore::portal_marker(data_dir);
    if marker.exists() {
        std::fs::remove_file(&marker)
            .map_err(|_| Event::new(core_common::error::Category::AUT, 1))?;
    }
    Ok(())
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn unlock_keystore(app: &App, passphrase: &str) -> Result<(), Event> {
    app.keystore.unlock(passphrase)?;
    app.arc().start_sync();
    Ok(())
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn notice_code(app: &App) -> Result<String, Event> {
    app.identity
        .current()
        .map(|i| i.notice_code.display())
        .ok_or_else(|| Event::new(core_common::error::Category::AUT, 2))
}

/// 告知の文例（短・中・長）と投稿先の上限（第5章 6、第2章 2.2）。`registration` は利用者が持つ作品登録番号（任意。
/// 長の段の「作品登録番号」の行に入る。空白だけなら無し。保存しない。第5章 6.1。段1設計 決め122）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn notice_texts(
    app: &App,
    level: NoticeLevel,
    lang: &str,
    platform: Option<&str>,
    registration: Option<&str>,
) -> Result<NoticeText, Event> {
    let registration = registration.map(str::trim).filter(|r| !r.is_empty());
    let id = app
        .identity
        .current()
        .ok_or_else(|| Event::new(core_common::error::Category::AUT, 2))?;
    let bundle = app.bundle()?;
    let limit = platform.and_then(|p| {
        bundle
            .platforms()
            .into_iter()
            .find(|r| r.id == p)
            .and_then(|r| r.profile_limit)
    });
    RightsText::notice_texts(
        level,
        lang,
        &id.handle,
        &id.notice_code.display(),
        platform,
        limit,
        registration,
        &bundle,
    )
}
