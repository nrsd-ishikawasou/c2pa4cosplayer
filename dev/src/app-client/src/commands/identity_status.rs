// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-289：G-19（第2章 3.4・3.6・6・7）。

use std::path::Path;

use core_common::algo::WhatwgNormalizer;
use core_common::error::Event;
use core_identity::identity::{Change, Epoch, ExpiryStatus, PastRoot, RotateReason};
use core_identity::validator::{IdentityInput as Input, Validator};
use core_net::limits::Target;
use core_net::scheduler::JobKind;
use core_sign::inspector::Inspector;
use serde::{Deserialize, Serialize};

use crate::guard::Guard;
use crate::App;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct IdentityStatus {
    pub handle: String,
    pub notice_code: String,
    pub role: String,
    pub accounts: Vec<String>,
    pub signing_serial: String,
    pub expiry: String,
    pub epoch: Option<Epoch>,
    pub past_roots: Vec<PastRoot>,
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn identity_status(app: &App) -> Result<IdentityStatus, Event> {
    let id = app
        .identity
        .current()
        .ok_or_else(|| Event::new(core_common::error::Category::AUT, 2))?;
    Ok(IdentityStatus {
        handle: id.handle,
        notice_code: id.notice_code.display(),
        role: format!("{:?}", id.role).to_ascii_lowercase(),
        accounts: id
            .accounts
            .iter()
            .map(|a| a.url.canonical.clone())
            .collect(),
        signing_serial: id.signing_serial,
        expiry: match app.identity.expiry_status() {
            ExpiryStatus::Ok => "ok",
            ExpiryStatus::Warn19 => "warn19",
            ExpiryStatus::Stop20 => "stop20",
        }
        .into(),
        epoch: app.identity.epoch_info(),
        past_roots: app.identity.past_roots(),
    })
}

/// 入力の変更（第2章 3.4）：署名用の証明書を作り直し、履歴に残す。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn update_identity(app: &App, input: &Input) -> Result<IdentityStatus, Event> {
    let rules = app
        .ref_store
        .current()
        .map(|b| b.platform_rules())
        .unwrap_or_default();
    let n =
        Validator::validate_input(input, &WhatwgNormalizer, &rules).map_err(|_| crate::inp(24))?;
    app.identity.update_profile(&n)?;
    identity_status(app)
}

/// 個人のルートの作り直し（第2章 3.6、7.2）。作り直しの行は次の同期で他の端末へ。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn rotate_root(app: &App, reason: RotateReason) -> Result<IdentityStatus, Event> {
    app.identity.rotate_root(reason)?;
    let a = app.arc();
    app.scheduler.schedule(
        JobKind::DeviceSync,
        Target::Direct,
        std::sync::Arc::new(move || {
            crate::jobs::BackgroundJobs::device_sync(&a);
            Ok(())
        }),
    );
    identity_status(app)
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn identity_history(app: &App) -> Result<Vec<HistoryEntry>, Event> {
    Ok(app
        .identity
        .history()?
        .into_iter()
        .map(|change| {
            // 作り直しの行は新しいルートの告知コード（証明書の base64 を画面に出さない。段2設計 3b、ui の決め27）
            let new_notice_code = (change.field == "root")
                .then(|| change.after.get("cert").and_then(|c| c.as_str()))
                .flatten()
                .and_then(|b| {
                    use base64::Engine as _;
                    base64::engine::general_purpose::STANDARD.decode(b).ok()
                })
                .and_then(|der| core_store::jws::spki_der_of(&der).ok())
                .map(|spki| core_common::ids::NoticeCode::from_spki_der(&spki).display());
            HistoryEntry {
                change,
                new_notice_code,
            }
        })
        .collect())
}

/// 変更の履歴の1行と、作り直しの行の新しい告知コード（画面の示し方。段2設計 3b）。
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct HistoryEntry {
    pub change: Change,
    pub new_notice_code: Option<String>,
}

/// 控えにも作品データにも無い過去のルートを、自分の出力の画像から取り出す（第2章 3.6）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn add_past_root_from_image(app: &App, path: &Path) -> Result<PastRoot, Event> {
    Guard::scope(app, path)?;
    let insp = Inspector::inspect(path, Some(&app.identity), None, &[], None)?;
    let signer = insp.signer.ok_or_else(|| crate::inp(25))?;
    let root = signer
        .cert_chain_der
        .last()
        .cloned()
        .ok_or_else(|| crate::inp(25))?;
    let spki = core_store::jws::spki_der_of(&root)?;
    let code = core_common::ids::NoticeCode::from_spki_der(&spki).display();
    use base64::Engine as _;
    let p = PastRoot {
        schema: "nrsd.past_root/1".into(),
        cert: base64::engine::general_purpose::STANDARD.encode(&root),
        notice_code: code,
        period_start: signer.time.clone().unwrap_or_default(),
        period_end: signer.time.unwrap_or_default(),
        reason: RotateReason::LostWithoutBackup,
        suspected_leak: false,
        unverifiable: true,
    };
    app.identity.add_past_root(&p)?;
    Ok(p)
}
