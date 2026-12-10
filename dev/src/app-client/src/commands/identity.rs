// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-281：G-03・G-04（第2章 2.1、第10章 3.6 の合言葉の窓）。

use core_backup::passphrase::{PassphrasePolicy, StandardPolicy, Strength};
use core_common::algo::WhatwgNormalizer;
use core_common::error::Event;
use core_identity::keystore::KeystoreStatus;
use core_identity::validator::{IdentityInput as Input, Normalized, Validator};
use core_rights::{NoticeLevel, NoticeText, RightsText};
use serde::{Deserialize, Serialize};

use crate::{inp, App, AppState};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct FieldErrorView {
    pub field: String,
    pub number: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct Validated {
    pub ok: bool,
    pub handle: Option<String>,
    pub accounts: Vec<String>,
    pub errors: Vec<FieldErrorView>,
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
                field: format!("{:?}", e.field),
                number: e.reason.number_text(),
            })
            .collect()
    })
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn validate_identity_input(app: &App, input: &Input) -> Validated {
    match normalize(app, input) {
        Ok(n) => Validated {
            ok: true,
            handle: Some(n.handle),
            accounts: n.accounts.iter().map(|a| a.url.canonical.clone()).collect(),
            errors: vec![],
        },
        Err(errors) => Validated {
            ok: false,
            handle: None,
            accounts: vec![],
            errors,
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

/// 告知の文例（短・中・長）と投稿先の上限（第5章 6、第2章 2.2）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn notice_texts(
    app: &App,
    level: NoticeLevel,
    lang: &str,
    platform: Option<&str>,
) -> Result<NoticeText, Event> {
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
        None,
        &bundle,
    )
}
