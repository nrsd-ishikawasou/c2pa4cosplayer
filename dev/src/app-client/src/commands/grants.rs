// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-288：G-18（第2章 5）。

use std::path::{Path, PathBuf};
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
use crate::App;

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
    // 打った相手の告知コードを先に読む（INP-003・005 は欄の下に。OS の本人の確かめを無駄に求めない）。書類には正規の
    // 表記を書く（書類の形は大文字と `-` の表記だけを受ける。段1設計 決め100 (a)）
    let code = core_common::ids::NoticeCode::parse(&input.to.notice_code)?;
    let to = core_identity::grants::Counterparty {
        handle: input.to.handle.clone(),
        notice_code: code.display(),
    };
    // 書類の作成の直前に OS の本人の確かめ（第2章 7.4。段1設計 決め35）
    crate::osbridge::os_verify(app, "document")?;
    let d = Grants::new(&app.identity).create_grant(
        &to,
        input.scope.clone(),
        input.term.clone(),
        &input.text,
        input.renews.as_deref(),
    )?;
    write_doc(app, &d, out_dir)?;
    Ok(d)
}

/// 書類を利用者の選んだフォルダーに書く。名は core-identity の `file_name`（第2章 5.3 の `<kind>-<id>.nrsdgrant`。
/// 段1設計 決め50）。
fn write_doc(app: &App, d: &Document, out_dir: Option<&Path>) -> Result<(), Event> {
    if let Some(dir) = out_dir {
        let dir = Guard::scope(app, dir)?;
        std::fs::create_dir_all(&dir).map_err(|_| crate::sto(6))?;
        let bytes = serde_json::to_vec_pretty(d).map_err(|_| crate::sto(6))?;
        core_common::atomic::replace_file(&dir.join(core_identity::grants::file_name(d)), &bytes)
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
    let path = Guard::scope(app, path)?;
    let bytes = std::fs::read(&path).map_err(|_| crate::sto(6))?;
    Grants::new(&app.identity).import(&bytes)
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn renewals_due(app: &App) -> Vec<Document> {
    Grants::new(&app.identity).renewals_due()
}

/// 承認書の更新（第2章 5.1。段1設計 決め46）：利用者が選んだ時に、本人を確かめて（7.4 の書類の作成）前の承認書と同じ
/// 中身で期限だけ次の期間の書類を作る。`out_dir` があればそこに書く（確認済みの相手へは画面が `send_document`）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn renew_grant(app: &App, id: &str, out_dir: Option<&Path>) -> Result<Document, Event> {
    crate::osbridge::os_verify(app, "document")?;
    let d = Grants::new(&app.identity).renew(id)?;
    write_doc(app, &d, out_dir)?;
    Ok(d)
}

/// 書き出しに使える承認書と、合う写真の数（第2章 5.4。段1設計 決め49）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct UsableGrant {
    pub doc: Document,
    /// 選んだ写真のうち、この承認書に合う枚数。
    pub fits: u32,
}

/// G-08 で選べる承認書（第2章 5.4。段1設計 決め49）：自分の今と過去の個人のルートで発行した物を除き、取り消されて
/// いない承認書のうち、写真の撮影日（`taken_at` は EXIF か作業の形。無ければ書き出しの日）と撮影の名前に少なくとも
/// 1枚が合う物。撮影日の違う物ごとに1回だけ比べる（段2設計 DA3）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn usable_grants(
    app: &App,
    shoot: Option<String>,
    taken_at: Vec<Option<String>>,
) -> Vec<UsableGrant> {
    use base64::Engine as _;
    let b64 = |s: &str| base64::engine::general_purpose::STANDARD.decode(s).ok();
    let mut mine: Vec<Vec<u8>> = app
        .identity
        .current()
        .map(|c| c.root_cert)
        .into_iter()
        .collect();
    mine.extend(
        app.identity
            .past_roots()
            .iter()
            .filter_map(|p| b64(&p.cert)),
    );
    let shoot = shoot.unwrap_or_default();
    let mut days: std::collections::BTreeMap<Option<time::Date>, u32> =
        std::collections::BTreeMap::new();
    for t in &taken_at {
        *days
            .entry(t.as_deref().and_then(core_identity::grants::shot_day))
            .or_insert(0) += 1;
    }
    let grants = Grants::new(&app.identity);
    let all = grants.list();
    let mut out = Vec::new();
    for d in all
        .into_iter()
        .filter(|d| d.kind == core_identity::grants::GrantKind::Grant)
    {
        let Some(root) = b64(&d.issuer.root_cert) else {
            continue;
        };
        if mine.iter().any(|m| core_store::jws::same_root(m, &root)) || grants.is_revoked(&d.id) {
            continue;
        }
        let Ok(fp) = core_store::jws::root_fingerprint(&root) else {
            continue;
        };
        let issuer = core_common::hash::hex(&fp);
        let fits: u32 = days
            .iter()
            .filter(|(day, _)| grants.fits(&d.id, &issuer, &shoot, **day))
            .map(|(_, n)| *n)
            .sum();
        if fits > 0 {
            out.push(UsableGrant { doc: d, fits });
        }
    }
    out
}

/// 確認済みの相手へ直接（届くまで待ち行列。第2章 5.5）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn send_document(app: &App, peer: &Uuid, doc: &Document) -> Result<Queued, Event> {
    let n = node(app)?;
    let v = serde_json::to_value(doc).map_err(|_| crate::sto(6))?;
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
pub fn send_template(
    app: &App,
    peer: &Uuid,
    template_id: &Uuid,
    include_fonts: bool,
) -> Result<Queued, Event> {
    let n = node(app)?;
    let out = app.paths.cache_dir().join("tpl-out");
    std::fs::create_dir_all(&out).map_err(|_| crate::sto(6))?;
    // 持ち込みのフォントは利用者が窓で選んだ時だけ入れる（第4章 8.3。既定は入れない。段1設計 決め121）
    let p = app
        .templates()
        .export_tpl(template_id, &out, include_fonts)?;
    let q = Transfer::new(&n).send_template(peer, &p)?;
    let _ = std::fs::remove_file(&p);
    let _ = Transfer::new(&n).flush();
    Ok(q)
}

/// 確認済みの相手から届いたテンプレートの行（端末の設定。G-21 の知らせの項目と G-25 の取り込みの元。段1設計 決め125）。
pub const ARRIVED_TEMPLATES_KEY: &str = "device.sync.arrived_templates";

/// 届いたテンプレート1つ（core-sync が受け口のフォルダーに置いた `.nrsdtpl`）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateArrival {
    pub path: PathBuf,
    pub at: String,
}

pub fn template_arrivals(app: &App) -> Vec<TemplateArrival> {
    app.settings
        .get(ARRIVED_TEMPLATES_KEY)
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}

/// 合う行を消す（既読・取り込みの後）。
pub fn forget_template_arrivals(app: &App, pred: impl Fn(&TemplateArrival) -> bool) {
    let rows = template_arrivals(app);
    let kept: Vec<TemplateArrival> = rows.iter().filter(|a| !pred(a)).cloned().collect();
    if kept.len() != rows.len() {
        let _ = app.settings.set(
            ARRIVED_TEMPLATES_KEY,
            serde_json::to_value(&kept).unwrap_or_default(),
        );
    }
}

/// 届いた行を足し（同じ道は置き換え）、知らせる。
pub(crate) fn arrive_template(app: &App, path: &Path) {
    let mut rows = template_arrivals(app);
    rows.retain(|r| r.path != path);
    rows.push(TemplateArrival {
        path: path.to_path_buf(),
        at: crate::rfc3339(crate::now()),
    });
    let _ = app.settings.set(
        ARRIVED_TEMPLATES_KEY,
        serde_json::to_value(&rows).unwrap_or_default(),
    );
    app.events().notice(
        "notice.template_arrived",
        None,
        vec![(
            "name",
            core_common::error::Arg::Text(crate::file_name(path)),
        )],
    );
}

/// core-sync から受け取った物を知らせに変える（B-294 `peer_event`）。
pub fn drain_inbound(app: &App) {
    // 記録を消した後は受け取らない（段1設計 決め127）
    if app.is_wiped() {
        return;
    }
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
            // 確認済みの相手から届いたテンプレート：取り込まずに行と知らせにする（押した時だけ取り込む。第13章 H-50、
            // 段1設計 決め125）。事象は G-18 の読み直しの合図に残す
            Inbound::Template(p) => {
                arrive_template(app, &p);
                (
                    PeerEventKind::InboundTemplate,
                    serde_json::json!({"path": p}),
                )
            }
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
