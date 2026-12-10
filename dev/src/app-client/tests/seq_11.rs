// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! L1 S-11 身元の変更・作り直し・承認・訂正版（T-L1-11）：告知コードが変わらない／変わる、過去のルートの行、承認書の発行・取り消し、訂正版。

use app_client::commands::{grants, identity, identity_status as ids, startup as st, works};
use app_client::startup::Startup;
use app_client::testing::*;
use core_identity::validator::{IdentityInput as IdInput, Role as IdRole};

#[test]
fn s11_identity_update_rotate_grants_and_errata() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    st::record_consent(&f.app, "1", true).unwrap();
    let code0 = identity::notice_code(&f.app).unwrap();
    // S-11a：署名の情報の変更（告知コードは変わらない）
    let s0 = ids::identity_status(&f.app).unwrap();
    fixture("identity_status", &s0);
    let s1 = ids::update_identity(
        &f.app,
        &IdInput {
            handle: "あや（改）".into(),
            role: Some(IdRole::Photographer),
            accounts: vec!["https://x.com/aya2".into()],
        },
    )
    .unwrap();
    fixture("update_identity", &s1);
    assert_eq!(identity::notice_code(&f.app).unwrap(), code0);
    let hist = ids::identity_history(&f.app).unwrap();
    fixture("identity_history", &hist);
    assert!(hist.iter().any(|c| c.change.field == "handle"));
    // S-11b：作り直し（20年）→ 新しい告知コード、過去のルート
    let s2 = ids::rotate_root(&f.app, core_identity::identity::RotateReason::TwentyYears).unwrap();
    fixture("rotate_root", &s2);
    assert_ne!(identity::notice_code(&f.app).unwrap(), code0);
    // 作り直しの行は新しいルートの告知コードを添える（ui の段1設計 決め27）
    assert!(ids::identity_history(&f.app)
        .unwrap()
        .iter()
        .any(|c| c.change.field == "root"
            && c.new_notice_code.as_deref()
                == Some(identity::notice_code(&f.app).unwrap().as_str())));
    // S-11c：承認書の発行・取り消し・一覧・取り込み
    let out = f.root.join("docs");
    let doc = grants::create_grant(
        &f.app,
        &grants::GrantInput {
            to: core_identity::grants::Counterparty {
                handle: "chie".into(),
                notice_code: "NRSD-00000-00000-00000-00000".into(),
            },
            scope: core_identity::grants::Scope {
                all: true,
                shoots: vec![],
                period: None,
            },
            term: None,
            text: "使ってよい".into(),
            renews: None,
        },
        Some(&out),
    )
    .unwrap();
    let rev = grants::create_revoke(&f.app, &doc.id, "期限", Some(&out)).unwrap();
    fixture("create_revoke", &rev);
    let list = grants::list_grants(&f.app);
    fixture("list_grants", &list);
    assert!(list.iter().any(|d| d.id == doc.id));
    let imp =
        grants::import_grant(&f.app, &out.join(format!("grant-{}.nrsdgrant", doc.id))).unwrap();
    fixture("import_grant", &imp);
    let due = grants::renewals_due(&f.app);
    fixture("renewals_due", &due);
    // 訂正版（訂正が無ければ空。参照情報の訂正は S-07c）
    let pend = works::corrections_pending(&f.app);
    fixture("corrections_pending", &pend);
    let urls = works::search_urls(&f.app);
    fixture("search_urls", &urls);
    assert_clean(&f);
    cleanup(f);
}
