// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! T-L1-15（端末の外へ送る物。第1章 14.2 の3、4.2）：手元の HTTP が受けた要求の相手と中身が第1章 4.2 の表の範囲。
//! 転載ページは登録した URL とそのページが参照する画像だけ、RDAP は IP の照会だけ、Cookie・Referer・Authorization は付けない。
//! TSA の要求が DER の TimeStampReq（ハッシュだけ）であることは core-sign の L0（rfc3161 の試験）が見る。

use std::collections::BTreeSet;

use app_client::commands::{cases, startup as st};
use app_client::startup::Startup;
use app_client::testing::{
    build_with, clear_seen_requests, create_identity, seen_requests, serve_site, BuildOpts,
};
use core_case::model::{CaseInput, CommercialKind, TsaChoice, UserNotes};

#[test]
fn outbound_requests_stay_within_chapter_1_4_2() {
    let base = serve_site(vec![]);
    let tsa = core_sign::testing::serve(core_sign::testing::fake_tsa());
    let f = build_with(BuildOpts {
        with_models: false,
        online: true,
        site_base: Some(base.clone()),
        tsa: Some(vec![tsa.credential(1)]),
        ..Default::default()
    });
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    st::record_consent(&f.app, "1", true).unwrap();
    clear_seen_requests();
    let input = CaseInput {
        url: format!("{base}/post"),
        image: None,
        screenshots: vec![],
        wacz: None,
        capture_page: true,
        notes: UserNotes {
            account: Some("thief".into()),
            commercial: vec![CommercialKind::PaidDistribution],
            ..Default::default()
        },
        tsa: TsaChoice::Free,
        screen_opened_at: "2026-10-12T00:00:00Z".into(),
    };
    cases::register_case(&f.app, &input).unwrap();
    let seen = seen_requests();
    assert!(!seen.is_empty(), "手元の HTTP に要求が来ていない");
    // 相手：登録したページと、そのページが参照する画像、RDAP の IP の照会だけ（第1章 4.2 の表）
    let allowed: BTreeSet<&str> = [
        "/post",
        "/og.jpg",
        "/big.jpg",
        "/small.jpg",
        "/rdap/ip/127.0.0.1",
    ]
    .into_iter()
    .collect();
    for r in &seen {
        let path = r.path.split('?').next().unwrap_or("");
        assert!(
            allowed.contains(path)
                || path.starts_with("/reference")
                || path.starts_with("/update")
                || path.starts_with("/tuf"),
            "第1章 4.2 の表に無い相手へ要求した: {} {}",
            r.method,
            r.path
        );
        assert_eq!(r.method, "GET", "{}", r.path);
        for (k, _) in &r.headers {
            let k = k.to_ascii_lowercase();
            assert!(
                !matches!(k.as_str(), "cookie" | "referer" | "authorization"),
                "{} に {k} が付いている",
                r.path
            );
        }
        assert!(
            r.headers
                .iter()
                .any(|(k, _)| k.eq_ignore_ascii_case("user-agent")),
            "{} に User-Agent が無い",
            r.path
        );
    }
    // 更新の確かめの要求も本システムの名前と版を名乗る（第1章 4.2、第9章 4.1。規約の外への送信の表の裏付け。
    // P-7 の段1設計 決め21）。取得先は `{base}/site/` で、案内が無くても手元の頁は要求を記録する
    clear_seen_requests();
    let _ = app_client::updater::Updater::new(&f.app).check_now();
    let update: Vec<_> = seen_requests()
        .into_iter()
        .filter(|r| r.path.contains("/update/"))
        .collect();
    assert!(!update.is_empty(), "更新の確かめの要求が来ていない");
    let ua = format!("c2pa4cosplayer/{}", f.app.app_version);
    for r in &update {
        let got = r
            .headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("user-agent"))
            .map(|(_, v)| v.as_str());
        assert_eq!(got, Some(ua.as_str()), "{}", r.path);
    }
}
