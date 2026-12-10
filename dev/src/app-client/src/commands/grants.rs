// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-288：G-18（第2章 5）。

use std::path::Path;
use std::sync::Arc;

use core_common::error::Event;
use core_common::url::AppUrl;
use core_identity::grants::{
    Counterparty, Document, GrantParty as Party, Grants, ImportResult, Scope, Term,
};
use core_sync::codephrase::CodePhrase;
use core_sync::contacts::{ContactSource, Contacts};
use core_sync::node::{Inbound, Node};
use core_sync::peers::Peer;
use core_sync::transfer::{Queued, Transfer};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::events::{Event as Ev, PeerEventKind};
use crate::guard::Guard;
use crate::{inp, App};

fn node(app: &App) -> Result<Arc<Node>, Event> {
    app.sync_node()
        .ok_or_else(|| Event::new(core_common::error::Category::SYN, 1))
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn list_grants(app: &App) -> Vec<Document> {
    Grants::new(&app.identity).list()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct GrantInput {
    pub to: Counterparty,
    pub scope: Scope,
    #[serde(default)]
    pub term: Option<Term>,
    pub text: String,
    #[serde(default)]
    pub renews: Option<String>,
}

/// 承認書（第2章 5.1）。`.nrsdgrant` のファイルにも書ける（`out_dir`）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn create_grant(
    app: &App,
    input: &GrantInput,
    out_dir: Option<&Path>,
) -> Result<Document, Event> {
    // 書類の作成の直前に OS の本人の確かめ（第2章 7.4。段1設計 決め35）
    crate::osbridge::os_verify(app, "document")?;
    let d = Grants::new(&app.identity).create_grant(
        &input.to,
        input.scope.clone(),
        input.term.clone(),
        &input.text,
        input.renews.as_deref(),
    )?;
    write_doc(app, &d, out_dir)?;
    Ok(d)
}

fn write_doc(app: &App, d: &Document, out_dir: Option<&Path>) -> Result<(), Event> {
    if let Some(dir) = out_dir {
        Guard::allow(app, std::slice::from_ref(&dir.to_path_buf()));
        std::fs::create_dir_all(dir).map_err(|_| crate::sto(6))?;
        let bytes = serde_json::to_vec_pretty(d).map_err(|_| inp(1))?;
        core_common::atomic::replace_file(&dir.join(format!("{}.nrsdgrant", d.id)), &bytes)
            .map_err(|_| crate::sto(6))?;
    }
    Ok(())
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn create_revoke(
    app: &App,
    target_id: &str,
    reason: &str,
    out_dir: Option<&Path>,
) -> Result<Document, Event> {
    crate::osbridge::os_verify(app, "document")?;
    let d = Grants::new(&app.identity).create_revoke(target_id, reason)?;
    write_doc(app, &d, out_dir)?;
    Ok(d)
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn co_rights_draft(
    app: &App,
    other: &Party,
    scope: Scope,
    term: Option<Term>,
    text: &str,
    out_dir: Option<&Path>,
) -> Result<Document, Event> {
    crate::osbridge::os_verify(app, "document")?;
    let d = Grants::new(&app.identity).co_rights_draft(other, scope, term, text)?;
    write_doc(app, &d, out_dir)?;
    Ok(d)
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn co_rights_countersign(
    app: &App,
    doc: &Document,
    out_dir: Option<&Path>,
) -> Result<Document, Event> {
    crate::osbridge::os_verify(app, "document")?;
    let d = Grants::new(&app.identity).co_rights_countersign(doc)?;
    write_doc(app, &d, out_dir)?;
    Ok(d)
}

/// ファイルからの取り込み（第2章 5.4 の確かめ）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn import_grant(app: &App, path: &Path) -> Result<ImportResult, Event> {
    Guard::allow(app, std::slice::from_ref(&path.to_path_buf()));
    let bytes = std::fs::read(path).map_err(|_| crate::sto(6))?;
    Grants::new(&app.identity).import(&bytes)
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn renewals_due(app: &App) -> Vec<Document> {
    Grants::new(&app.identity).renewals_due()
}

/// 確認済みの相手へ直接（届くまで待ち行列。第2章 5.5）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn send_document(app: &App, peer: &Uuid, doc: &Document) -> Result<Queued, Event> {
    let n = node(app)?;
    let v = serde_json::to_value(doc).map_err(|_| inp(1))?;
    let q = Transfer::new(&n).send_document(peer, &v)?;
    let _ = Transfer::new(&n).flush();
    Ok(q)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct ContactQr {
    pub url: String,
    pub svg: String,
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn contact_qr(app: &App) -> Result<ContactQr, Event> {
    let n = node(app)?;
    let url = Contacts::new(&n).contact_qr()?;
    let code = core_common::qr::encode(&url)?;
    Ok(ContactQr {
        url: url.to_url(),
        svg: code.to_svg(),
    })
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn contact_passphrase(app: &App) -> Result<String, Event> {
    let n = node(app)?;
    Ok(Contacts::new(&n).contact_passphrase()?.phrase())
}

/// 読んだ側（QR の URL か合い言葉）。戻りは `Pending` の相手と安全番号。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn add_contact(app: &App, source: &str) -> Result<(Peer, String), Event> {
    let n = node(app)?;
    let src = if source.starts_with(core_common::url::APP_SCHEME) {
        ContactSource::Qr(AppUrl::parse(source)?)
    } else {
        ContactSource::Phrase(CodePhrase::parse(source)?)
    };
    let c = Contacts::new(&n);
    let peer = c.add_contact(src)?;
    let sn = c.safety_number(&peer)?;
    Ok((peer, sn))
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn safety_number(app: &App, peer: &Uuid) -> Result<String, Event> {
    let n = node(app)?;
    let c = Contacts::new(&n);
    let p = c
        .peers()
        .into_iter()
        .find(|p| &p.id == peer)
        .ok_or_else(|| Event::new(core_common::error::Category::SYN, 4))?;
    c.safety_number(&p)
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn confirm_contact(app: &App, peer: &Uuid) -> Result<(), Event> {
    // 相手を確認済みにする直前に OS の本人の確かめ（第2章 7.4。段1設計 決め35）
    crate::osbridge::os_verify(app, "contact")?;
    let n = node(app)?;
    Contacts::new(&n).confirm(peer)
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn peers(app: &App) -> Vec<Peer> {
    app.sync_node()
        .map(|n| Contacts::new(&n).peers())
        .unwrap_or_default()
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn remove_contact(app: &App, peer: &Uuid) -> Result<(), Event> {
    let n = node(app)?;
    Contacts::new(&n).remove(peer)
}

/// テンプレートを確認済みの相手へ（`.nrsdtpl`。第4章 8.3）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn send_template(app: &App, peer: &Uuid, template_id: &Uuid) -> Result<Queued, Event> {
    let n = node(app)?;
    let out = app.paths.cache_dir().join("tpl-out");
    std::fs::create_dir_all(&out).map_err(|_| crate::sto(6))?;
    // 持ち込みのフォントは入れない（第4章 8.3 の既定。入れる選択は画面の通しで足す）
    let p = app.templates().export_tpl(template_id, &out, false)?;
    let q = Transfer::new(&n).send_template(peer, &p)?;
    let _ = std::fs::remove_file(&p);
    let _ = Transfer::new(&n).flush();
    Ok(q)
}

/// core-sync から受け取った物を知らせに変える（B-294 `peer_event`）。
pub fn drain_inbound(app: &App) {
    let Some(n) = app.sync_node() else {
        return;
    };
    for i in n.take_inbound() {
        let (kind, detail) = match i {
            Inbound::Linked(d) => {
                // 新しい端末がリンクで身元を受けた（core-sync の決め25、(49)）：同意が済んでいれば通常へ。まだなら初回の
                // 前のまま（画面が G-02「同意」へ進み、`record_consent` が通常か同意なしへ移す。G-02 は初回の前だけ開ける）
                if app.state() == crate::AppState::BeforeFirstRun
                    && app.identity.current().is_some()
                    && app.consent.is_consented(&app.ref_store)
                {
                    app.set_state(crate::AppState::Normal);
                }
                (
                    PeerEventKind::Linked,
                    serde_json::to_value(d).unwrap_or_default(),
                )
            }
            Inbound::ContactPending(p) => (
                PeerEventKind::ContactPending,
                serde_json::to_value(p).unwrap_or_default(),
            ),
            // 確認済みの相手が鍵を作り直した（安全番号が変わる。段1設計 決め34）
            Inbound::ContactRotated(p) => {
                app.events().notice(
                    "notice.contact_rotated",
                    None,
                    vec![("name", core_common::error::Arg::Text(p.name.clone()))],
                );
                (
                    PeerEventKind::ContactRotated,
                    serde_json::to_value(p).unwrap_or_default(),
                )
            }
            Inbound::Document(r) => {
                // 取り込まなかった書類は SYN-006 に core-identity の番号を添えて知らせる（台帳の SYN-006。決め34）
                let rejected = match &*r {
                    ImportResult::NotForMe => Some("AUT-008".to_string()),
                    ImportResult::Invalid(e) => Some(e.number_text()),
                    _ => None,
                };
                if let Some(cause) = &rejected {
                    app.events().notice(
                        "notice.document_rejected",
                        Some("SYN-006"),
                        vec![("cause", core_common::error::Arg::Text(cause.clone()))],
                    );
                }
                (
                    PeerEventKind::InboundDocument,
                    match *r {
                        ImportResult::Imported(d)
                        | ImportResult::OutOfTerm(d)
                        | ImportResult::SuspectedLeakCode(d) => {
                            serde_json::json!({"id": d.id, "kind": format!("{:?}", d.kind)})
                        }
                        _ => serde_json::json!({"number": rejected.unwrap_or_default()}),
                    },
                )
            }
            Inbound::Template(p) => (
                PeerEventKind::InboundTemplate,
                serde_json::json!({"path": p}),
            ),
            Inbound::Removed(d) => (
                PeerEventKind::Removed,
                serde_json::json!({"device": d.display()}),
            ),
            Inbound::BundleOffered(v) => (
                PeerEventKind::BundleOffered,
                serde_json::json!({"version": v}),
            ),
            Inbound::Synced(d, n) => (
                PeerEventKind::Synced,
                serde_json::json!({"device": d.display(), "rows": n}),
            ),
        };
        app.events().emit(Ev::PeerEvent { peer: kind, detail });
    }
}

/// 「届いたテンプレート」を取り込む（利用者が押した時だけ。第2章 5.5）。
pub fn import_inbound_template(
    app: &App,
    path: &Path,
) -> Result<core_work::templates::ImportTplResult, Event> {
    Guard::scope(app, path)?;
    Ok(app.templates().import_tpl(path))
}
