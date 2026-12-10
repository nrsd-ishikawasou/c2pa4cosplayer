// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-280：G-01・G-02（第1章 7.1、第12章 4.3・6）。

use core_common::error::Event;
use core_ref::consent::ConsentState;
use serde::{Deserialize, Serialize};

use crate::{keys, App, AppState, WebviewInfo};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct StartupState {
    pub state: AppState,
    pub lang: String,
    pub app_version: String,
    pub consented_version: Option<String>,
    pub terms_changed: bool,
    pub keystore_locked: bool,
    pub last_exit_was_clean: bool,
    pub has_identity: bool,
    /// 引き継ぎの窓（本人のアプリと別の置き場。core-backup の段1設計 決め31）。
    pub successor_instance: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct TermsView {
    pub version: Option<String>,
    pub effective_date: Option<String>,
    pub text: Option<String>,
    pub summary: Option<String>,
}

/// B-295 の値を受けて置く（起動の最初に1回）。
/// B-295：起動時の値（殻の `webview_info` の本体）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn webview_info(app: &App, user_agent: String, accept_language: String, lang: String) {
    set_webview_info(
        app,
        WebviewInfo {
            user_agent,
            accept_language,
            lang,
        },
    );
}

pub fn set_webview_info(app: &App, info: WebviewInfo) {
    *app.webview.lock().unwrap() = info;
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn get_startup_state(app: &App) -> StartupState {
    let report = app.startup_report.lock().unwrap().clone();
    let consent = app.consent.consent_state();
    StartupState {
        state: app.state(),
        lang: app.lang_code().to_string(),
        app_version: app.app_version.clone(),
        consented_version: consent.version,
        terms_changed: report.as_ref().is_some_and(|r| r.terms_changed),
        keystore_locked: report.as_ref().is_some_and(|r| r.keystore_locked),
        last_exit_was_clean: report.as_ref().is_none_or(|r| r.last_exit_was_clean),
        has_identity: app.identity.current().is_some(),
        successor_instance: app.successor.is_some(),
    }
}

/// 画面の言語（`ja`・`zh`・`en`・`system`）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn set_language(app: &App, code: &str) -> Result<(), Event> {
    let v = match code {
        "ja" | "zh" | "en" | "system" => code,
        _ => return Err(crate::inp(24)),
    };
    app.settings
        .set(keys::LANGUAGE, serde_json::Value::String(v.into()))
}

/// 今の規約（手元の包み）と全文（画面の言語）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn get_terms(app: &App) -> TermsView {
    let terms = app.consent.terms_current(&app.ref_store);
    let doc = app
        .ref_store
        .current()
        .and_then(|b| b.terms_text(app.lang_code()));
    TermsView {
        version: terms.as_ref().map(|t| t.version.clone()),
        effective_date: terms.as_ref().map(|t| t.effective_date.clone()),
        summary: doc.as_ref().and_then(|d| d.front.get("summary").cloned()),
        text: doc.map(|d| d.body),
    }
}

/// 同意の記録（第12章 4.3）。同意しなければ参照情報の取得だけを止める（DD-12-3）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn record_consent(app: &App, version: &str, accepted: bool) -> Result<AppState, Event> {
    app.consent.consent(&ConsentState {
        version: Some(version.to_string()),
        at: Some(crate::rfc3339(crate::now())),
        declined: !accepted,
        language: Some(app.lang_code().to_string()),
    })?;
    // 身元があれば通常か同意なしへ。初回の前で身元があるのは、リンクで身元を受けた新しい端末（core-sync の決め25）
    if app.identity.current().is_some()
        && matches!(
            app.state(),
            AppState::BeforeFirstRun | AppState::Normal | AppState::NoConsent
        )
    {
        app.set_state(if accepted {
            AppState::Normal
        } else {
            AppState::NoConsent
        });
    }
    Ok(app.state())
}

/// G-01「確かめるだけ使う」（第1章 7 の状態「確かめるだけ」）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn verify_only(app: &App) -> Result<AppState, Event> {
    if app.identity.current().is_some() {
        return Err(crate::inp(19));
    }
    app.settings
        .set(keys::VERIFY_ONLY, serde_json::Value::Bool(true))?;
    app.set_state(AppState::VerifyOnly);
    Ok(AppState::VerifyOnly)
}
