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

fn tempdir() -> PathBuf {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let d = std::env::temp_dir().join(format!(
        "c2pa4cosplayer-operator-{}-{t}",
        std::process::id()
    ));
    std::fs::create_dir_all(&d).unwrap();
    d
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
    std::fs::write(src.join("vex.json"), serde_json::to_vec_pretty(&json!({"document":{"category":"csaf_vex","csaf_version":"2.0","title":"c2pa4cosplayer VEX","publisher":{"category":"vendor","name":"NRSD","namespace":"https://c2pa4cosplayer.nrsd.jp"},"tracking":{"id":"NRSD-VEX-2026-0001","status":"final","version":"1","current_release_date":"2026-10-03T00:00:00Z","initial_release_date":"2026-10-03T00:00:00Z"}},"vulnerabilities":[]})).unwrap()).unwrap();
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
    assert_eq!(r3.out.index.corrections[0].fixed, 2, "訂正した版は印を付ける版");
    assert!(ws.tuf_dir().join("3.reference.json").exists());
    let idx: serde_json::Value =
        serde_json::from_slice(&std::fs::read(ws.reference_dir().join("2/index.json")).unwrap())
            .unwrap();
    assert_eq!(idx["corrections"][0]["file"], "platforms.json");
    // 決め10：次の版へ訂正の行を受け継ぐ（版を飛ばして更新したアプリにも届く。第8章 3.4）
    let r4 = BundleBuilder::build(&ws, &schema, soft(1), "2026-10-07T00:00:00Z", Vec::new()).unwrap();
    assert_eq!(r4.out.version, 3);
    assert_eq!(r4.out.index.corrections.len(), 1, "build_carries_corrections_forward");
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
    for (file, since) in [("platforms.json", 2), ("platforms.json", 0), ("no-such.json", 1)] {
        let e = BundleBuilder::mark_errata(&ws, soft(1), "2026-10-06T00:00:00Z", vec![item(file, since)])
            .unwrap_err();
        assert_eq!(
            (e.category, e.number),
            (core_common::error::Category::REF, 17),
            "{file} {since}"
        );
    }
    BundleBuilder::mark_errata(&ws, soft(1), "2026-10-06T00:00:00Z", vec![item("platforms.json", 1)])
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
    k.save(&p, "pass word", "nrsd test key").unwrap();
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
    let loaded = Tough.verify(&r.trusted_root, &repo.tuf_set(), true).unwrap();
    assert!(loaded.target("reference/1/index.json").is_some());
    let store = core_ref::store::Store::open(&tempdir(), Some(&out), Arc::new(Schema::new()));
    assert_eq!(store.bundled_version(), 1);
    // テンプレートが包みにある（第4章 8.4 の既定。L4 の流れ2が要る）
    assert!(out.join("reference").join("1").join("templates").is_dir());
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
    let keys = RoleKeySet::standard(offline.public_key(), vec![token.public_key()], online.public_key());
    let repo = TufRepo::new(ws.tuf_dir());
    let root = repo.init_root(&keys, std::slice::from_ref(&offline), 365).unwrap();
    BundleBuilder::build(&ws, &schema, token, "2026-10-04T00:00:00Z", Vec::new()).unwrap();
    repo.sign_targets(&keys, std::slice::from_ref(&offline), 180).unwrap();
    let dist = tempdir();
    std::fs::write(dist.join("good.AppImage"), b"good").unwrap();
    std::fs::write(dist.join("bad.AppImage"), b"bad").unwrap();
    let good = ReleaseTarget::from_file(&dist.join("good.AppImage"), "2026.10.1", None).unwrap();
    let bad = ReleaseTarget::from_file(&dist.join("bad.AppImage"), "2026.10.2", None).unwrap();
    // 版1：良い物と、後で誤りと分かる物
    assert_eq!(repo.sign_release(std::slice::from_ref(&offline), 180, &[good.clone(), bad]).unwrap(), 1);
    repo.sign_online(std::slice::from_ref(&online), Expiry::default()).unwrap();
    let loaded = Tough.verify(&root, &repo.tuf_set(), true).unwrap();
    assert!(loaded.target("dist/bad.AppImage").is_some());
    // 誤りが分かった：誤りの配布物を除いて版＋1
    assert_eq!(repo.sign_release(std::slice::from_ref(&offline), 180, std::slice::from_ref(&good)).unwrap(), 2);
    repo.sign_online(std::slice::from_ref(&online), Expiry::default()).unwrap();
    let loaded = Tough.verify(&root, &repo.tuf_set(), true).unwrap();
    assert!(loaded.target("dist/bad.AppImage").is_none(), "誤りの配布物のハッシュが残っている");
    assert!(loaded.target("dist/good.AppImage").is_some());
    // 案内は1つ前の版（良い物だけ）で作り直せる
    let j = ReleaseSigner::make_update_json(&schema, "2026.10.1", "rollback", "2026-10-05T00:00:00Z", &[]).unwrap();
    assert_eq!(j["version"], "2026.10.1");
}
