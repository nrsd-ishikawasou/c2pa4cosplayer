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

/// T-L1-11 の承認書の確かめと漏れの疑いの作り直し（段1設計 決め155。第2章 3.6・5.4、台帳 AUT-005〜009）：発行の A が
/// 書いたファイルを受けの B が取り込む。B 宛て・書き換え・期限の外・別の人宛て、B が漏れの疑いで作り直した後の古い
/// コード宛て。
#[test]
fn s11_grant_import_checks_and_leaked_old_code() {
    use core_identity::grants::{Counterparty, ImportResult, Scope, Term};
    let a = fx();
    Startup::run(&a.app).unwrap();
    create_identity(&a);
    let b = fx();
    Startup::run(&b.app).unwrap();
    create_identity(&b);
    let out = a.root.join("docs");
    pick(&b.app, &out);
    let grant = |to: &str, term: Option<Term>| {
        grants::create_grant(
            &a.app,
            &grants::GrantInput {
                to: Counterparty {
                    handle: "B".into(),
                    notice_code: to.to_string(),
                },
                scope: Scope {
                    all: true,
                    shoots: vec![],
                    period: None,
                },
                term,
                text: "use-ok".into(),
                renews: None,
            },
            Some(&out),
        )
        .unwrap()
    };
    let file = |id: &str| out.join(format!("grant-{id}.nrsdgrant"));
    let code_b = identity::notice_code(&b.app).unwrap();
    // B 宛て：取り込む
    let ok = grant(&code_b, None);
    let r = grants::import_grant(&b.app, &file(&ok.id)).unwrap();
    assert!(matches!(r, ImportResult::Imported(_)), "{r:?}");
    assert!(grants::list_grants(&b.app).iter().any(|d| d.id == ok.id));
    // 中身を書き換えた写し：記録の電子署名が合わず取り込まない（AUT-006）
    let tampered = out.join("tampered.nrsdgrant");
    let text = std::fs::read_to_string(file(&ok.id)).unwrap();
    assert!(text.contains("use-ok"));
    std::fs::write(&tampered, text.replace("use-ok", "use-no")).unwrap();
    let r = grants::import_grant(&b.app, &tampered).unwrap();
    assert!(
        matches!(&r, ImportResult::Invalid(e) if e.number_text() == "AUT-006"),
        "{r:?}"
    );
    // 期限の外：取り込んで「期限の外」の印（AUT-009）
    let old = grant(
        &code_b,
        Some(Term {
            start: "2020-01-01".into(),
            end: "2020-12-31".into(),
        }),
    );
    let r = grants::import_grant(&b.app, &file(&old.id)).unwrap();
    assert!(matches!(r, ImportResult::OutOfTerm(_)), "{r:?}");
    // 別の人宛て：「あなた宛てではない」（AUT-008）で取り込まない
    let other = grant(&identity::notice_code(&a.app).unwrap(), None);
    assert_eq!(
        grants::import_grant(&b.app, &file(&other.id)).unwrap(),
        ImportResult::NotForMe
    );
    assert!(grants::list_grants(&b.app).iter().all(|d| d.id != other.id));
    // B が漏れの疑いで作り直す：過去のルートに印が付き、古いコード宛ての書類は印を示して確かめる
    ids::rotate_root(&b.app, core_identity::identity::RotateReason::SuspectedLeak).unwrap();
    assert_ne!(identity::notice_code(&b.app).unwrap(), code_b);
    assert!(b
        .app
        .identity
        .past_roots()
        .iter()
        .any(|p| p.notice_code == code_b && p.suspected_leak));
    let leaked = grant(&code_b, None);
    let r = grants::import_grant(&b.app, &file(&leaked.id)).unwrap();
    assert!(matches!(r, ImportResult::SuspectedLeakCode(_)), "{r:?}");
    assert_clean(&a);
    assert_clean(&b);
    cleanup(a);
    cleanup(b);
}
