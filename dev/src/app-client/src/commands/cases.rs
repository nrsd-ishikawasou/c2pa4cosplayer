// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-286：G-14〜G-16（第1章 7.3、第6章 2〜8）。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use core_case::bundle::Bundle;
use core_case::cases::{CaseView, Cases, DomainSummary};
use core_case::matcher::{MatchResult, Matcher};
use core_case::model::{
    CaseInput as Input, CaseRefs, Hint, PlatformInfo, RdapBootstrap, ResponseRec, ResponseResult,
    RetentionNotice, StatusKind, StatusRow, WithdrawReason,
};
use core_case::registrar::{RegisterResult, Registrar};
use core_case::status::Status;
use core_case::wacz::{self, Imported, WaczSigner};
use core_common::error::Event;
use core_guidance::deadlines::{DeadlineDue, Deadlines};
use core_sign::timestamps::TsaCredential;
use serde::{Deserialize, Serialize};

use crate::guard::Guard;
use crate::notices::Notices;
use crate::{inp, App};

/// 参照情報から TSA の資格（無料は常に。有料は鍵保管に資格情報がある物だけ）。
pub fn tsa_set(app: &App, include_paid: bool) -> Vec<TsaCredential> {
    if let Some(t) = &app.tsa_override {
        return t.clone();
    }
    let Ok(b) = app.bundle() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for t in b.tsa() {
        let paid = t.kind != "free";
        if paid && !include_paid {
            continue;
        }
        let auth = if paid {
            match app.keystore.get_secret(&format!("tsa-{}", t.id)) {
                Ok(Some(s)) => {
                    let text = String::from_utf8_lossy(&s).into_owned();
                    let (u, p) = text.split_once(':').unwrap_or((text.as_str(), ""));
                    Some((u.to_string(), p.to_string()))
                }
                _ => continue,
            }
        } else {
            None
        };
        out.push(TsaCredential {
            id: t.id,
            url: t.url,
            roots: t.roots,
            order: t.order,
            auth,
            retired: t.retired,
        });
    }
    out
}

/// 参照情報から要る表だけ（core-case の `CaseRefs`）。
pub fn case_refs(app: &App) -> Result<CaseRefs, Event> {
    let b = app.bundle()?;
    let platforms = b
        .platforms()
        .iter()
        .map(|r| PlatformInfo {
            rule: r.rule(),
            c2pa_survives: r.c2pa_survives,
        })
        .collect();
    let all = tsa_set(app, true);
    let free: Vec<TsaCredential> = all.iter().filter(|t| t.auth.is_none()).cloned().collect();
    let paid: Vec<TsaCredential> = all.into_iter().filter(|t| t.auth.is_some()).collect();
    Ok(CaseRefs {
        platforms,
        clearurls: b.clearurls().unwrap_or_default(),
        rdap: RdapBootstrap {
            ipv4: b.rdap_bootstrap("ipv4").unwrap_or_default(),
            ipv6: b.rdap_bootstrap("ipv6").unwrap_or_default(),
            dns: b.rdap_bootstrap("dns").unwrap_or_default(),
        },
        tsa_free: free,
        tsa_paid: paid,
    })
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn normalize_url(app: &App, url: &str) -> Result<Hint, Event> {
    let refs = case_refs(app)?;
    Registrar::new(&app.case_env()).normalize_and_hint(url, &refs)
}

/// 第6章 4.1 の6段（透かし → PDQ → ISCC）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn match_image(app: &App, path: &Path) -> Result<MatchResult, Event> {
    Guard::scope(app, path)?;
    let watermark = app.watermark().ok();
    // 候補は作品の要約の照合の値から（連鎖の行を読まない。第10章 3.4。段1設計 決め80 (a)）
    Matcher::match_image(path, &*app.works, watermark.as_deref())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct CaptureView {
    pub path: PathBuf,
    pub sha256: String,
    #[cfg_attr(feature = "bindings", specta(type = core_common::specta::Num64))]
    pub size: u64,
    pub browser: Option<String>,
    pub page_ts: Vec<String>,
    pub resources: u32,
    /// 記録の頁の URL（`datapackage.json` の `mainPageUrl`。G-14 の URL の欄に入れる。P-14 の段1設計 決め16）。
    pub page_url: Option<String>,
}

/// 拡張の `.wacz`（B-182）：確かめて（compat・ZIP・ハッシュ・署名）登録の入力に渡す。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn import_capture(app: &App, path: &Path) -> Result<CaptureView, Event> {
    Guard::scope(app, path)?;
    let env = app.case_env();
    app.identity
        .current()
        .ok_or_else(|| Event::new(core_common::error::Category::AUT, 2))?;
    let tsa = tsa_set(app, false);
    let http = app.http();
    // 身元の JWS は連鎖の行と同じ署名者（core-case の段1設計 決め52）
    let signer = WaczSigner {
        record_signer: app.chain.signer(),
        http: http.as_deref(),
        tsa_set: &tsa,
        timestamps: &app.timestamps,
        software: env.software(),
    };
    let work = app
        .paths
        .cache_dir()
        .join("capture-check")
        .join(uuid::Uuid::now_v7().to_string());
    std::fs::create_dir_all(&work).map_err(|_| crate::sto(6))?;
    let imp: Imported = wacz::import(path, &work, &app.app_version, &signer)?;
    let v = CaptureView {
        path: path.to_path_buf(),
        sha256: imp.sha256,
        size: imp.size,
        browser: imp.extension.browser.clone(),
        page_ts: imp.extension.page_ts.clone(),
        resources: imp.resources.len() as u32,
        page_url: imp.main_page_url.clone(),
    };
    let _ = std::fs::remove_dir_all(&work);
    Ok(v)
}

/// 登録（第6章 2）。画面の画像・転載画像・`.wacz` のパスは利用者が選んだ物。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn register_case(app: &App, input: &Input) -> Result<RegisterResult, Event> {
    let mut paths: Vec<PathBuf> = input.screenshots.clone();
    if let Some(w) = &input.wacz {
        paths.push(w.clone());
    }
    // 範囲は確かめるだけ（選んだ・落とした物だけが範囲にある。第1章 6.2。段1設計 決め37）
    for p in &paths {
        Guard::scope(app, p)?;
    }
    // 登録は種類ごとに1つ（第1章 10.5。INP-022）。印は登録の間は控えを作らない印も兼ね（core-backup の段1設計 決め41）、
    // 抜ける時に必ず下ろす。データの門の読みの鍵を持って走る
    let _registering = crate::RunFlag::take(&app.registering).ok_or_else(|| inp(22))?;
    let _gate = app.data_gate.read().unwrap_or_else(|e| e.into_inner());
    let cancel = core_common::progress::Cancel::new();
    *app.register_cancel.lock().unwrap() = cancel.clone();
    let refs = case_refs(app)?;
    let env = app.case_env();
    app.events().progress("register", 0, 5, None);
    // 段ごとの進みと取り消し（core-case の決め40。段1設計 決め38）。作品は照合の値で探し、一致した1件だけを引く
    // （段1設計 決め80 (a)）
    let r = Registrar::new(&env).register_ctl(
        input,
        &refs,
        &*app.works,
        &|p| app.events().progress("register", p.done, p.total, p.eta),
        &cancel,
    )?;
    // 届いた記録で登録したら、その行（G-21 の知らせ）を消す（P-14 の段1設計 決め16）
    if let Some(w) = &input.wacz {
        crate::osbridge::forget_arrivals(app, |a| &a.path == w);
    }
    Ok(r)
}

/// 動いている登録を取り消す（第1章 10.5。記録の段より前なら CAS-007 で止まる。段1設計 決め38）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn cancel_register(app: &App) {
    app.register_cancel.lock().unwrap().request();
}

/// 有料の TSA の選択肢（第3章 4.3）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn tsa_accounts(app: &App) -> Vec<super::settings::TsaAccount> {
    super::settings::tsa_accounts(app)
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn list_cases(app: &App, include_withdrawn: bool) -> Vec<DomainSummary> {
    Cases::new(&app.case_env()).list(include_withdrawn)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct CaseDetail {
    pub view: CaseView,
    pub deadlines: Vec<DeadlineDue>,
    #[cfg_attr(feature = "bindings", specta(type = core_common::specta::Num64))]
    pub evidence_size: u64,
    /// ファイルの無い証拠の SHA-256（G-16 の「証拠のファイルがありません」。台帳 CAS-005。段1設計 決め101）。
    #[serde(default)]
    pub missing_evidence: Vec<String>,
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn case_detail(app: &App, id: &str) -> Result<CaseDetail, Event> {
    let env = app.case_env();
    let cases = Cases::new(&env);
    let view = cases.case(id)?;
    Ok(CaseDetail {
        deadlines: case_deadlines(app, id),
        evidence_size: cases.evidence_size(id),
        missing_evidence: cases.missing_evidence(id),
        view,
    })
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn check_now(app: &App, id: &str) -> Result<StatusRow, Event> {
    let refs = case_refs(app)?;
    app.events().progress("check", 0, 1, None);
    let r = Status::new(&app.case_env()).check_now(id, &refs);
    app.events().progress("check", 1, 1, None);
    r
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct StatusInput {
    /// `response`・`removed`・`reposted`。
    pub kind: String,
    #[serde(default)]
    pub responded_at: Option<String>,
    /// 応答の結果：`accepted`・`removed`・`rejected`・`counter_forwarded`・`other`（第6章 6.1）。
    #[serde(default)]
    pub result: Option<String>,
    #[serde(default)]
    pub memo: Option<String>,
    /// どの窓口の申立てへの応答か（第6章 6.1 の窓口。core-guidance の段1設計 決め16）。
    #[serde(default)]
    pub venue: Option<String>,
}

/// 事業者の応答・削除・再掲載の記録（第6章 6.1）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn record_status(app: &App, id: &str, input: &StatusInput) -> Result<StatusRow, Event> {
    let kind = match input.kind.as_str() {
        "response" => StatusKind::Response,
        "removed" => StatusKind::Removed,
        "reposted" => StatusKind::Reposted,
        _ => return Err(inp(24)),
    };
    let response = if kind == StatusKind::Response {
        Some(ResponseRec {
            responded_at: input
                .responded_at
                .clone()
                .unwrap_or_else(|| crate::rfc3339(crate::now())),
            result: match input.result.as_deref() {
                Some("accepted") => ResponseResult::Accepted,
                Some("removed") => ResponseResult::Removed,
                Some("rejected") => ResponseResult::Rejected,
                Some("counter_forwarded") => ResponseResult::CounterForwarded,
                Some("other") | None => ResponseResult::Other,
                // 画面は5つの選択で送る。ほかの語は記録しない（自由入力で反論の転送が「その他」になった。CG3 (e)）
                Some(_) => return Err(inp(24)),
            },
            memo: input.memo.clone(),
            venue: input.venue.clone(),
        })
    } else {
        None
    };
    let row = StatusRow {
        schema: "nrsd.status/1".into(),
        kind,
        at: crate::rfc3339(crate::now()),
        filing: None,
        response,
        check: None,
        timestamps: vec![],
        reason: None,
        evidence_hashes_sha256: None,
        memo: input.memo.clone(),
    };
    let r = Status::new(&app.case_env()).append_status(id, row, None)?;
    serde_json::from_value(r.body).map_err(|_| crate::sto(2))
}

/// 証拠一式（BagIt）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn export_bundle(
    app: &App,
    id: &str,
    dest: &Path,
    user_fields: &BTreeMap<String, String>,
    include_clues: bool,
) -> Result<PathBuf, Event> {
    Guard::scope(app, dest)?;
    let env = app.case_env();
    let clues = if include_clues {
        let v = Cases::new(&env).case(id)?;
        v.case
            .evidence
            .iter()
            .find(|e| matches!(e.kind, core_case::model::EvidenceKind::Image))
            .map(|e| Cases::new(&env).evidence_path(id, &e.file_name()))
            .and_then(|p| super::works::clues(app, &p).ok())
    } else {
        None
    };
    let fonts = app.fonts();
    let b = Bundle {
        env: &env,
        fonts: &fonts,
    };
    app.events().progress("bundle", 0, 1, None);
    // 事件の作品は束が1件ずつ引く（段1設計 決め80 (c)）
    let r = b.export_bundle(id, dest, user_fields, &*app.works, clues.as_ref());
    app.events().progress("bundle", 1, 1, None);
    r
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn withdraw_case(
    app: &App,
    id: &str,
    reason: WithdrawReason,
) -> Result<RetentionNotice, Event> {
    let r = Status::new(&app.case_env()).withdraw(id, reason)?;
    // 証拠のフォルダーを OS のごみ箱へ移せなかった時は、残った場所を帯で知らせる（G-21 の行は残る間だけ。段1設計 決め128 (a)）
    if let Some(dir) = &r.evidence_left {
        app.events().notice(
            "notice.evidence_left",
            None,
            vec![("path", core_common::error::Arg::Text(dir.clone()))],
        );
    }
    Ok(r)
}

/// この事件の期限（第7章 6.3）。画面の命令ではない（G-16 は `case_detail` の `deadlines` で読む。段1設計 決め177）。
pub fn case_deadlines(app: &App, id: &str) -> Vec<DeadlineDue> {
    Notices::deadlines_for(&app.arc(), Some(id))
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn export_ics(app: &App, id: &str, dest: &Path) -> Result<PathBuf, Event> {
    Guard::scope(app, dest)?;
    let due = case_deadlines(app, id);
    let bytes = Deadlines::ics(id, &due, app.lang(), &app.app_version, crate::now());
    std::fs::create_dir_all(dest).map_err(|_| crate::sto(6))?;
    let p = dest.join(format!("{id}.ics"));
    core_common::atomic::replace_file(&p, &bytes).map_err(|_| crate::sto(6))?;
    Ok(p)
}
