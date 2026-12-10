// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 手順9：P-7 参照情報の試験（段1設計 18）。原稿 `reference/src/` を運営者ツールで確かめて包みにし、読む側（core-ref・core-rights・core-guidance・core-common）で使えることを見る。NRSD が置くまで赤：【未記入】の印、専門家の確認。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use app_operator::builder::BundleBuilder;
use app_operator::editor::Editor;
use app_operator::signer::SoftSigner;
use app_operator::workspace::Workspace;
use core_common::ids::{NoticeCode, WorkId};
use core_common::url::{platforms::detect, PathKind, UrlKind, UrlNormalizer};
use core_guidance::drafter::{canonical, placeholders, Drafter};
use core_ref::RefBundle;
use core_rights::enclosure::{EnclosureBuilder, Holder};
use core_rights::rights_text::{NoticeLevel, RightsText};
use core_rights::{texts, PermittedScope};
use core_store::schema::Schema;

use crate::{read, repo_root, tracked_files};

const SRC: &str = "reference/src";

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let dst = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &dst);
        } else {
            std::fs::copy(e.path(), dst).unwrap();
        }
    }
}

/// 原稿を一時の写しに置いて開く（`site/` を本物のリポジトリに書かない）。
fn clone() -> (PathBuf, Workspace) {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("c2pa4cosplayer-ref-{}-{t}", std::process::id()));
    let ws = Workspace::init(&root).unwrap();
    copy_dir(&repo_root().join(SRC), &ws.src());
    (root, ws)
}

fn built() -> (PathBuf, RefBundle) {
    let (root, ws) = clone();
    let report = BundleBuilder::build(
        &ws,
        &Schema::new(),
        Arc::new(SoftSigner::from_seed([9u8; 32])),
        "2026-10-10T00:00:00Z",
        Vec::new(),
    )
    .unwrap_or_else(|e| panic!("build: {e:?}"));
    assert!(
        report.warnings.is_empty(),
        "予算の警告: {:?}",
        report.warnings
    );
    let b = RefBundle::open(&report.out.dir).unwrap();
    (root, b)
}

fn holder() -> Holder {
    Holder {
        handle: "花子".into(),
        notice_code: NoticeCode::from_spki_der(b"test-spki"),
        accounts: vec![url::Url::parse("https://x.com/hanako").unwrap()],
        grantor: None,
        co_rights_holder: None,
    }
}

/// 運営者ツールの確かめ（schema、3言語の欠け、差し込みの名前、規約の版）が通る。
#[test]
fn reference_sources_validate_without_issues() {
    let (root, ws) = clone();
    let issues = Editor::validate(&ws, &Schema::new()).unwrap();
    assert!(issues.is_empty(), "{}", BundleBuilder::issues_text(&issues));
    std::fs::remove_dir_all(root).ok();
}

/// 包みを作って core-ref が読める（第8章 3.4）。表の行の数は段1設計 3・6・7・9・10。
#[test]
fn reference_bundle_builds_and_loads() {
    let (root, b) = built();
    assert_eq!(b.version(), 1);
    assert_eq!(b.platforms().len(), 12);
    assert_eq!(b.tsa().len(), 3);
    assert_eq!(b.deadlines().len(), 5);
    assert!(b.laws().len() >= 20, "{}", b.laws().len());
    let h = b.holidays();
    for c in ["JP", "US", "CN"] {
        assert!(h.get(c).is_some_and(|v| v.len() >= 10), "{c}");
    }
    assert!(b.clearurls().is_some_and(|r| r.providers.len() >= 8));
    for f in [
        "platforms.json",
        "laws.json",
        "deadlines.json",
        "holidays.json",
        "tsa.json",
        "relays.json",
        "notices.json",
        "minimum-version.json",
        "terms.json",
        "clearurls.json",
        "rdap-bootstrap/dns.json",
        "rdap-bootstrap/ipv4.json",
        "rdap-bootstrap/ipv6.json",
        "terms/ja.md",
        "terms/zh.md",
        "terms/en.md",
    ] {
        assert!(b.has(f), "{f}");
    }
    for e in &b.index.files {
        assert!(e.size_raw <= 1024 * 1024, "{} は 1MB を超える", e.path);
    }
    std::fs::remove_dir_all(root).ok();
}

/// 部品の脆弱性の勧告（第11章 5.3。段1設計 決め19）：vex.json は勧告がある時だけ原稿に置く。無ければ包みにも無く、
/// あれば形 `nrsd.ref.vex/1`（OASIS CSAF 2.0 の 4.5。勧告が1つ以上、製品の木）に合い、製品の木に第11章 5.3 の
/// `product_name` の枝 `c2pa4cosplayer` と、その下の `product_version` の葉があり、包みに入る。
#[test]
fn vex_is_present_only_with_advisories() {
    fn has_app_versions(branches: &serde_json::Value, under: bool) -> bool {
        branches.as_array().is_some_and(|bs| {
            bs.iter().any(|b| {
                let cat = b["category"].as_str().unwrap_or("");
                let here = under || (cat == "product_name" && b["name"] == "c2pa4cosplayer");
                (here && cat == "product_version" && b["product"]["product_id"].is_string())
                    || has_app_versions(&b["branches"], here)
            })
        })
    }
    let (root, b) = built();
    if repo_root().join(SRC).join("vex.json").exists() {
        let v: serde_json::Value = serde_json::from_str(&read(&format!("{SRC}/vex.json"))).unwrap();
        assert!(
            Schema::new().validate("nrsd.ref.vex/1", &v).is_ok(),
            "vex.json が形 nrsd.ref.vex/1 に合わない（勧告が無いなら置かない）"
        );
        assert!(
            has_app_versions(&v["product_tree"]["branches"], false),
            "製品の木に c2pa4cosplayer の版の葉が無い（第11章 5.3）"
        );
        assert!(b.has("vex.json"));
    } else {
        assert!(!b.has("vex.json"));
        assert!(b.vex().is_none());
    }
    std::fs::remove_dir_all(root).ok();
}

/// 各行の `tests` の URL が、その行とその種類に判定される（第7章 2.1、第8章 3.4）。
#[test]
fn platform_test_urls_are_classified_to_their_row() {
    let (root, b) = built();
    let rules = b.platform_rules();
    let clear = b.clearurls().unwrap();
    let n = core_common::algo::url_normalizer();
    let mut seen = 0;
    for row in b.platforms() {
        if row.hosts.is_empty() {
            continue;
        }
        assert!(!row.tests.is_empty(), "{}: tests が無い", row.id);
        for t in &row.tests {
            let u = n.normalize(&t.url, UrlKind::Repost, &clear).unwrap();
            let (id, kind) = detect(&u, &rules).unwrap_or_else(|| panic!("{}: {}", row.id, t.url));
            assert_eq!(id.0, row.id, "{}", t.url);
            let want = match t.kind.as_str() {
                "post" => PathKind::Post,
                _ => PathKind::Profile,
            };
            assert_eq!(kind, Some(want), "{}", t.url);
            seen += 1;
        }
    }
    assert!(seen >= 20, "{seen}");
    std::fs::remove_dir_all(root).ok();
}

/// ひな形の欄は、drafter の欄の表（アプリが埋める欄と利用者の欄）にある欄だけ（第7章 3.3）。
#[test]
fn templates_use_known_fields_and_front_matter() {
    let (root, b) = built();
    let mut n = 0;
    for f in tracked_files() {
        let Some(rest) = f.strip_prefix("reference/src/templates/") else {
            continue;
        };
        let (kind, lang) = rest.trim_end_matches(".md").split_once('.').unwrap();
        let t = Drafter::templates(&b, kind, lang).unwrap_or_else(|| panic!("{f}"));
        assert_eq!(t.kind, kind, "{f}");
        assert!(!t.standing.is_empty(), "{f}: standing");
        assert!(!t.venue_kinds.is_empty(), "{f}: venue_kinds");
        assert_eq!(t.version, "1", "{f}");
        for p in placeholders(&t.body) {
            assert!(canonical(&p).is_some(), "{f}: 知らない欄 {{{p}}}");
        }
        n += 1;
    }
    assert_eq!(n, 21, "7種類（代理の形2つを含む。第7章 3.3）× 3言語");
    std::fs::remove_dir_all(root).ok();
}

/// 同封文書が3国・3言語で作れ、差し込みが残らない（第5章 3.1・3.7・4）。
#[test]
fn enclosure_renders_for_jp_cn_us() {
    let (root, b) = built();
    let scope = PermittedScope::parse("P2+A1").unwrap();
    let enc = EnclosureBuilder::build(
        &scope,
        &["JP".to_string(), "CN".to_string(), "US".to_string()],
        &holder(),
        &uuid::Uuid::now_v7(),
        &[WorkId::from_bits(12345)],
        &b,
    )
    .unwrap_or_else(|e| panic!("{e:?}"));
    let names: BTreeSet<&str> = enc.files.iter().map(|f| f.name.as_str()).collect();
    for want in [
        "00_RIGHTS_README.txt",
        "00_RIGHTS_JP.txt",
        "00_RIGHTS_CN.txt",
        "00_RIGHTS_US.txt",
        "00_RIGHTS.json",
    ] {
        assert!(names.contains(want), "{want}: {names:?}");
    }
    for f in &enc.files {
        if f.name.ends_with(".txt") {
            let s = String::from_utf8_lossy(&f.bytes);
            assert!(
                s.contains("花子") || f.name != "00_RIGHTS_README.txt",
                "{}",
                f.name
            );
            assert!(
                !s.contains("{handle}") && !s.contains("{url}"),
                "{}: 差し込みが残る",
                f.name
            );
            assert!(s.contains("\r\n"), "{}: CRLF", f.name);
        }
    }
    assert_eq!(enc.ref_version, 1);
    std::fs::remove_dir_all(root).ok();
}

/// 短の告知は告知コードを含めて100文字以内（第5章 6.3）。中・長も作れる。
#[test]
fn short_notice_fits_100_chars_in_three_languages() {
    let (root, b) = built();
    let code = holder().notice_code.display();
    for lang in ["ja", "zh", "en"] {
        let s = RightsText::notice_texts(
            NoticeLevel::Short,
            lang,
            "花子",
            &code,
            None,
            Some(100),
            None,
            &b,
        )
        .unwrap();
        assert!(s.chars <= 100, "{lang}: {} 文字", s.chars);
        assert_eq!(s.fits, Some(true));
        assert!(s.text.contains(&code));
        for level in [NoticeLevel::Medium, NoticeLevel::Long] {
            let t =
                RightsText::notice_texts(level, lang, "花子", &code, None, None, None, &b).unwrap();
            assert!(!t.text.contains('{'), "{lang}: {}", t.text);
        }
    }
    std::fs::remove_dir_all(root).ok();
}

/// `scope.<言語>.md` は第5章 2.1 の鍵を全部持つ。
#[test]
fn scope_texts_have_all_keys() {
    let want: BTreeSet<&str> = [
        "P1",
        "P2",
        "A1",
        "A2",
        "A3",
        "cond.commercial",
        "cond.transfer",
        "cond.rights",
        "cond.provenance",
        "no.A1",
        "no.A2",
        "no.A3",
    ]
    .into_iter()
    .collect();
    for lang in ["ja", "zh", "en"] {
        let doc =
            core_ref::bundle::parse_front_matter(&read(&format!("{SRC}/texts/scope.{lang}.md")));
        let secs = texts::sections(&doc.body);
        let keys: BTreeSet<&str> = secs.keys().map(String::as_str).collect();
        assert_eq!(keys, want, "{lang}");
    }
}

/// TSA の起点は PEM で、主体が確かめた連なりの根と一致する（第3章 4、段1設計 9）。
#[test]
fn tsa_roots_are_the_verified_anchors() {
    use x509_cert::der::Decode;
    let v: serde_json::Value =
        serde_json::to_value(serde_yaml_value(&read(&format!("{SRC}/tsa.yaml")))).unwrap();
    let rows = v["rows"].as_array().unwrap();
    let want = [
        ("digicert", "DigiCert Trusted Root G4"),
        ("globalsign", "GlobalSign Root CA - R6"),
        ("freetsa", "www.freetsa.org"),
    ];
    assert_eq!(rows.len(), 3);
    for (row, (id, subject)) in rows.iter().zip(want) {
        assert_eq!(row["id"], id);
        let pem_text = row["roots"][0].as_str().unwrap();
        let p = pem::parse(pem_text).unwrap();
        let cert = x509_cert::Certificate::from_der(p.contents()).unwrap();
        let s = cert.tbs_certificate.subject.to_string();
        assert!(s.contains(subject), "{id}: {s}");
    }
}

fn serde_yaml_value(text: &str) -> serde_json::Value {
    // yaml → json は運営者ツールと同じ道具で（serde_yaml）。
    let y: serde_yaml::Value = serde_yaml::from_str(text).unwrap();
    serde_json::to_value(y).unwrap()
}

/// 祝日は `YYYY-MM-DD` の文字列（第7章 6.3）。
#[test]
fn holiday_dates_are_well_formed() {
    let v = serde_yaml_value(&read(&format!("{SRC}/holidays.yaml")));
    let re = regex::Regex::new(r"^\d{4}-(0[1-9]|1[0-2])-(0[1-9]|[12]\d|3[01])$").unwrap();
    for (c, days) in v["countries"].as_object().unwrap() {
        let days = days.as_array().unwrap();
        assert!(!days.is_empty(), "{c}");
        for d in days {
            assert!(re.is_match(d.as_str().unwrap()), "{c}: {d}");
        }
    }
}

/// 【未記入】の印が原稿に残っていない（NRSD の住所・代表者・電子メール・受信の事業者。置くまで赤）。
#[test]
fn no_unfilled_markers_in_reference_sources() {
    let mut hits = Vec::new();
    for f in tracked_files() {
        if !f.starts_with(SRC) || !f.ends_with(".md") {
            continue;
        }
        let n = read(&f).matches("【未記入").count();
        if n > 0 {
            hits.push(format!("{f}: {n}"));
        }
    }
    assert!(hits.is_empty(), "{hits:?}");
}

/// 文言・ひな形・規約は専門家の確認（`reviewed_by`・`reviewed_at`）が要る（第5章 4、第7章 3.3、第12章 4。経るまで赤）。
#[test]
fn texts_and_templates_are_reviewed() {
    let mut missing = Vec::new();
    for f in tracked_files() {
        if !f.starts_with(SRC) || !f.ends_with(".md") || f.ends_with("README.md") {
            continue;
        }
        let doc = core_ref::bundle::parse_front_matter(&read(&f));
        let ok = ["reviewed_by", "reviewed_at"]
            .iter()
            .all(|k| doc.front.get(*k).is_some_and(|v| !v.trim().is_empty()));
        if !ok {
            missing.push(f);
        }
    }
    assert!(missing.is_empty(), "確認が無い: {missing:?}");
}
