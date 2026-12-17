// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 試験（段1設計 13）。原稿の fixture は core-ref の試験と同じ中身を YAML にした物。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_ref::{BundleSigner, BundleVerifier, Text3, Tough};
use core_store::schema::Schema;
use serde_json::json;

use crate::builder::{BundleBuilder, ErrataItem};
use crate::config::OperatorConfig;
use crate::editor::{placeholder_names, Editor};
use crate::iana::IanaBootstrap;
use crate::keyfile::{KeyFile, MEMLIMIT, OPSLIMIT};
use crate::publisher::{GitOptions, Publisher};
use crate::release::ReleaseSigner;
use crate::signer::SoftSigner;
use crate::tuf::{Expiry, ReleaseTarget, RoleKeySet, TufRepo};
use crate::workspace::Workspace;

/// 環境変数 `NRSD_OPERATOR_HOME`（設定の置き場）はプロセスに1つなので、それを置く試験を1つずつにする。
static OPERATOR_HOME: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn operator_home() -> std::sync::MutexGuard<'static, ()> {
    OPERATOR_HOME.lock().unwrap_or_else(|e| e.into_inner())
}

fn tempdir() -> PathBuf {
    core_common::testing::tempdir("operator")
}

fn yaml(dir: &Path, name: &str, v: serde_json::Value) {
    let y: serde_yaml::Value = serde_json::from_value(v).unwrap();
    std::fs::write(dir.join(name), serde_yaml::to_string(&y).unwrap()).unwrap();
}

/// 原稿の fixture（schema に合う最小の形）。
fn fixture_clone(root: &Path, note: &str) -> Workspace {
    let ws = Workspace::init(root).unwrap();
    let src = ws.src();
    yaml(
        &src,
        "platforms.yaml",
        json!({"rows":[{
        "id":"x","name":{"ja":"X","zh":"X","en":"X"},"hosts":["x.com","twitter.com"],
        "paths":[{"kind":"profile","glob":"/*"},{"kind":"post","glob":"/*/status/*"}],
        "profile_limit":160,"c2pa_survives":false,
        "windows":{"copyright":{"url":"https://help.x.com/en/forms","method":"form","jp_art22":true,"notes":null},"portrait":null},
        "sources":["https://help.x.com"],"checked_at":"2026-10-03",
        "tests":[{"url":"https://x.com/hanako","kind":"profile"},{"url":"https://x.com/hanako/status/1","kind":"post"}]}]}),
    );
    yaml(
        &src,
        "minimum-version.yaml",
        json!({"app":"0.1.0","reason":{"ja":"初版","zh":"初版","en":"first"},"date":"2026-10-03"}),
    );
    yaml(
        &src,
        "terms.yaml",
        json!({"version":"1","effective_date":"2026-10-03"}),
    );
    yaml(
        &src,
        "notices.yaml",
        json!({"rows":[{"id":"n1","date":"2026-10-03","kind":"info","title":{"ja":"題","zh":"题","en":"t"},"body":{"ja":note,"zh":note,"en":note},"expires":null}]}),
    );
    yaml(
        &src,
        "tsa.yaml",
        json!({"rows":[{"id":"freetsa","name":"FreeTSA","url":"https://freetsa.org/tsr","roots":["-----BEGIN CERTIFICATE-----\nX\n-----END CERTIFICATE-----"],"kind":"free","auth":"none","order":2},{"id":"digicert","name":"DigiCert","url":"http://timestamp.digicert.com","roots":[],"kind":"free","auth":"none","order":1}]}),
    );
    yaml(
        &src,
        "relays.yaml",
        json!({"rows":[{"url":"https://relay.example/","region":"ap","operator":"n0"}]}),
    );
    yaml(
        &src,
        "deadlines.yaml",
        json!({"rows":[{"id":"jp7","country":"JP","venue_kind":"large_platform","trigger":"filed","days":7,"unit":"calendar","basis":"情報流通プラットフォーム対処法 第25条","text":{"ja":"7日","zh":"7天","en":"7 days"}}]}),
    );
    yaml(
        &src,
        "laws.yaml",
        json!({"rows":[{"country":"JP","area":"copyright","L":"L-32","summary":{"ja":"要旨","zh":"要旨","en":"summary"},"note":null,"url":"https://www.npa.go.jp/bureau/cyber/soudan.html","official":true,"checked_at":"2026-10-03"}]}),
    );
    yaml(
        &src,
        "holidays.yaml",
        json!({"countries":{"JP":["2026-01-01","2026-01-12"],"US":["2026-01-01"]}}),
    );
    std::fs::write(src.join("clearurls.json"), serde_json::to_vec_pretty(&json!({"schema":"nrsd.ref.clearurls/1","providers":{"global":{"urlPattern":".*","rules":["utm_source","utm_medium","fbclid"],"rawRules":[],"exceptions":[]}}})).unwrap()).unwrap();
    // 形 `nrsd.ref.vex/1` に合う勧告1件（段2設計 2026-12-11 の項2）
    std::fs::write(
        src.join("vex.json"),
        serde_json::to_vec_pretty(&core_ref::testing::vex_doc("0.1.0")).unwrap(),
    )
    .unwrap();
    std::fs::create_dir_all(src.join("rdap-bootstrap")).unwrap();
    std::fs::write(
        src.join("rdap-bootstrap/dns.json"),
        serde_json::to_vec_pretty(&rdap_dns(&[
            ("jp", "https://rdap.jprs.jp/"),
            ("com", "https://rdap.verisign.com/com/v1/"),
        ]))
        .unwrap(),
    )
    .unwrap();
    for (p, body) in [
        ("templates/dmca.en.md", "---\nkind: dmca\nstanding: author\nversion: 1\nreviewed_by: \nreviewed_at: \n---\nI am the copyright owner of {work description}.\n"),
        ("texts/common.ja.md", "---\nversion: 1\nreviewed_by: \nreviewed_at: \n---\nこの画像の権利者は {handle}（{account}）です。\n"),
        ("texts/common.en.md", "---\nversion: 1\nreviewed_by: \nreviewed_at: \n---\nThe rights holder of this image is {handle} ({account}).\n"),
        ("terms/ja.md", "---\nversion: 1\n---\n# 利用規約（下書き）\n"),
    ] {
        let path = src.join(p);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }
    ws
}

fn rdap_dns(services: &[(&str, &str)]) -> serde_json::Value {
    json!({"version":"1.0","publication":"2026-09-30T23:00:03Z","description":"RDAP bootstrap file for Domain Name System registrations",
        "services": services.iter().map(|(t,u)| json!([[t],[u]])).collect::<Vec<_>>()})
}

fn soft(seed: u8) -> Arc<dyn BundleSigner> {
    Arc::new(SoftSigner::from_seed([seed; 32]))
}

#[test]
fn validate_build_diff_budget_and_errata() {
    let ws = fixture_clone(&tempdir(), "初版");
    let schema = Schema::new();
    assert!(Editor::validate(&ws, &schema).unwrap().is_empty());
    let r =
        BundleBuilder::build(&ws, &schema, soft(1), "2026-10-04T00:00:00Z", Vec::new()).unwrap();
    assert_eq!(r.out.version, 1);
    assert_eq!(r.previous, None);
    assert_eq!(r.diff.added.len(), r.out.index.files.len());
    assert!(r.warnings.is_empty());
    assert!(ws.reference_dir().join("1/platforms.json.zst").exists());
    assert!(ws.tuf_dir().join("1.reference.json").exists());
    assert_eq!(BundleBuilder::latest_version(&ws), Some(1));
    // 表を直して2版：違いは notices.json だけ
    Editor::edit_table(&ws, "notices.yaml", "n1", "body", Some("ja"), "訂正あり").unwrap();
    let r2 =
        BundleBuilder::build(&ws, &schema, soft(1), "2026-10-05T00:00:00Z", Vec::new()).unwrap();
    assert_eq!(r2.out.version, 2);
    assert_eq!(r2.previous, Some(1));
    assert_eq!(r2.diff.changed, vec!["notices.json".to_string()]);
    assert!(r2.diff.added.is_empty() && r2.diff.removed.is_empty());
    assert!(ws.tuf_dir().join("2.reference.json").exists());
    // 文を直す（前書きは残る）
    Editor::edit_text(
        &ws,
        "texts/common.ja.md",
        "権利者は {handle}（{account}）。",
    )
    .unwrap();
    let t = std::fs::read_to_string(ws.src().join("texts/common.ja.md")).unwrap();
    assert!(
        t.starts_with("---\nversion: 1\n") && t.ends_with("権利者は {handle}（{account}）。\n")
    );
    // 訂正の印：同じ版の目録を書き直し、委任 reference の版が上がる
    let r3 = BundleBuilder::mark_errata(
        &ws,
        soft(1),
        "2026-10-06T00:00:00Z",
        vec![ErrataItem {
            file: "platforms.json".into(),
            since: 1,
            reason: Text3 {
                ja: "誤り".into(),
                zh: "错误".into(),
                en: "wrong".into(),
            },
        }],
    )
    .unwrap();
    assert_eq!(r3.out.version, 2);
    assert_eq!(r3.out.index.corrections.len(), 1);
    assert_eq!(
        r3.out.index.corrections[0].fixed, 2,
        "訂正した版は印を付ける版"
    );
    assert!(ws.tuf_dir().join("3.reference.json").exists());
    let idx: serde_json::Value =
        serde_json::from_slice(&std::fs::read(ws.reference_dir().join("2/index.json")).unwrap())
            .unwrap();
    assert_eq!(idx["corrections"][0]["file"], "platforms.json");
    // 決め10：次の版へ訂正の行を受け継ぐ（版を飛ばして更新したアプリにも届く。第8章 3.4）
    let r4 =
        BundleBuilder::build(&ws, &schema, soft(1), "2026-10-07T00:00:00Z", Vec::new()).unwrap();
    assert_eq!(r4.out.version, 3);
    assert_eq!(
        r4.out.index.corrections.len(),
        1,
        "build_carries_corrections_forward"
    );
    assert_eq!(r4.out.index.corrections[0].fixed, 2);
}

/// 決め10・段1設計 OP2：誤りを含む最初の版が印を付ける版以上、または目録に無いファイルは REF-017。
#[test]
fn errata_refuses_bad_rows() {
    let ws = fixture_clone(&tempdir(), "x");
    let schema = Schema::new();
    BundleBuilder::build(&ws, &schema, soft(1), "2026-10-04T00:00:00Z", Vec::new()).unwrap();
    BundleBuilder::build(&ws, &schema, soft(1), "2026-10-05T00:00:00Z", Vec::new()).unwrap();
    let item = |file: &str, since: u32| ErrataItem {
        file: file.into(),
        since,
        reason: Text3 {
            ja: "誤り".into(),
            zh: "错误".into(),
            en: "wrong".into(),
        },
    };
    for (file, since) in [
        ("platforms.json", 2),
        ("platforms.json", 0),
        ("no-such.json", 1),
    ] {
        let e = BundleBuilder::mark_errata(
            &ws,
            soft(1),
            "2026-10-06T00:00:00Z",
            vec![item(file, since)],
        )
        .unwrap_err();
        assert_eq!(
            (e.category, e.number),
            (core_common::error::Category::REF, 17),
            "{file} {since}"
        );
    }
    BundleBuilder::mark_errata(
        &ws,
        soft(1),
        "2026-10-06T00:00:00Z",
        vec![item("platforms.json", 1)],
    )
    .unwrap();
}

#[test]
fn validate_reports_each_kind_of_issue() {
    let ws = fixture_clone(&tempdir(), "x");
    let schema = Schema::new();
    let src = ws.src();
    // en が欠ける、前書きに version が無い、差し込みが言語で違う、terms の版が違う、置き場に合わないファイル
    Editor::edit_table(&ws, "notices.yaml", "n1", "title", Some("en"), "").unwrap();
    std::fs::write(
        src.join("templates/dmca.ja.md"),
        "---\nkind: dmca\n---\n{著作物}\n",
    )
    .unwrap();
    std::fs::write(
        src.join("texts/common.en.md"),
        "---\nversion: 1\n---\n{handle} only\n",
    )
    .unwrap();
    std::fs::write(src.join("terms/ja.md"), "---\nversion: 2\n---\n# x\n").unwrap();
    std::fs::write(src.join("stray.txt"), "x").unwrap();
    let issues = Editor::validate(&ws, &schema).unwrap();
    let text = BundleBuilder::issues_text(&issues);
    assert!(
        text.contains("notices.yaml: /rows[0]/title：ja・zh・en"),
        "{text}"
    );
    assert!(
        text.contains("templates/dmca.ja.md: 前書きに version が無い"),
        "{text}"
    );
    assert!(
        text.contains("templates/dmca: 差し込みの名前が言語で違う"),
        "{text}"
    );
    assert!(
        text.contains("texts/common: 差し込みの名前が言語で違う"),
        "{text}"
    );
    assert!(
        text.contains("terms/ja.md: terms.yaml の version と違う"),
        "{text}"
    );
    assert!(
        text.contains("stray.txt: 置き場に合わないファイル"),
        "{text}"
    );
    assert_eq!(
        BundleBuilder::build(&ws, &schema, soft(1), "2026-10-04T00:00:00Z", Vec::new())
            .unwrap_err()
            .number_text(),
        "REF-013"
    );
    // 無い行・無い欄
    assert_eq!(
        Editor::edit_table(&ws, "notices.yaml", "nope", "title", None, "x")
            .unwrap_err()
            .number_text(),
        "REF-013"
    );
    assert_eq!(
        Editor::edit_table(&ws, "terms.yaml", "", "nope", None, "x")
            .unwrap_err()
            .number_text(),
        "REF-013"
    );
    assert_eq!(
        Workspace::open(&tempdir()).unwrap_err().number_text(),
        "REF-014"
    );
    let ph = placeholder_names("a {x} b {{not}} c {y z}\n{");
    assert_eq!(
        ph.into_iter().collect::<Vec<_>>(),
        vec!["x".to_string(), "y z".to_string()]
    );
}

/// そのままの JSON も形に通す（第1章 8.3 の「参照情報の各ファイル」を読み書きのたびに検証。段1設計 決め26）。
/// 形に合わない vex.json は表と同じ「<形> に合わない」になり、包みも作らない（core-ref の取り込みが拒む物を作らない）。
#[test]
fn raw_json_is_checked_against_its_schema() {
    let ws = fixture_clone(&tempdir(), "x");
    let schema = Schema::new();
    assert!(Editor::validate(&ws, &schema).unwrap().is_empty());
    let path = ws.src().join("vex.json");
    let mut vex: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    // CSAF の版が違う
    vex["document"]["csaf_version"] = json!("2.1");
    std::fs::write(&path, serde_json::to_vec_pretty(&vex).unwrap()).unwrap();
    let text = BundleBuilder::issues_text(&Editor::validate(&ws, &schema).unwrap());
    assert!(
        text.contains("vex.json: nrsd.ref.vex/1 に合わない"),
        "{text}"
    );
    assert_eq!(
        BundleBuilder::build(&ws, &schema, soft(1), "2026-10-04T00:00:00Z", Vec::new())
            .unwrap_err()
            .number_text(),
        "REF-013"
    );
    // 勧告が0件（OASIS CSAF 2.0 の schema は vulnerabilities に1つ以上、4.5 の VEX の型は product_tree を求める）
    vex["document"]["csaf_version"] = json!("2.0");
    vex["vulnerabilities"] = json!([]);
    std::fs::write(&path, serde_json::to_vec_pretty(&vex).unwrap()).unwrap();
    let text = BundleBuilder::issues_text(&Editor::validate(&ws, &schema).unwrap());
    assert!(
        text.contains("vex.json: nrsd.ref.vex/1 に合わない"),
        "{text}"
    );
    vex.as_object_mut().unwrap().remove("product_tree");
    vex["vulnerabilities"] = json!([{"cve":"CVE-2026-0001","notes":[{"category":"summary","text":"x"}],"product_status":{"known_not_affected":["CSAFPID-0001"]}}]);
    std::fs::write(&path, serde_json::to_vec_pretty(&vex).unwrap()).unwrap();
    let text = BundleBuilder::issues_text(&Editor::validate(&ws, &schema).unwrap());
    assert!(
        text.contains("vex.json: nrsd.ref.vex/1 に合わない"),
        "{text}"
    );
}

/// 第9章 4.3 の役割を全部そろえ、core-ref の検証器で通す。
#[test]
fn tuf_chain_signed_here_verifies_with_core_ref() {
    let ws = fixture_clone(&tempdir(), "x");
    let schema = Schema::new();
    let offline = soft(1);
    let token = soft(2);
    let online = soft(3);
    let keys = RoleKeySet::standard(
        offline.public_key(),
        vec![token.public_key()],
        online.public_key(),
    );
    let repo = TufRepo::new(ws.tuf_dir());
    let root = repo
        .init_root(&keys, std::slice::from_ref(&offline), 365)
        .unwrap();
    assert!(ws.tuf_dir().join("1.root.json").exists());
    assert_eq!(
        repo.init_root(&keys, std::slice::from_ref(&offline), 365)
            .unwrap_err()
            .number_text(),
        "REF-015"
    );
    // 包み（委任 reference はトークンの鍵）
    let r = BundleBuilder::build(
        &ws,
        &schema,
        token.clone(),
        "2026-10-04T00:00:00Z",
        Vec::new(),
    )
    .unwrap();
    assert_eq!(
        repo.sign_targets(&keys, std::slice::from_ref(&offline), 180)
            .unwrap(),
        1
    );
    let dist = tempdir();
    std::fs::write(dist.join("app.AppImage"), b"binary").unwrap();
    let rt = ReleaseTarget::from_file(&dist.join("app.AppImage"), "2026.10.1", Some("2026.9.1"))
        .unwrap();
    assert_eq!(
        repo.sign_release(
            std::slice::from_ref(&offline),
            180,
            std::slice::from_ref(&rt)
        )
        .unwrap(),
        1
    );
    // オンラインの鍵で snapshot・timestamp
    assert_eq!(
        repo.sign_online(std::slice::from_ref(&online), Expiry::default())
            .unwrap(),
        (1, 1)
    );
    // targets の鍵で snapshot は署名できない
    assert_eq!(
        repo.sign_online(std::slice::from_ref(&offline), Expiry::default())
            .unwrap_err()
            .number_text(),
        "REF-015"
    );
    let loaded = Tough.verify(&root, &repo.tuf_set(), true).unwrap();
    assert!(loaded
        .target(&format!("reference/{}/index.json", r.out.version))
        .is_some());
    assert!(loaded.target("dist/app.AppImage").is_some());
    assert_eq!(
        loaded.release_minimum_version(),
        Some(semver::Version::new(2026, 9, 1))
    );
    // 鍵の入れ替え：root 2 は古い鍵と新しい鍵の両方の署名を持ち、起点が root 1 でも通る
    let offline2 = soft(4);
    let keys2 = RoleKeySet::standard(
        offline2.public_key(),
        vec![token.public_key()],
        online.public_key(),
    );
    repo.rotate_root(&keys2, &[offline.clone(), offline2.clone()], 365)
        .unwrap();
    let root2: serde_json::Value =
        serde_json::from_slice(&std::fs::read(ws.tuf_dir().join("2.root.json")).unwrap()).unwrap();
    assert_eq!(root2["signatures"].as_array().unwrap().len(), 2);
    assert_eq!(
        repo.sign_targets(&keys2, std::slice::from_ref(&offline2), 180)
            .unwrap(),
        2
    );
    // 古い鍵のままの release は新しい委任の鍵に合わない（署名し直すまで通らない）
    repo.sign_online(std::slice::from_ref(&online), Expiry::default())
        .unwrap();
    assert_eq!(
        Tough
            .verify(&root, &repo.tuf_set(), true)
            .err()
            .map(|e| e.number_text()),
        Some("REF-003".to_string())
    );
    assert_eq!(
        repo.sign_release(std::slice::from_ref(&offline2), 180, &[rt])
            .unwrap(),
        2
    );
    repo.sign_online(std::slice::from_ref(&online), Expiry::default())
        .unwrap();
    let loaded2 = Tough.verify(&root, &repo.tuf_set(), true).unwrap();
    assert!(loaded2.target("dist/app.AppImage").is_some());
    assert_eq!(repo.latest("root"), Some(2));
    assert_eq!(repo.latest("timestamp"), Some(3));
}

/// 決め33 (1)：前の root の鍵のしきい値で確かめられない版は REF-015 で、書かない。tough は署名者が root の鍵の一覧に
/// 1つも無ければ断る（editor/keys.rs 93行）が、一覧にあって root の役割に無い鍵（snapshot・timestamp の鍵）だけなら、
/// 署名の無い root を作る（editor/signed.rs 104行は Root のしきい値を見ない）。残る鍵（トークン）が共に署名すれば通る。
#[test]
fn rotate_root_refuses_a_root_the_previous_root_cannot_verify() {
    let ws = fixture_clone(&tempdir(), "x");
    let (offline, token, online) = (soft(1), soft(2), soft(3));
    let keys = RoleKeySet::standard(
        offline.public_key(),
        vec![token.public_key()],
        online.public_key(),
    );
    let repo = TufRepo::new(ws.tuf_dir());
    repo.init_root(&keys, std::slice::from_ref(&offline), 365)
        .unwrap();
    // オフラインの鍵を失い、新しいオフラインの鍵だけで入れ替えようとする
    let offline2 = soft(4);
    let keys2 = RoleKeySet::standard(
        offline2.public_key(),
        vec![token.public_key()],
        online.public_key(),
    );
    assert_eq!(
        repo.rotate_root(&keys2, std::slice::from_ref(&offline2), 365)
            .unwrap_err()
            .number_text(),
        "REF-015"
    );
    // 取り違え：snapshot・timestamp の鍵（root の鍵の一覧にあり root の役割に無い）で署名する
    assert_eq!(
        repo.rotate_root(&keys2, std::slice::from_ref(&online), 365)
            .unwrap_err()
            .number_text(),
        "REF-015"
    );
    assert!(
        !ws.tuf_dir().join("2.root.json").exists(),
        "前の root がたどれない版を書いた"
    );
    repo.rotate_root(&keys2, &[offline2, token], 365).unwrap();
    assert_eq!(repo.latest("root"), Some(2));
}

/// 決め33 の AO1：自分の root の鍵で署名されない版1は書かない（snapshot・timestamp の鍵だけでは署名の無い版1に
/// なる）。
#[test]
fn init_root_refuses_a_root_its_own_keys_do_not_sign() {
    let ws = fixture_clone(&tempdir(), "x");
    let online = soft(3);
    let keys = RoleKeySet::standard(
        soft(1).public_key(),
        vec![soft(2).public_key()],
        online.public_key(),
    );
    let repo = TufRepo::new(ws.tuf_dir());
    assert_eq!(
        repo.init_root(&keys, std::slice::from_ref(&online), 365)
            .unwrap_err()
            .number_text(),
        "REF-015"
    );
    assert!(!ws.tuf_dir().join("1.root.json").exists());
}

/// 決め34 (1)(2)：お知らせの表に行を足すと、包みの `notices.json` にその行が載る（手順書 06 の段2・07 の段6）。同じ
/// id・3言語のそろわない行・形に合わない行・並びの印の付いた行・行の無い表は REF-013 で、ファイルは変わらない。
#[test]
fn add_table_row_appends_a_notice() {
    use crate::commands;
    let root = tempdir();
    let ws = fixture_clone(&root, "a");
    let (_g, home) = commands_on(&root);
    let notices = ws.src().join("notices.yaml");
    let row = "id: n2\ndate: '2026-12-17'\nkind: info\ntitle:\n  ja: 題\n  zh: 题\n  en: t\nbody:\n  ja: 本文\n  zh: 正文\n  en: body\nexpires: null\n";
    let before = std::fs::read_to_string(&notices).unwrap();
    for (bad, why) in [
        (row.replace("id: n2", "id: n1"), "同じ id"),
        (row.replace("  en: body\n", ""), "3言語がそろわない"),
        (row.replace("kind: info", "kind: rumor"), "形に合わない"),
        (format!("- {}", row.replace('\n', "\n  ")), "並びの印"),
    ] {
        assert_eq!(
            commands::add_table_row("notices.yaml".into(), bad)
                .err()
                .map(|e| e.number_text()),
            Some("REF-013".to_string()),
            "{why}"
        );
        assert_eq!(std::fs::read_to_string(&notices).unwrap(), before, "{why}");
    }
    assert_eq!(
        commands::add_table_row("minimum-version.yaml".into(), row.into())
            .unwrap_err()
            .number_text(),
        "REF-013"
    );
    commands::add_table_row("notices.yaml".into(), row.into()).unwrap();
    let t = commands::read_table("notices.yaml".into()).unwrap();
    assert_eq!(t.value["rows"][1]["id"], "n2");
    let r = BundleBuilder::build(
        &ws,
        &Schema::new(),
        soft(2),
        "2026-12-17T00:00:00Z",
        Vec::new(),
    )
    .unwrap();
    let bundle = core_ref::bundle::RefBundle::open(&r.out.dir).unwrap();
    assert!(
        bundle
            .notices()
            .iter()
            .any(|n| n.id == "n2" && n.body.en == "body"),
        "包みに足した行が無い"
    );
    std::env::remove_var("NRSD_OPERATOR_HOME");
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&home);
}

/// 決め34 (4)：表の編集は頭の注（SPDX の見出し）と最上位の鍵の上の注を残す（REUSE.toml の注記は reference/src の
/// YAML を覆わないので、見出しが消えると `reuse lint` が外れる）。見出しの字句は割って書く（この源の見出しと読まれない）。
#[test]
fn edit_table_keeps_the_comments() {
    let ws = fixture_clone(&tempdir(), "x");
    let copyright = format!("# SPDX-{}: 2026 NRSD", "FileCopyrightText");
    let license = format!("# SPDX-{}: Apache-2.0", "License-Identifier");
    let text = format!(
        "{copyright}\n#\n{license}\n#\n# 最低限の版。\napp: 0.1.0\nreason:\n  ja: 初版\n  zh: 初版\n  en: first\n\
         date: '2026-10-03'\n# 確かめる頁の SHA-256。\nverify_page_sha256:\n  ja: aa\n  zh: bb\n  en: cc\n"
    );
    std::fs::write(ws.src().join("minimum-version.yaml"), &text).unwrap();
    Editor::edit_table(&ws, "minimum-version.yaml", "", "app", None, "2026.10.3").unwrap();
    let out = std::fs::read_to_string(ws.src().join("minimum-version.yaml")).unwrap();
    assert!(
        out.starts_with(&format!(
            "{copyright}\n#\n{license}\n#\n# 最低限の版。\napp: 2026.10.3\n"
        )),
        "{out}"
    );
    assert!(
        out.contains("# 確かめる頁の SHA-256。\nverify_page_sha256:"),
        "{out}"
    );
}

#[test]
fn iana_diff_and_accept() {
    let ws = fixture_clone(&tempdir(), "x");
    let fetched = vec![
        (
            "dns".to_string(),
            rdap_dns(&[
                ("jp", "https://rdap.jprs.jp/"),
                ("net", "https://rdap.verisign.com/net/v1/"),
            ]),
        ),
        (
            "ipv4".to_string(),
            rdap_dns(&[("1.0.0.0/8", "https://rdap.apnic.net/")]),
        ),
    ];
    let d = IanaBootstrap::diff(&ws, &fetched);
    assert_eq!(d[0].1.added, vec!["net".to_string()]);
    assert_eq!(d[0].1.removed, vec!["com".to_string()]);
    assert_eq!(d[1].1.added, vec!["1.0.0.0/8".to_string()]);
    let w = IanaBootstrap::accept(&ws, &fetched).unwrap();
    assert_eq!(
        w,
        vec![
            "rdap-bootstrap/dns.json".to_string(),
            "rdap-bootstrap/ipv4.json".to_string()
        ]
    );
    assert!(IanaBootstrap::diff(&ws, &fetched)
        .iter()
        .all(|(_, d)| d == &Default::default()));
    assert!(Editor::validate(&ws, &Schema::new()).unwrap().is_empty());
}

/// 鍵のファイルは tauri-cli と同じ部品（minisign）で読め、どちらの署名ももう一方で検証できる。
#[test]
fn key_file_matches_minisign_and_tauri_form() {
    assert_eq!(
        crate::keyfile::params_for_test(OPSLIMIT, MEMLIMIT),
        (15, 8, 1)
    );
    let k = KeyFile::generate().unwrap();
    let dir = tempdir();
    let p = dir.join("update.key");
    k.save(&p, "pass word", "nrsd test key", false).unwrap();
    assert!(dir.join("update.key.pub").exists());
    let k2 = KeyFile::load(&p, "pass word").unwrap();
    assert_eq!(k2.key_id, k.key_id);
    assert_eq!(k2.signing.to_bytes(), k.signing.to_bytes());
    assert_eq!(
        KeyFile::load(&p, "wrong").unwrap_err().number_text(),
        "UPD-006"
    );
    assert_eq!(
        KeyFile::from_tauri_string("bm90IGEga2V5", "x")
            .unwrap_err()
            .number_text(),
        "UPD-006"
    );
    // minisign（tauri-cli 2.12 の部品）で読む
    let text = std::fs::read_to_string(&p).unwrap();
    let decoded = String::from_utf8(
        base64::Engine::decode(&base64::engine::general_purpose::STANDARD, text.trim()).unwrap(),
    )
    .unwrap();
    let sk = minisign::SecretKeyBox::from_string(&decoded)
        .unwrap()
        .into_secret_key(Some("pass word".to_string()))
        .unwrap();
    let pk_text = std::fs::read_to_string(dir.join("update.key.pub")).unwrap();
    let pk_decoded = String::from_utf8(
        base64::Engine::decode(&base64::engine::general_purpose::STANDARD, pk_text.trim()).unwrap(),
    )
    .unwrap();
    let pk = minisign::PublicKeyBox::from_string(&pk_decoded)
        .unwrap()
        .into_public_key()
        .unwrap();
    assert_eq!(sk.keynum(), &k.key_id[..]);
    // minisign の署名 → core-store の検証
    let data = b"distributable";
    let sig = minisign::sign(
        Some(&pk),
        &sk,
        &data[..],
        Some("timestamp:1\tfile:a\tversion:1.0.0"),
        None,
    )
    .unwrap();
    let parsed = core_store::minisign::SignatureBox::parse(&sig.into_string()).unwrap();
    core_store::minisign::verify(&k.public(), &parsed, data).unwrap();
    // 本ブロックの署名 → minisign の検証（trusted comment は tauri-cli の形）
    let art = dir.join("app.AppImage");
    std::fs::write(&art, data).unwrap();
    let s = ReleaseSigner::sign_update(&k, &art, "2026.10.1", 1_700_000_000).unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.join("app.AppImage.sig")).unwrap(),
        s
    );
    let s_decoded = String::from_utf8(
        base64::Engine::decode(&base64::engine::general_purpose::STANDARD, s.trim()).unwrap(),
    )
    .unwrap();
    let sb = minisign::SignatureBox::from_string(&s_decoded).unwrap();
    assert_eq!(
        sb.trusted_comment().unwrap(),
        "timestamp:1700000000\tfile:app.AppImage\tversion:2026.10.1"
    );
    minisign::verify(
        &pk,
        &sb,
        std::io::Cursor::new(&data[..]),
        true,
        false,
        false,
    )
    .unwrap();
    assert_eq!(
        ReleaseSigner::trusted_comment("a\tb", "1", 1)
            .unwrap_err()
            .number_text(),
        "UPD-009"
    );
    // 合言葉なし（minisign と同じく暗号化しない）
    let plain = k.to_tauri_string("", "c").unwrap();
    assert_eq!(
        KeyFile::from_tauri_string(&plain, "").unwrap().key_id,
        k.key_id
    );
}

#[test]
fn verify_hashes_app_tar_and_update_json() {
    let dir = tempdir();
    std::fs::write(dir.join("a.exe"), b"aaa").unwrap();
    std::fs::write(dir.join("b.AppImage"), b"bbb").unwrap();
    let sums = format!(
        "{}  a.exe\n{}  b.AppImage\n",
        core_common::hash::hex(&core_common::hash::sha256(b"aaa")),
        core_common::hash::hex(&core_common::hash::sha256(b"bbb"))
    );
    assert_eq!(
        ReleaseSigner::verify_hashes(&dir, &sums).unwrap(),
        vec!["a.exe".to_string(), "b.AppImage".to_string()]
    );
    std::fs::write(dir.join("b.AppImage"), b"bbc").unwrap();
    assert_eq!(
        ReleaseSigner::verify_hashes(&dir, &sums)
            .unwrap_err()
            .number_text(),
        "UPD-008"
    );
    assert_eq!(
        ReleaseSigner::verify_hashes(&dir, "")
            .unwrap_err()
            .number_text(),
        "UPD-008"
    );
    // .app.tar.gz：根のフォルダー込み
    let app = dir.join("c2pa4cosplayer.app");
    std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
    std::fs::write(app.join("Contents/MacOS/c2pa4cosplayer"), b"bin").unwrap();
    std::fs::write(app.join("Contents/Info.plist"), b"<plist/>").unwrap();
    let out = ReleaseSigner::make_app_tar_gz(&app, &dir.join("c2pa4cosplayer.app.tar.gz")).unwrap();
    let f = std::fs::File::open(&out).unwrap();
    let mut ar = tar::Archive::new(flate2::read::GzDecoder::new(f));
    let mut names: Vec<String> = ar
        .entries()
        .unwrap()
        .map(|e| e.unwrap().path().unwrap().to_string_lossy().to_string())
        .collect();
    names.sort();
    assert!(
        names.iter().all(|n| n.starts_with("c2pa4cosplayer.app")),
        "{names:?}"
    );
    assert!(names.contains(&"c2pa4cosplayer.app/Contents/MacOS/c2pa4cosplayer".to_string()));
    assert_eq!(
        ReleaseSigner::make_app_tar_gz(&dir, &dir.join("x.tar.gz"))
            .unwrap_err()
            .number_text(),
        "UPD-008"
    );
    // 更新の案内（GitHub 用・ミラー用）
    let schema = Schema::new();
    let gh =
        url::Url::parse("https://github.com/nrsd/c2pa4cosplayer/releases/download/v2026.10.1/")
            .unwrap();
    let mirror = url::Url::parse("https://mirror.example.hk/c2pa4cosplayer/2026.10.1/").unwrap();
    let arts = vec![
        (
            "linux-x86_64".to_string(),
            "c2pa4cosplayer.AppImage".to_string(),
            "c2lnMQ==".to_string(),
        ),
        (
            "windows-x86_64".to_string(),
            "c2pa4cosplayer-setup.exe".to_string(),
            "c2lnMg==".to_string(),
        ),
    ];
    let (g, m) = ReleaseSigner::make_update_json_pair(
        &schema,
        "2026.10.1",
        "notes",
        "2026-10-04T00:00:00Z",
        &gh,
        &mirror,
        &arts,
    )
    .unwrap();
    assert_eq!(g["platforms"]["linux-x86_64"]["url"], "https://github.com/nrsd/c2pa4cosplayer/releases/download/v2026.10.1/c2pa4cosplayer.AppImage");
    assert_eq!(
        m["platforms"]["windows-x86_64"]["url"],
        "https://mirror.example.hk/c2pa4cosplayer/2026.10.1/c2pa4cosplayer-setup.exe"
    );
    assert_eq!(
        g["platforms"]["linux-x86_64"]["signature"],
        m["platforms"]["linux-x86_64"]["signature"]
    );
    assert_eq!(
        ReleaseSigner::make_update_json(&schema, "v1", "n", "2026-10-04T00:00:00Z", &[])
            .unwrap_err()
            .number_text(),
        "REF-008"
    );
    assert_eq!(
        ReleaseSigner::make_update_json(&schema, "1.2.3", "n", "not a date", &[])
            .unwrap_err()
            .number_text(),
        "REF-008"
    );
}

#[test]
fn usb_export_verify_and_clear() {
    let src = tempdir();
    std::fs::create_dir_all(src.join("tuf")).unwrap();
    std::fs::write(src.join("app.AppImage.sig"), b"sig").unwrap();
    std::fs::write(src.join("latest.json"), b"{}").unwrap();
    std::fs::write(src.join("tuf/1.release.json"), b"{}").unwrap();
    let usb = tempdir();
    let m = Publisher::export_usb(&src, &usb).unwrap();
    let text = std::fs::read_to_string(&m).unwrap();
    assert_eq!(text.lines().count(), 3);
    assert!(text.contains("  release/tuf/1.release.json"));
    assert_eq!(Publisher::verify_usb(&usb).unwrap().len(), 3);
    std::fs::write(usb.join("release/latest.json"), b"{ }").unwrap();
    assert_eq!(
        Publisher::verify_usb(&usb).unwrap_err().number_text(),
        "UPD-007"
    );
    std::fs::write(usb.join("release/latest.json"), b"{}").unwrap();
    std::fs::write(usb.join("release/extra.bin"), b"x").unwrap();
    assert_eq!(
        Publisher::verify_usb(&usb).unwrap_err().number_text(),
        "UPD-007"
    );
    Publisher::clear_usb(&usb).unwrap();
    assert!(!usb.join("release").exists() && !usb.join(crate::publisher::MANIFEST).exists());
    assert_eq!(
        Publisher::verify_usb(&usb).unwrap_err().number_text(),
        "UPD-007"
    );
    assert_eq!(
        Publisher::export_usb(&tempdir(), &usb)
            .unwrap_err()
            .number_text(),
        "UPD-007"
    );
}

#[test]
fn git_commit_in_clone() {
    let root = tempdir();
    let ws = fixture_clone(&root, "x");
    let git = |args: &[&str]| {
        let o = std::process::Command::new("git")
            .args(args)
            .current_dir(&root)
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    };
    git(&["init", "-q"]);
    git(&["config", "user.email", "t@example.com"]);
    git(&["config", "user.name", "t"]);
    git(&["config", "commit.gpgsign", "false"]);
    let opts = GitOptions {
        sign: false,
        push: false,
        pr: false,
    };
    let h = Publisher::commit_and_pr(&ws, "reference: 初版", opts).unwrap();
    assert_eq!(h.len(), 40);
    // 変更が無ければ失敗
    assert_eq!(
        Publisher::commit_and_pr(&ws, "again", opts)
            .unwrap_err()
            .number_text(),
        "REF-016"
    );
    Editor::edit_table(&ws, "terms.yaml", "", "version", None, "2").unwrap();
    let h2 = Publisher::commit_and_pr(&ws, "terms 2", opts).unwrap();
    assert_ne!(h, h2);
}

#[test]
fn config_roundtrip_under_operator_home() {
    let _g = operator_home();
    let home = tempdir();
    std::env::set_var("NRSD_OPERATOR_HOME", &home);
    let mut c = OperatorConfig::load();
    assert_eq!(c, OperatorConfig::default());
    c.clone = Some(PathBuf::from("/tmp/clone"));
    c.update_key = Some(PathBuf::from("/keys/update.key"));
    c.save().unwrap();
    assert_eq!(OperatorConfig::path(), home.join("operator.json"));
    assert_eq!(OperatorConfig::load(), c);
    assert_eq!(
        OperatorConfig::default()
            .clone_dir()
            .unwrap_err()
            .number_text(),
        "REF-014"
    );
    std::env::remove_var("NRSD_OPERATOR_HOME");
}

/// 開発用の包み（devbundle）：原稿から包みと TUF の連鎖を作り、core-ref の検証器と同梱の Store が読める。
#[test]
fn dev_bundle_builds_from_reference_src_and_verifies() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let out = tempdir().join("assets-reference");
    let r = crate::devbundle::write_dev_bundle(&root, &out, "2026-10-12T00:00:00Z").unwrap();
    assert_eq!(r.version, 1);
    assert!(out.join("reference").join("1").join("index.json").exists());
    assert!(out.join("tuf").join("1.root.json").exists());
    let repo = TufRepo::new(out.join("tuf"));
    let loaded = Tough
        .verify(&r.trusted_root, &repo.tuf_set(), true)
        .unwrap();
    assert!(loaded.target("reference/1/index.json").is_some());
    let store = core_ref::store::Store::open(&tempdir(), Some(&out), Arc::new(Schema::new()));
    assert_eq!(store.bundled_version(), 1);
    // テンプレートが包みにある（第4章 8.4 の既定。L4 の流れ2が要る）
    assert!(out.join("reference").join("1").join("templates").is_dir());
}

/// 同梱の包みと root の組み込み（第8章 3.4・第9章 4.3）：運営者ツールの写しの `site/` の形（devbundle と同じ）から
/// `tools/bundle_assets.py` が殻の資源に写した物を、中心の Store と検証器が読める（P-9 の段1設計 決め35）。
#[test]
fn bundle_assets_output_is_what_the_core_reads() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let tmp = tempdir();
    let site = tmp.join("site");
    let assets = tmp.join("assets");
    let r = crate::devbundle::write_dev_bundle(&root, &site, "2026-10-12T00:00:00Z").unwrap();
    let python = std::env::var("NRSD_TOOLS_PYTHON").unwrap_or_else(|_| "python3".to_string());
    let out = std::process::Command::new(python)
        .arg(root.join("tools/bundle_assets.py"))
        .arg("--site")
        .arg(&site)
        .arg("--assets")
        .arg(&assets)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let bundled = assets.join("reference");
    let store = core_ref::store::Store::open(&tempdir(), Some(&bundled), Arc::new(Schema::new()));
    assert_eq!(store.bundled_version(), r.version, "同梱の版");
    let embedded =
        std::fs::read(assets.join("tuf").join("root.json")).expect("assets/tuf/root.json");
    assert_eq!(embedded, r.trusted_root, "埋め込む root は初版の root");
    let loaded = Tough.verify(&embedded, &store.tuf_set(), true).unwrap();
    let index = format!("reference/{}/index.json", r.version);
    assert!(loaded.target(&index).is_some(), "{index}");
}

/// S-15 誤りのある版：案内を1つ前の版に戻し（update-json）、誤りの配布物を除いた release.json を版＋1で出す（tuf-release）。
/// 検証器は新しい release.json に誤りの配布物のハッシュを持たない。
#[test]
fn s15_rollback_and_reissue_without_the_bad_artifact() {
    let ws = fixture_clone(&tempdir(), "x");
    let schema = Schema::new();
    let offline = soft(1);
    let token = soft(2);
    let online = soft(3);
    let keys = RoleKeySet::standard(
        offline.public_key(),
        vec![token.public_key()],
        online.public_key(),
    );
    let repo = TufRepo::new(ws.tuf_dir());
    let root = repo
        .init_root(&keys, std::slice::from_ref(&offline), 365)
        .unwrap();
    BundleBuilder::build(&ws, &schema, token, "2026-10-04T00:00:00Z", Vec::new()).unwrap();
    repo.sign_targets(&keys, std::slice::from_ref(&offline), 180)
        .unwrap();
    let dist = tempdir();
    std::fs::write(dist.join("good.AppImage"), b"good").unwrap();
    std::fs::write(dist.join("bad.AppImage"), b"bad").unwrap();
    let good = ReleaseTarget::from_file(&dist.join("good.AppImage"), "2026.10.1", None).unwrap();
    let bad = ReleaseTarget::from_file(&dist.join("bad.AppImage"), "2026.10.2", None).unwrap();
    // 版1：良い物と、後で誤りと分かる物
    assert_eq!(
        repo.sign_release(std::slice::from_ref(&offline), 180, &[good.clone(), bad])
            .unwrap(),
        1
    );
    repo.sign_online(std::slice::from_ref(&online), Expiry::default())
        .unwrap();
    let loaded = Tough.verify(&root, &repo.tuf_set(), true).unwrap();
    assert!(loaded.target("dist/bad.AppImage").is_some());
    // 誤りが分かった：誤りの配布物を除いて版＋1
    assert_eq!(
        repo.sign_release(
            std::slice::from_ref(&offline),
            180,
            std::slice::from_ref(&good)
        )
        .unwrap(),
        2
    );
    repo.sign_online(std::slice::from_ref(&online), Expiry::default())
        .unwrap();
    let loaded = Tough.verify(&root, &repo.tuf_set(), true).unwrap();
    assert!(
        loaded.target("dist/bad.AppImage").is_none(),
        "誤りの配布物のハッシュが残っている"
    );
    assert!(loaded.target("dist/good.AppImage").is_some());
    // 案内は1つ前の版（良い物だけ）で作り直せる
    let j = ReleaseSigner::make_update_json(
        &schema,
        "2026.10.1",
        "rollback",
        "2026-10-05T00:00:00Z",
        &[],
    )
    .unwrap();
    assert_eq!(j["version"], "2026.10.1");
}

/// 運営の試験（T-O-01・T-O-03）の手伝い：鍵のファイル（合言葉は空：keyfile.rs 66行で暗号化しない。scrypt の計算を
/// 省き、試験を数秒で終える）、設定、CI の `tuf-online` の仕事（main.rs の `TufOnline` と同じ）。
struct OpsKit {
    root: PathBuf,
    tuf: PathBuf,
    keys: PathBuf,
}

impl OpsKit {
    fn new(root: &Path, ws: &Workspace) -> OpsKit {
        OpsKit {
            root: root.to_path_buf(),
            tuf: ws.tuf_dir(),
            keys: tempdir(),
        }
    }
    fn key(&self, name: &str) -> PathBuf {
        let p = self.keys.join(format!("{name}.key"));
        crate::commands::keygen(p.clone(), String::new(), name.into(), false).unwrap();
        p
    }
    /// トークンの代わり：鍵のファイルと、その公開鍵の Ed25519 の SPKI の PEM（段1設計 決め33）。
    fn token(&self, name: &str) -> (PathBuf, PathBuf) {
        let k = self.key(name);
        let public = KeyFile::load(&k, "")
            .unwrap()
            .signing
            .verifying_key()
            .to_bytes();
        let pem = self.keys.join(format!("{name}.pem"));
        std::fs::write(&pem, crate::signer::ed25519_spki_pem(&public)).unwrap();
        (k, pem)
    }
    fn set_keys(&self, offline: &Path, online: &Path, update: Option<&Path>) {
        crate::commands::set_config(OperatorConfig {
            clone: Some(self.root.clone()),
            offline_key: Some(offline.to_path_buf()),
            online_key: Some(online.to_path_buf()),
            update_key: update.map(Path::to_path_buf),
            ..OperatorConfig::default()
        })
        .unwrap();
    }
    fn online_sign(&self, online: &Path) {
        let s: Arc<dyn BundleSigner> =
            Arc::new(SoftSigner::new(&KeyFile::load(online, "").unwrap()));
        TufRepo::new(self.tuf.clone())
            .sign_online(&[s], Expiry::default())
            .unwrap();
    }
}

/// T-O-03（試験の設計書 03。手順書 05 の段4）：第1章 18.3 の4 の分岐を運営者ツールの命令で1度ずつ通し、`site/` を
/// 手元の HTTP で出して、アプリの取得（core-ref の `Fetcher`）が入れ替えた鍵の包み・案内を取り、事故の鍵の物と
/// 入れ替えの前の root の物を取らない事を見る（段1設計 決め33、core-ref の段1設計 決め28）。トークンは鍵のファイル
/// （Ed25519 の SPKI の PEM を公開鍵のファイルにする）で代える。
#[test]
fn t_o_03_key_accidents_through_the_commands() {
    use crate::commands::{self, Cosign};
    use core_ref::Outcome;
    let root = tempdir();
    let ws = fixture_clone(&root, "k");
    let (_g, home) = commands_on(&root);
    let kit = OpsKit::new(&root, &ws);
    let pw = || String::new();
    let key = |name: &str| kit.key(name);
    let token = |name: &str| kit.token(name);
    let set_keys = |offline: &Path, online: &Path| kit.set_keys(offline, online, None);
    let online_sign = |online: &Path| kit.online_sign(online);
    let dist = tempdir().join("app.AppImage");
    std::fs::write(&dist, b"app").unwrap();
    let release = |version: &str| {
        commands::tuf_release(pw(), vec![dist.clone()], version.into(), None).unwrap();
    };
    let manifest = |version: &str| {
        serde_json::to_vec(&json!({"version": version, "notes": "n", "pub_date": "2026-12-17T00:00:00Z",
            "platforms": {"linux-x86_64": {"signature": "sig", "url": "https://example.org/dist/app.AppImage"}}}))
        .unwrap()
    };
    let refused = |o: Outcome| match o {
        Outcome::Rejected(e) => e.number_text(),
        other => panic!("断られていない：{other:?}"),
    };
    let (offline, online) = (key("offline"), key("online"));
    let (t1, t1_pem) = token("t1");
    let (t2, t2_pem) = token("t2");
    set_keys(&offline, &online);

    // 初めの置き場：root 1 {オフライン, 主 t1}、委任 reference {t1, t2}
    commands::tuf_init(vec![t1_pem.clone(), t2_pem.clone()], pw()).unwrap();
    commands::build(pw(), Some(t1.clone()), None).unwrap();
    commands::tuf_targets(vec![t1_pem.clone(), t2_pem.clone()], pw()).unwrap();
    release("1.0.0");
    online_sign(&online);
    let embedded = std::fs::read(ws.tuf_dir().join("1.root.json")).unwrap();
    let site = core_ref::testing::serve(ws.site());
    let app = core_ref::testing::test_client(
        tempdir(),
        None,
        std::slice::from_ref(&site),
        &embedded,
        true,
    );
    assert!(matches!(app.fetcher.refresh(), Outcome::Updated(1)));

    // 主のトークン（root の2本目）の事故：予備 t2 を主に、新しい予備 t3。root と委任を入れ替え、予備で包みを出す
    let (t3, t3_pem) = token("t3");
    assert_eq!(
        commands::tuf_rotate(vec![t2_pem.clone(), t3_pem.clone()], pw(), None, false).unwrap(),
        2
    );
    commands::tuf_targets(vec![t2_pem.clone(), t3_pem.clone()], pw()).unwrap();
    commands::build(pw(), Some(t2.clone()), None).unwrap();
    online_sign(&online);
    assert!(matches!(app.fetcher.refresh(), Outcome::Updated(2)));
    assert!(
        app.data.join("tuf/2.root.json").exists(),
        "網から検証した root を手元に書く（TUF の仕様 5.3.8）"
    );
    // 事故の鍵 t1 で署名した包みは取らない
    commands::build(pw(), Some(t1), None).unwrap();
    online_sign(&online);
    assert_eq!(refused(app.fetcher.refresh()), "REF-003");

    // トークンの両方（t2・t3）の事故：新しい t4（主）・t5
    let (t4, t4_pem) = token("t4");
    let (_t5, t5_pem) = token("t5");
    let tokens = vec![t4_pem.clone(), t5_pem.clone()];
    assert_eq!(
        commands::tuf_rotate(tokens.clone(), pw(), None, false).unwrap(),
        3
    );
    commands::tuf_targets(tokens.clone(), pw()).unwrap();
    commands::build(pw(), Some(t4.clone()), None).unwrap();
    online_sign(&online);
    assert!(matches!(app.fetcher.refresh(), Outcome::Updated(4)));
    commands::build(pw(), Some(t3), None).unwrap();
    online_sign(&online);
    assert_eq!(refused(app.fetcher.refresh()), "REF-003");

    // root の片方（オフラインの鍵）の事故：残る root の鍵は主のトークン t4。新しいオフラインの鍵だけでは書かない
    let offline2 = key("offline2");
    set_keys(&offline2, &online);
    assert_eq!(
        commands::tuf_rotate(tokens.clone(), pw(), None, false)
            .unwrap_err()
            .number_text(),
        "REF-015"
    );
    assert!(!ws.tuf_dir().join("4.root.json").exists());
    let cosign_t4 = Some(Cosign {
        soft_key: Some(t4.clone()),
        secret: pw(),
    });
    assert_eq!(
        commands::tuf_rotate(tokens.clone(), pw(), cosign_t4.clone(), false).unwrap(),
        4
    );
    commands::tuf_targets(tokens.clone(), pw()).unwrap();
    release("1.0.1");
    commands::build(pw(), Some(t4.clone()), None).unwrap();
    online_sign(&online);
    assert!(matches!(app.fetcher.refresh(), Outcome::Updated(6)));
    // アプリは root 4（targets の鍵は新しいオフラインの鍵）を起点に持つので、古いオフラインの鍵の targets は通らない
    assert!(app.data.join("tuf/4.root.json").exists());

    // snapshot・timestamp の鍵の事故：漏れた鍵で版を先に進められた端末（記録の版が 999）は、鍵を替えるまで取れず、
    // root の新しい版で鍵を替えると記録を捨てて取れる（TUF の仕様 5.3.11）
    let mut seen = serde_json::to_value(app.store.tuf_seen().unwrap()).unwrap();
    seen["schema"] = json!("nrsd.tuf_seen/1");
    seen["timestamp_version"] = json!(999);
    seen["snapshot_version"] = json!(999);
    std::fs::write(
        app.data.join("reference/tuf-seen.json"),
        serde_json::to_vec(&seen).unwrap(),
    )
    .unwrap();
    commands::build(pw(), Some(t4.clone()), None).unwrap();
    online_sign(&online);
    assert_eq!(refused(app.fetcher.refresh()), "REF-003");
    let online2 = key("online2");
    set_keys(&offline2, &online2);
    assert_eq!(
        commands::tuf_rotate(tokens.clone(), pw(), None, false).unwrap(),
        5
    );
    online_sign(&online2);
    assert!(matches!(app.fetcher.refresh(), Outcome::Updated(7)));

    // root の両方（オフラインの鍵 offline2 と主のトークン t4）を失った：新しい連なり。前の root の鍵（t4）で
    // 署名できるなら断る
    let offline3 = key("offline3");
    let (t6, t6_pem) = token("t6");
    let (_t7, t7_pem) = token("t7");
    let tokens3 = vec![t6_pem, t7_pem];
    set_keys(&offline3, &online2);
    assert_eq!(
        commands::tuf_rotate(tokens3.clone(), pw(), cosign_t4, true)
            .unwrap_err()
            .number_text(),
        "REF-015"
    );
    assert_eq!(
        commands::tuf_rotate(tokens3.clone(), pw(), None, true).unwrap(),
        6
    );
    commands::tuf_targets(tokens3, pw()).unwrap();
    release("2.0.0");
    commands::build(pw(), Some(t6), None).unwrap();
    online_sign(&online2);
    // 入れ替えの前のアプリは新しい連なりを確かめられず、更新も取れない（既存の利用者は README から入れ直す）
    assert_eq!(
        app.fetcher
            .verify_update_manifest(&manifest("2.0.0"), "linux-x86_64")
            .unwrap_err()
            .number_text(),
        "REF-003"
    );
    // 入れ直した版：同じ手元の置き場に、`site/` を同梱にし、埋め込みは前の連なりの版1（bundle_assets.py の形）
    let reinstalled = core_ref::testing::test_client(
        app.data.clone(),
        Some(&ws.site()),
        std::slice::from_ref(&site),
        &embedded,
        true,
    );
    reinstalled
        .fetcher
        .verify_update_manifest(&manifest("2.0.0"), "linux-x86_64")
        .unwrap();
    std::env::remove_var("NRSD_OPERATOR_HOME");
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&home);
    let _ = std::fs::remove_dir_all(&kit.keys);
}

/// T-O-02（試験の設計書 03。手順書 02）：CI の成果物を照らし、更新の電子署名・委任 release・更新の案内を出し、USB で
/// 公開する PC へ運び、USB の中を公開ページとして出すと、アプリ（core-ref の `Fetcher`）が新しい版の案内を受ける
/// （P-12 の段1設計 決め34）。README の和（`readme_dist.py --verify-sums`）は道具の試験が見る。
#[test]
fn t_o_02_release_through_the_commands() {
    use crate::commands::{self, ArtifactRef};
    use core_ref::Outcome;
    let root = tempdir();
    let ws = fixture_clone(&root, "b");
    let (_g, _home) = commands_on(&root);
    let kit = OpsKit::new(&root, &ws);
    let pw = || String::new();
    let (offline, online, update) = (kit.key("offline"), kit.key("online"), kit.key("update"));
    let (t1, t1_pem) = kit.token("t1");
    let (_t2, t2_pem) = kit.token("t2");
    kit.set_keys(&offline, &online, Some(&update));
    commands::tuf_init(vec![t1_pem.clone(), t2_pem.clone()], pw()).unwrap();
    commands::build(pw(), Some(t1.clone()), None).unwrap();
    commands::tuf_targets(vec![t1_pem, t2_pem], pw()).unwrap();
    let embedded = std::fs::read(ws.tuf_dir().join("1.root.json")).unwrap();
    // 段4：CI の成果物を SHA256SUMS で照らす。1バイト違えば UPD-008
    let version = "2026.10.1";
    let dist = tempdir();
    let file = format!("app_{version}.AppImage");
    let art = dist.join(&file);
    std::fs::write(&art, b"release").unwrap();
    let sums = dist.join("SHA256SUMS");
    std::fs::write(
        &sums,
        format!(
            "{}  {file}\n",
            core_common::hash::hex(&core_common::hash::sha256(b"release"))
        ),
    )
    .unwrap();
    assert_eq!(
        commands::verify_hashes(dist.clone(), sums.clone()).unwrap(),
        vec![file.clone()]
    );
    std::fs::write(&art, b"releasf").unwrap();
    assert_eq!(
        commands::verify_hashes(dist.clone(), sums.clone())
            .unwrap_err()
            .number_text(),
        "UPD-008"
    );
    std::fs::write(&art, b"release").unwrap();
    // 段5・6・12：更新の電子署名、委任 release、更新の案内。snapshot・timestamp は online の鍵
    commands::sign_update(pw(), art.clone(), version.into()).unwrap();
    commands::tuf_release(pw(), vec![art.clone()], version.into(), None).unwrap();
    commands::update_json(
        version.into(),
        "n".into(),
        "https://example.org/download/".into(),
        "https://mirror.example/download/".into(),
        vec![ArtifactRef {
            platform: "linux-x86_64".into(),
            file: file.clone(),
        }],
        dist.clone(),
    )
    .unwrap();
    kit.online_sign(&online);
    // USB で公開する PC へ運ぶ（S-14）。運ぶ途中で1バイト変われば UPD-007
    let usb = tempdir();
    commands::usb_export(ws.site(), usb.clone()).unwrap();
    assert!(!commands::usb_verify(usb.clone()).unwrap().is_empty());
    let v = semver::Version::parse(version).unwrap();
    let guide_path = usb
        .join("release")
        .join(core_ref::update::manifest_path(&v));
    let guide = std::fs::read(&guide_path).unwrap();
    let mut bent = guide.clone();
    bent.push(b'\n');
    std::fs::write(&guide_path, &bent).unwrap();
    assert_eq!(
        commands::usb_verify(usb.clone()).unwrap_err().number_text(),
        "UPD-007"
    );
    std::fs::write(&guide_path, &guide).unwrap();
    commands::usb_verify(usb.clone()).unwrap();
    // 公開する PC：USB の中を公開ページとして出すと、アプリが参照情報を取り、更新の案内の版を受ける
    let site = core_ref::testing::serve(usb.join("release"));
    let app = core_ref::testing::test_client(
        tempdir(),
        None,
        std::slice::from_ref(&site),
        &embedded,
        true,
    );
    assert!(matches!(app.fetcher.refresh(), Outcome::Updated(_)));
    assert_eq!(
        app.fetcher
            .verify_update_manifest(&guide, "linux-x86_64")
            .map(|v| v.version.to_string())
            .map_err(|e| e.number_text()),
        Ok(version.to_string())
    );
    let _ = std::fs::remove_dir_all(&kit.keys);
}

/// T-O-03（試験の設計書 03。手順書 06）：第9章 6.5 の4段を運営者ツールの命令で1度ずつ通し、アプリ（core-ref の
/// `Fetcher`）が誤りのある版の案内を断り、お知らせ・直した版・最低限の版を受ける事を見る（P-12 の段1設計 決め33）。
#[test]
fn t_o_03_bad_release_through_the_commands() {
    use crate::commands::{self, ArtifactRef};
    use core_ref::Outcome;
    let root = tempdir();
    let ws = fixture_clone(&root, "b");
    let (_g, home) = commands_on(&root);
    let kit = OpsKit::new(&root, &ws);
    let pw = || String::new();
    let (offline, online, update) = (kit.key("offline"), kit.key("online"), kit.key("update"));
    let (t1, t1_pem) = kit.token("t1");
    let (_t2, t2_pem) = kit.token("t2");
    kit.set_keys(&offline, &online, Some(&update));
    let dist = tempdir();
    // 版の配布物を出す（手順書 02 の段5・6・12）：更新の電子署名、委任 release、更新の案内（GitHub 用とミラー用）、
    // snapshot・timestamp。戻りは公開ページに置いた GitHub 用の案内のバイト
    let publish = |version: &str, bytes: &[u8], minimum: Option<&str>| -> Vec<u8> {
        let file = format!("app_{version}.AppImage");
        let p = dist.join(&file);
        std::fs::write(&p, bytes).unwrap();
        commands::sign_update(pw(), p.clone(), version.into()).unwrap();
        commands::tuf_release(pw(), vec![p], version.into(), minimum.map(str::to_string)).unwrap();
        commands::update_json(
            version.into(),
            "n".into(),
            "https://example.org/download/".into(),
            "https://mirror.example/download/".into(),
            vec![ArtifactRef {
                platform: "linux-x86_64".into(),
                file,
            }],
            dist.clone(),
        )
        .unwrap();
        kit.online_sign(&online);
        let v = semver::Version::parse(version).unwrap();
        std::fs::read(ws.site().join(core_ref::update::manifest_path(&v))).unwrap()
    };
    commands::tuf_init(vec![t1_pem.clone(), t2_pem.clone()], pw()).unwrap();
    commands::build(pw(), Some(t1.clone()), None).unwrap();
    commands::tuf_targets(vec![t1_pem, t2_pem], pw()).unwrap();
    publish("2026.10.1", b"good", None);
    let embedded = std::fs::read(ws.tuf_dir().join("1.root.json")).unwrap();
    let site = core_ref::testing::serve(ws.site());
    let app = core_ref::testing::test_client(
        tempdir(),
        None,
        std::slice::from_ref(&site),
        &embedded,
        true,
    );
    let check = |guide: &[u8]| {
        app.fetcher
            .verify_update_manifest(guide, "linux-x86_64")
            .map(|v| v.version.to_string())
            .map_err(|e| e.number_text())
    };
    assert!(matches!(app.fetcher.refresh(), Outcome::Updated(1)));
    // 誤りのある版を出した
    let bad = publish("2026.10.2", b"bad", None);
    assert_eq!(check(&bad), Ok("2026.10.2".to_string()));
    // 段1：1つ前の版で委任 release と案内を出し直す。誤りのある版の案内が残っていてもアプリは取らない
    let previous = publish("2026.10.1", b"good", None);
    assert_eq!(check(&bad), Err("REF-008".to_string()));
    assert_eq!(check(&previous), Ok("2026.10.1".to_string()));
    // 段2：お知らせの行を足して包みを出す
    commands::add_table_row(
        "notices.yaml".into(),
        "id: n-incident\ndate: '2026-12-17'\nkind: correction\ntitle:\n  ja: 誤りのある版\n  zh: 有错误的版本\n  en: Faulty version\n\
         body:\n  ja: 2026.10.2 を使わないでください。\n  zh: 请勿使用 2026.10.2。\n  en: Do not use 2026.10.2.\nexpires: null\n"
            .into(),
    )
    .unwrap();
    commands::build(pw(), Some(t1.clone()), None).unwrap();
    kit.online_sign(&online);
    assert!(matches!(app.fetcher.refresh(), Outcome::Updated(2)));
    assert!(app
        .store
        .current()
        .unwrap()
        .notices()
        .iter()
        .any(|n| n.id == "n-incident"));
    // 段3：直した版（誤りのある版より大きい番号）
    let fixed = publish("2026.10.3", b"fixed", None);
    assert_eq!(check(&fixed), Ok("2026.10.3".to_string()));
    // 段4：参照情報と委任 release の最低限の版を直した版に上げる
    commands::edit_table(
        "minimum-version.yaml".into(),
        String::new(),
        "app".into(),
        None,
        "2026.10.3".into(),
    )
    .unwrap();
    commands::build(pw(), Some(t1), None).unwrap();
    let fixed = publish("2026.10.3", b"fixed", Some("2026.10.3"));
    assert!(matches!(app.fetcher.refresh(), Outcome::Updated(3)));
    assert_eq!(
        app.store.current().unwrap().minimum_version().unwrap().app,
        "2026.10.3"
    );
    assert_eq!(check(&fixed), Ok("2026.10.3".to_string()));
    assert_eq!(
        app.fetcher.release_minimum_version().map(|v| v.to_string()),
        Some("2026.10.3".to_string())
    );
    std::env::remove_var("NRSD_OPERATOR_HOME");
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&home);
    let _ = std::fs::remove_dir_all(&kit.keys);
}

/// T-O-01（試験の設計書 03。手順書 07 の段6）：原稿 → 包み → 署名 → 公開（commit）→ アプリの `refresh` を運営者
/// ツールの命令で通す（P-12 の段1設計 決め33）。トークンの署名と attestation は実機（手順書 10）。
#[test]
fn t_o_01_reference_publish_through_the_commands() {
    use crate::commands;
    use core_ref::Outcome;
    let root = tempdir();
    let ws = fixture_clone(&root, "p");
    for args in [
        &["init", "-q"][..],
        &["config", "user.email", "t@example.com"],
        &["config", "user.name", "t"],
        &["config", "commit.gpgsign", "false"],
    ] {
        let o = std::process::Command::new("git")
            .args(args)
            .current_dir(&root)
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    }
    let (_g, home) = commands_on(&root);
    let kit = OpsKit::new(&root, &ws);
    let pw = || String::new();
    let (offline, online) = (kit.key("offline"), kit.key("online"));
    let (t1, t1_pem) = kit.token("t1");
    let (_t2, t2_pem) = kit.token("t2");
    kit.set_keys(&offline, &online, None);
    assert!(commands::validate().unwrap().is_empty());
    commands::tuf_init(vec![t1_pem.clone(), t2_pem.clone()], pw()).unwrap();
    commands::build(pw(), Some(t1), None).unwrap();
    commands::tuf_targets(vec![t1_pem, t2_pem], pw()).unwrap();
    let dist = tempdir().join("app.AppImage");
    std::fs::write(&dist, b"app").unwrap();
    commands::tuf_release(pw(), vec![dist], "1.0.0".into(), None).unwrap();
    kit.online_sign(&online);
    let hash = commands::commit("reference v1".into(), false, false, false).unwrap();
    assert_eq!(hash.len(), 40);
    let embedded = std::fs::read(ws.tuf_dir().join("1.root.json")).unwrap();
    let app = core_ref::testing::test_client(
        tempdir(),
        None,
        &[core_ref::testing::serve(ws.site())],
        &embedded,
        true,
    );
    assert!(matches!(app.fetcher.refresh(), Outcome::Updated(1)));
    std::env::remove_var("NRSD_OPERATOR_HOME");
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&home);
    let _ = std::fs::remove_dir_all(&kit.keys);
}

/// 決め30：委任 `release` は2つの流れの最新の版を持つ（第9章 5.1）。プレビュー版を署名しても正式版の target は残り、
/// 正式版を署名すると、その版より低いプレビュー版の target が消える。取り下げ（同じ流れの1つ前の版）も同じ規則で働く。
#[test]
fn sign_release_keeps_the_other_channel() {
    let ws = fixture_clone(&tempdir(), "x");
    let schema = Schema::new();
    let offline = soft(1);
    let token = soft(2);
    let online = soft(3);
    let keys = RoleKeySet::standard(
        offline.public_key(),
        vec![token.public_key()],
        online.public_key(),
    );
    let repo = TufRepo::new(ws.tuf_dir());
    let root = repo
        .init_root(&keys, std::slice::from_ref(&offline), 365)
        .unwrap();
    BundleBuilder::build(&ws, &schema, token, "2026-10-04T00:00:00Z", Vec::new()).unwrap();
    repo.sign_targets(&keys, std::slice::from_ref(&offline), 180)
        .unwrap();
    let dist = tempdir();
    let target = |version: &str| {
        let name = format!("c2pa4cosplayer_{version}_amd64.AppImage");
        std::fs::write(dist.join(&name), name.as_bytes()).unwrap();
        ReleaseTarget::from_file(&dist.join(&name), version, None).unwrap()
    };
    let all = [
        target("2026.12.1"),
        target("2026.12.2-preview.1"),
        target("2026.12.2-preview.2"),
        target("2026.12.2"),
        target("2026.12.3-preview.1"),
    ];
    let [a, p1, p2, b, p3] = &all;
    // 署名して公開の形に通し、検証器が引ける target の版を並べる
    let sign = |t: &ReleaseTarget| -> Vec<String> {
        repo.sign_release(std::slice::from_ref(&offline), 180, std::slice::from_ref(t))
            .unwrap();
        repo.sign_online(std::slice::from_ref(&online), Expiry::default())
            .unwrap();
        let loaded = Tough.verify(&root, &repo.tuf_set(), true).unwrap();
        let mut v: Vec<String> = all
            .iter()
            .filter(|x| loaded.target(&format!("dist/{}", x.name)).is_some())
            .map(|x| x.version.clone())
            .collect();
        v.sort();
        v
    };
    assert_eq!(sign(a), ["2026.12.1"]);
    assert_eq!(
        sign(p1),
        ["2026.12.1", "2026.12.2-preview.1"],
        "プレビュー版の署名で正式版の target が消えた"
    );
    assert_eq!(sign(p2), ["2026.12.1", "2026.12.2-preview.2"]);
    assert_eq!(sign(b), ["2026.12.2"], "正式版より低いプレビュー版が残った");
    assert_eq!(sign(p3), ["2026.12.2", "2026.12.3-preview.1"]);
    // 取り下げ（第9章 6.5 の段1）：正式版を1つ前の版で署名し直す。それより高いプレビュー版は残る
    assert_eq!(sign(a), ["2026.12.1", "2026.12.3-preview.1"]);
}

// ---- 通しの18番目（段2設計 2026-12-10 の項11）

/// 決め22・OB7：原稿の外を指すパス（`..`・絶対）は REF-013 で断り、原稿の外に何も書かない。
#[test]
fn src_file_refuses_escape() {
    let root = tempdir();
    let ws = fixture_clone(&root, "a");
    // 原稿（reference/src）の外に既にあるファイル：`texts/` で始まり `.md` で終わる名は種類の分けを通る
    std::fs::write(root.join("victim.md"), "元\n").unwrap();
    yaml(&root, "victim.yaml", json!({"rows":[{"id":"x","f":0}]}));
    for bad in [
        "texts/../../../victim.md",
        "../../victim.md",
        "/tmp/x.md",
        "",
        "./texts/a.ja.md",
    ] {
        assert_eq!(
            Editor::edit_text(&ws, bad, "本文")
                .unwrap_err()
                .number_text(),
            "REF-013",
            "{bad}"
        );
    }
    assert_eq!(
        std::fs::read_to_string(root.join("victim.md")).unwrap(),
        "元\n",
        "原稿の外に書いた"
    );
    assert_eq!(
        Editor::edit_table(&ws, "../../victim.yaml", "x", "f", None, "1")
            .unwrap_err()
            .number_text(),
        "REF-013"
    );
    assert!(
        std::fs::read_to_string(root.join("victim.yaml"))
            .unwrap()
            .contains("f: 0"),
        "原稿の外の表を直した"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// 決め21・OB5：既にある秘密鍵のファイルは上書きの指定が無ければ STO-011 で断り、元の鍵は残る（tauri-cli の `save_keypair` と同じ）。
#[test]
fn keyfile_save_refuses_existing_without_force() {
    let dir = tempdir();
    let p = dir.join("update.key");
    let k1 = KeyFile::generate().unwrap();
    k1.save(&p, "pw", "first", false).unwrap();
    let k2 = KeyFile::generate().unwrap();
    assert_eq!(
        k2.save(&p, "pw", "second", false)
            .unwrap_err()
            .number_text(),
        "STO-011"
    );
    assert_eq!(
        KeyFile::load(&p, "pw").unwrap().key_id,
        k1.key_id,
        "元の鍵が消えた"
    );
    let left: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.contains("tmp"))
        .collect();
    assert!(left.is_empty(), "一時の名前が残った: {left:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 決め21：上書きの指定がある時だけ置き換え、`.pub` も新しい鍵になる。
#[test]
fn keyfile_force_replaces() {
    let dir = tempdir();
    let p = dir.join("update.key");
    KeyFile::generate()
        .unwrap()
        .save(&p, "pw", "first", false)
        .unwrap();
    let k2 = KeyFile::generate().unwrap();
    k2.save(&p, "pw", "second", true).unwrap();
    assert_eq!(KeyFile::load(&p, "pw").unwrap().key_id, k2.key_id);
    assert_eq!(
        std::fs::read_to_string(dir.join("update.key.pub")).unwrap(),
        k2.public().to_tauri_string()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// 決め20・OB6：`.app.tar.gz` の途中の失敗（中身のフォルダーが無い）で書き先に半端な物を残さない。
#[test]
fn app_tar_failure_leaves_no_partial() {
    let dir = tempdir();
    let out = dir.join("X.app.tar.gz");
    assert_eq!(
        ReleaseSigner::make_app_tar_gz(&dir.join("X.app"), &out)
            .unwrap_err()
            .number_text(),
        "UPD-008"
    );
    assert!(!out.exists(), "半端な .app.tar.gz が残った");
    let left: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    assert!(left.is_empty(), "一時の名前が残った: {left:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `commands` を手元の写しに向ける（`NRSD_OPERATOR_HOME` の下の設定に clone を置く）。戻りの guard の間だけ有効。
fn commands_on(root: &Path) -> (std::sync::MutexGuard<'static, ()>, PathBuf) {
    let g = operator_home();
    let home = tempdir();
    std::env::set_var("NRSD_OPERATOR_HOME", &home);
    crate::commands::set_config(OperatorConfig {
        clone: Some(root.to_path_buf()),
        ..OperatorConfig::default()
    })
    .unwrap();
    (g, home)
}

/// 決め24：画面が原稿を読む命令（一覧・表の値・前書きと本文）。原稿の外の名は REF-013。
#[test]
fn commands_read_sources_table_and_text() {
    use crate::commands::{self, SourceKind};
    let root = tempdir();
    fixture_clone(&root, "a");
    let (_g, home) = commands_on(&root);
    let files = commands::source_files().unwrap();
    let kind_of = |p: &str| files.iter().find(|f| f.path == p).map(|f| f.kind);
    assert_eq!(kind_of("platforms.yaml"), Some(SourceKind::Table));
    assert_eq!(kind_of("texts/common.ja.md"), Some(SourceKind::Markdown));
    assert_eq!(kind_of("clearurls.json"), Some(SourceKind::Verbatim));
    let t = commands::read_table("platforms.yaml".into()).unwrap();
    assert_eq!(t.value["rows"][0]["id"], "x");
    assert!(
        t.value.get("schema").is_none(),
        "読む時に schema を補わない"
    );
    let d = commands::read_text("texts/common.ja.md".into()).unwrap();
    assert!(d.front.starts_with("---\n") && d.front.contains("version: 1"));
    assert!(d.body.contains("{handle}"));
    assert_eq!(
        commands::read_text("texts/../../../victim.md".into())
            .unwrap_err()
            .number_text(),
        "REF-013"
    );
    assert_eq!(
        commands::read_table("texts/common.ja.md".into())
            .unwrap_err()
            .number_text(),
        "REF-013"
    );
    std::env::remove_var("NRSD_OPERATOR_HOME");
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&home);
}

/// 決め22：画面と CLI の書く命令も原稿のパスの確かめを通る。正しい名なら書けて、読み直すと変わっている。
#[test]
fn commands_edit_through_src_file() {
    use crate::commands;
    let root = tempdir();
    fixture_clone(&root, "a");
    std::fs::write(root.join("victim.md"), "元\n").unwrap();
    let (_g, home) = commands_on(&root);
    assert_eq!(
        commands::edit_text("texts/../../../victim.md".into(), "x".into())
            .unwrap_err()
            .number_text(),
        "REF-013"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("victim.md")).unwrap(),
        "元\n"
    );
    commands::edit_table(
        "platforms.yaml".into(),
        "x".into(),
        "profile_limit".into(),
        None,
        "200".into(),
    )
    .unwrap();
    assert_eq!(
        commands::read_table("platforms.yaml".into()).unwrap().value["rows"][0]["profile_limit"],
        200
    );
    commands::edit_text("texts/common.ja.md".into(), "新しい本文\n".into()).unwrap();
    let d = commands::read_text("texts/common.ja.md".into()).unwrap();
    assert_eq!(d.body, "新しい本文\n");
    assert!(d.front.contains("version: 1"), "前書きが残る");
    // 決め28：前書きを項目の欄で直す（版を上げ、専門家の確認を書く）。本文は残り、読みは並びのとおり
    let s = |k: &str, v: &str| (k.to_string(), v.to_string());
    let fields = vec![
        s("version", "2"),
        s("reviewed_by", "専門家 A"),
        s("reviewed_at", "2026-12-13"),
    ];
    commands::edit_front("texts/common.ja.md".into(), fields.clone()).unwrap();
    let d = commands::read_text("texts/common.ja.md".into()).unwrap();
    assert_eq!(d.fields, fields);
    assert_eq!(d.body, "新しい本文\n");
    let bad = |f: Vec<(String, String)>| {
        commands::edit_front("texts/common.ja.md".into(), f)
            .unwrap_err()
            .number_text()
    };
    assert_eq!(bad(vec![]), "REF-013");
    assert_eq!(bad(vec![s("Version", "2")]), "REF-013");
    assert_eq!(bad(vec![s("version", "2\nx: y")]), "REF-013");
    assert_eq!(bad(vec![s("version", "2"), s("version", "3")]), "REF-013");
    std::env::remove_var("NRSD_OPERATOR_HOME");
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&home);
}

/// 決め29：プレビュー版の版はプレビュー版の道に書き、公式の案内に触れない（ミラー用は mirror/preview/ の下）。
#[test]
fn update_json_writes_a_preview_guide_beside_the_official_one() {
    use crate::commands::{self, ArtifactRef};
    let root = tempdir();
    fixture_clone(&root, "a");
    let (_g, _home) = commands_on(&root);
    let dist = tempdir();
    std::fs::write(dist.join("a.AppImage"), b"aaa").unwrap();
    std::fs::write(dist.join("a.AppImage.sig"), "c2ln\n").unwrap();
    let arts = vec![ArtifactRef {
        platform: "linux-x86_64".into(),
        file: "a.AppImage".into(),
    }];
    let d = PathBuf::from(
        commands::update_json(
            "2026.12.1-preview.1".into(),
            "要点".into(),
            "https://github.com/nrsd/c2pa4cosplayer/releases/download/v2026.12.1-preview.1/".into(),
            "https://mirror.example/dist/2026.12.1-preview.1/".into(),
            arts,
            dist.clone(),
        )
        .unwrap(),
    );
    assert!(d.ends_with("update/preview"), "{}", d.display());
    let v: serde_json::Value =
        serde_json::from_slice(&std::fs::read(d.join("latest.json")).unwrap()).unwrap();
    assert_eq!(v["version"], "2026.12.1-preview.1");
    let update = d.parent().unwrap();
    assert!(update.join("mirror/preview/latest.json").is_file());
    assert!(
        !update.join("latest.json").exists(),
        "公式の案内にプレビュー版を書かない"
    );
    std::env::remove_var("NRSD_OPERATOR_HOME");
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&dist);
}

/// 決め31：末尾に `/` の無い基（手順書 02 の段11 の README の道具に渡す形）でも、案内の URL に版の区切りが残る
/// （URL の join は `/` で終わらない基の最後の区切りを捨てる）。
#[test]
fn update_json_keeps_the_version_dir_without_a_trailing_slash() {
    use crate::commands::{self, ArtifactRef};
    let root = tempdir();
    fixture_clone(&root, "a");
    let (_g, _home) = commands_on(&root);
    let dist = tempdir();
    std::fs::write(dist.join("a.AppImage"), b"aaa").unwrap();
    std::fs::write(dist.join("a.AppImage.sig"), "c2ln\n").unwrap();
    let d = PathBuf::from(
        commands::update_json(
            "2026.12.1".into(),
            "要点".into(),
            "https://github.com/nrsd/c2pa4cosplayer/releases/download/v2026.12.1".into(),
            "https://mirror.example/release/2026.12.1".into(),
            vec![ArtifactRef {
                platform: "linux-x86_64".into(),
                file: "a.AppImage".into(),
            }],
            dist.clone(),
        )
        .unwrap(),
    );
    let url = |p: PathBuf| -> String {
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
        v["platforms"]["linux-x86_64"]["url"]
            .as_str()
            .unwrap()
            .to_string()
    };
    assert_eq!(
        url(d.join("latest.json")),
        "https://github.com/nrsd/c2pa4cosplayer/releases/download/v2026.12.1/a.AppImage"
    );
    assert_eq!(
        url(d.join("mirror").join("latest.json")),
        "https://mirror.example/release/2026.12.1/a.AppImage"
    );
    std::env::remove_var("NRSD_OPERATOR_HOME");
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&dist);
}

/// 決め20・23：更新の案内の対は記録の書き口で書き、形の合わない案内（版が SemVer でない）は REF-008 で何も書き換えない。
#[test]
fn update_json_is_written_as_record() {
    use crate::commands::{self, ArtifactRef};
    let root = tempdir();
    fixture_clone(&root, "a");
    let (_g, home) = commands_on(&root);
    let dist = tempdir();
    std::fs::write(dist.join("a.AppImage"), b"aaa").unwrap();
    std::fs::write(dist.join("a.AppImage.sig"), "c2ln\n").unwrap();
    let arts = || {
        vec![ArtifactRef {
            platform: "linux-x86_64".into(),
            file: "a.AppImage".into(),
        }]
    };
    let gh = "https://github.com/nrsd/c2pa4cosplayer/releases/download/v2026.12.1/";
    let mirror = "https://mirror.example/dist/2026.12.1/";
    let d = commands::update_json(
        "2026.12.1".into(),
        "要点".into(),
        gh.into(),
        mirror.into(),
        arts(),
        dist.clone(),
    )
    .unwrap();
    let latest = PathBuf::from(&d).join("latest.json");
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&latest).unwrap()).unwrap();
    assert_eq!(v["version"], "2026.12.1");
    assert_eq!(v["platforms"]["linux-x86_64"]["signature"], "c2ln");
    assert!(v["platforms"]["linux-x86_64"]["url"]
        .as_str()
        .unwrap()
        .starts_with(gh));
    // ミラー用は mirror/ の下（写しの道具 `update site/update/mirror` がミラーの update/ へ写す。決め29）
    assert!(!PathBuf::from(&d).join("latest.mirror.json").exists());
    let m: serde_json::Value = serde_json::from_slice(
        &std::fs::read(PathBuf::from(&d).join("mirror").join("latest.json")).unwrap(),
    )
    .unwrap();
    assert!(m["platforms"]["linux-x86_64"]["url"]
        .as_str()
        .unwrap()
        .starts_with(mirror));
    let before = std::fs::read(&latest).unwrap();
    assert_eq!(
        commands::update_json(
            "not-semver".into(),
            "x".into(),
            gh.into(),
            mirror.into(),
            arts(),
            dist.clone()
        )
        .unwrap_err()
        .number_text(),
        "REF-008"
    );
    assert_eq!(
        std::fs::read(&latest).unwrap(),
        before,
        "失敗した案内で書き換えた"
    );
    std::env::remove_var("NRSD_OPERATOR_HOME");
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&dist);
    let _ = std::fs::remove_dir_all(&home);
}

/// 決め20：設定は置き換えで書き、一時の名前を残さない。
#[test]
fn config_save_replaces() {
    let _g = operator_home();
    let home = tempdir();
    std::env::set_var("NRSD_OPERATOR_HOME", &home);
    for p in ["/a", "/b"] {
        crate::commands::set_config(OperatorConfig {
            clone: Some(PathBuf::from(p)),
            ..OperatorConfig::default()
        })
        .unwrap();
    }
    assert_eq!(
        crate::commands::get_config().clone,
        Some(PathBuf::from("/b"))
    );
    let names: Vec<String> = std::fs::read_dir(&home)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(names, vec!["operator.json".to_string()]);
    std::env::remove_var("NRSD_OPERATOR_HOME");
    let _ = std::fs::remove_dir_all(&home);
}
