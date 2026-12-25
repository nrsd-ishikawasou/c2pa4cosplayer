// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 手順9：P-6 公開ページの試験（段1設計 13）。生成が決定的で `check` が通ること、頁の `lang`・`hreflang`・`canonical`、
//! security.txt、OpenACR の形と全件、schema の写し、試験ベクトルが Rust と同じこと、4形式の画像で Node の出力が Rust と同じこと。
//! 試験ベクトルの固定物は `NRSD_WRITE_VECTORS=1 cargo test -p refbuild` で書き直せる（作り直した時は Node の試験も通す）。
//! Node（`node`）が要る。無ければ落ちる（飛ばさない）。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use core_common::algo::WhatwgNormalizer;
use core_common::clock::Clock;
use core_common::ids::{NoticeCode, WorkId};
use core_common::url::{HostPattern, PathKind, PathPattern, PlatformId, PlatformRule};
use core_identity::identity::{expected_notice_code, IdentityStore};
use core_identity::keystore::Keystore;
use core_identity::signer::IdentitySigner;
use core_identity::validator::{IdentityInput as Input, Role, Validator};
use core_image::encode::{EncodeSettings, Encoder};
use core_image::{Format, Image};
use core_sign::manifest::{cawg_metadata, ActionSpec, ManifestBuilder, ManifestInput};
use core_sign::model::NrsdRights;
use core_sign::signer::NrsdSigner;
use core_store::chain::ClockSource;
use core_store::paths::Paths;
use core_store::schema::Schema;
use serde_json::{json, Value};

use crate::{build, check, openacr, sha256_hex, sources::Sources, vectors, LANGS};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn tempdir(tag: &str) -> PathBuf {
    core_common::testing::tempdir(&format!("refbuild-{tag}"))
}

fn text(out: &crate::Output, p: &str) -> String {
    String::from_utf8(out.get(p).unwrap_or_else(|| panic!("{p} missing")).clone()).unwrap()
}

/// `node` を repo の最上位で動かす。
fn node(args: &[&str]) -> std::process::Output {
    Command::new("node")
        .args(args)
        .current_dir(root())
        .output()
        .expect("node が要る（Node 22）")
}

// ---- 生成と形

#[test]
fn build_is_deterministic_and_check_passes_after_write() {
    let r = root();
    let a = build(&r).unwrap();
    let b = build(&r).unwrap();
    assert_eq!(a, b, "同じ源から同じ出力");
    // 書いてから check が通る（CI の形）。
    crate::write(&r, &a).unwrap();
    let diffs = check(&r).unwrap();
    assert!(diffs.is_empty(), "{diffs:?}");
}

#[test]
fn every_page_has_lang_hreflang_canonical_and_no_external_resource() {
    let out = build(&root()).unwrap();
    let mut n = 0;
    for (p, bytes) in &out {
        if !p.ends_with(".html") {
            continue;
        }
        let html = String::from_utf8(bytes.clone()).unwrap();
        let lang = p.split('/').next().unwrap();
        if LANGS.contains(&lang) {
            n += 1;
            assert!(
                html.starts_with(&format!("<!DOCTYPE html>\n<html lang=\"{lang}\">")),
                "{p}"
            );
            for l in LANGS {
                assert!(
                    html.contains(&format!("hreflang=\"{l}\"")),
                    "{p}: hreflang {l}"
                );
            }
            assert!(html.contains("hreflang=\"x-default\""), "{p}");
            assert!(
                html.contains("<link rel=\"canonical\" href=\"https://c2pa4cosplayer.nrsd.jp/"),
                "{p}"
            );
            assert!(html.contains("<main id=\"main\">"), "{p}");
            assert!(html.contains("<h1>"), "{p}");
        }
        // 外部の資源を読まない（src= と @import、link stylesheet）
        assert!(!html.contains("<script src="), "{p}");
        assert!(!html.contains("<link rel=\"stylesheet\""), "{p}");
        assert!(!html.contains("<img src=\"http"), "{p}");
        assert!(!html.contains("@import"), "{p}");
        assert!(
            !html.contains("[nav.") && !html.contains("[verify.") && !html.contains("[a11y."),
            "{p}: 文言の鍵が無い"
        );
    }
    let countries = crate::pages::countries(&Sources::load(&root()).unwrap()).len();
    assert_eq!(n, 3 * (9 + countries), "言語ごとに 9 頁（index・verify・rights/・terms/・terms/<版>・accessibility・security・notices・extension-privacy）＋ rights/<国>");
    for p in [
        "index.html",
        "rights/index.html",
        "404.html",
        "CNAME",
        ".nojekyll",
        ".well-known/security.txt",
        "schema/index.html",
        "ns/odrl/index.html",
        "ns/odrl/context.jsonld",
        "ns/odrl/profile.ttl",
        "verify-sha256.txt",
    ] {
        assert!(out.contains_key(p), "{p}");
    }
    // 適合報告の YAML の2つは、未評価の印の無い時だけ出る（accessibility_is_a_draft_while_a_criterion_is_not_evaluated）
    assert!(text(&out, "index.html").contains("url=/en/"), "/ は en へ");
    assert_eq!(text(&out, "CNAME"), "c2pa4cosplayer.nrsd.jp\n");
}

#[test]
fn verify_page_is_one_file_with_the_same_js_and_its_hash_is_listed() {
    let out = build(&root()).unwrap();
    let src = Sources::load(&root()).unwrap();
    let sums = text(&out, "verify-sha256.txt");
    for lang in LANGS {
        let p = format!("{lang}/verify.html");
        let html = text(&out, &p);
        assert!(html.contains(&src.verify_js), "{p}: verify.js を埋め込む");
        assert!(html.contains("id=\"nrsd-config\""), "{p}");
        assert!(html.contains("webkitdirectory"), "{p}");
        assert!(html.contains(&src.string("verify.no_code", lang)), "{p}");
        assert!(
            sums.contains(&format!("{}  {p}\n", sha256_hex(out.get(&p).unwrap()))),
            "{p} のハッシュ"
        );
    }
}

/// 参照情報の `minimum-version.yaml` の `verify_page_sha256` は、作った頁のハッシュと同じ（第8章 3.3・3.4。リリースの手順 02 で写す）。
#[test]
fn reference_minimum_version_carries_the_current_verify_page_hashes() {
    let out = build(&root()).unwrap();
    let y: Value = serde_yaml::from_str(
        &std::fs::read_to_string(root().join("reference/src/minimum-version.yaml")).unwrap(),
    )
    .unwrap();
    for lang in LANGS {
        let p = format!("{lang}/verify.html");
        assert_eq!(
            y["verify_page_sha256"][lang].as_str().unwrap_or(""),
            sha256_hex(out.get(&p).unwrap()),
            "reference/src/minimum-version.yaml の {lang} が古い：site/verify-sha256.txt から写す"
        );
    }
}

#[test]
fn security_txt_has_required_fields_and_expires_within_a_year() {
    let out = build(&root()).unwrap();
    let t = text(&out, ".well-known/security.txt");
    // 署名つきの時は署名した本文を見る（P-6 の段1設計 決め31）
    let t = crate::pages::cleartext_text(&t).unwrap_or(t);
    assert!(t.starts_with("Contact: mailto:"));
    assert!(t.contains("Expires: "));
    assert!(t.contains("Encryption: https://c2pa4cosplayer.nrsd.jp/.well-known/openpgp-key.txt"));
    assert!(t.contains("Preferred-Languages: ja, zh, en"));
    assert!(t.contains("Canonical: https://c2pa4cosplayer.nrsd.jp/.well-known/security.txt"));
    assert!(t.contains("Policy: https://c2pa4cosplayer.nrsd.jp/en/security"));
    let exp = t.lines().find_map(|l| l.strip_prefix("Expires: ")).unwrap();
    // RFC 3339（秒まで＋Z）。今より先で、1年以内（RFC 9116 2.5.5）。
    let date = &exp[..10];
    let today = {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let days = secs / 86400;
        civil_from_days(days as i64)
    };
    let (y, m, d) = (
        date[..4].parse::<i64>().unwrap(),
        date[5..7].parse::<i64>().unwrap(),
        date[8..10].parse::<i64>().unwrap(),
    );
    let exp_days = days_from_civil(y, m, d);
    let today_days = days_from_civil(today.0, today.1, today.2);
    assert!(
        exp_days > today_days,
        "security.txt の Expires が過ぎている：{exp}"
    );
    assert!(exp_days - today_days <= 366, "Expires は1年以内：{exp}");
}

/// NRSD が決めるまで赤：指摘の電子メールアドレス（第10章 9）と OpenPGP の鍵（RFC 9116 の Encryption）。
#[test]
fn security_txt_contact_is_filled_and_openpgp_key_exists() {
    let out = build(&root()).unwrap();
    let t = text(&out, ".well-known/security.txt");
    assert!(
        !t.contains("【未記入"),
        "security.txt の Contact が未記入（NRSD）"
    );
    assert!(
        out.contains_key(".well-known/openpgp-key.txt")
            || root().join("site/.well-known/openpgp-key.txt").is_file(),
        "OpenPGP の鍵が無い（NRSD）"
    );
}

/// NRSD が鍵を置いて電子署名を付けるまで赤：security.txt の OpenPGP の電子署名（第8章 3.3 の表、RFC 9116 の 2.3。置き場は
/// `site/src/security.txt.asc`、付け方は手順書 07 の署名の並び。P-6 の段1設計 決め31）。
#[test]
fn security_txt_is_signed() {
    let out = build(&root()).unwrap();
    assert!(
        text(&out, ".well-known/security.txt").starts_with("-----BEGIN PGP SIGNED MESSAGE-----"),
        "security.txt に OpenPGP の電子署名が無い（NRSD。手順書 07 の署名の並び）"
    );
}

/// 欄を変えた後に電子署名を付け直さずに出すのを止める（.asc が無い間は何も見ない。P-6 の段1設計 決め31）。
#[test]
fn security_txt_signature_matches_the_sources() {
    let src = Sources::load(&root()).unwrap();
    if let Some(s) = &src.security_signed {
        assert_eq!(
            crate::pages::cleartext_text(s).as_deref(),
            Some(crate::pages::security_txt(&src).as_str()),
            "site/src/security.txt.asc の署名した本文が今の security.yaml の本文と違う（手順書 07 の署名の並びで付け直す）"
        );
    }
}

/// 試験の平文の署名（署名の armor は偽。refbuild は暗号を見ない）。`-` で始まる行は逃がす（RFC 4880 の 7.1）。
fn cleartext_of(body: &str) -> String {
    let mut s = String::from("-----BEGIN PGP SIGNED MESSAGE-----\nHash: SHA512\n\n");
    for l in body.lines() {
        if l.starts_with('-') {
            s.push_str("- ");
        }
        s.push_str(l);
        s.push('\n');
    }
    s.push_str(
        "-----BEGIN PGP SIGNATURE-----\n\niHUEARYKAB0WIQQ=\n=AAAA\n-----END PGP SIGNATURE-----\n",
    );
    s
}

#[test]
fn security_file_uses_the_signature_only_when_it_matches() {
    let mut src = Sources::load(&root()).unwrap();
    let body = crate::pages::security_txt(&src);
    let signed = cleartext_of(&body);
    src.security_signed = Some(signed.clone());
    assert_eq!(
        crate::pages::security_file(&src),
        signed,
        "同じ本文の署名は出す"
    );
    src.security_signed = Some(cleartext_of(&body.replacen("Expires: ", "Expires: 1", 1)));
    assert_eq!(
        crate::pages::security_file(&src),
        body,
        "違う本文の署名は出さない"
    );
    src.security_signed = Some(signed.replacen("-----BEGIN PGP SIGNED MESSAGE-----\n", "", 1));
    assert_eq!(
        crate::pages::security_file(&src),
        body,
        "形の崩れた物は出さない"
    );
    src.security_signed = None;
    assert_eq!(crate::pages::security_file(&src), body);
}

/// 平文の署名の形を自前で戻すので、gpg が書いた物で確かめる（P-6 の段1設計 決め31 の SG3）。gpg は試験の一時の homedir で
/// 動かし、利用者の鍵束に触らない（名は RFC 2606 の予約の example.invalid）。
#[test]
fn cleartext_text_reads_what_gpg_writes() {
    struct Home(PathBuf);
    impl Drop for Home {
        fn drop(&mut self) {
            let _ = Command::new("gpgconf")
                .arg("--homedir")
                .arg(&self.0)
                .args(["--kill", "all"])
                .output();
        }
    }
    let home = Home(tempdir("gpg"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&home.0, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    let gpg = |args: &[&str]| -> Vec<u8> {
        let o = Command::new("gpg")
            .arg("--homedir")
            .arg(&home.0)
            .args([
                "--batch",
                "--no-tty",
                "--pinentry-mode",
                "loopback",
                "--passphrase",
                "",
            ])
            .args(args)
            .output()
            .expect("gpg が要る（GnuPG）");
        assert!(
            o.status.success(),
            "gpg {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        o.stdout
    };
    gpg(&[
        "--quick-generate-key",
        "Test <test@example.invalid>",
        "future-default",
        "default",
        "1d",
    ]);
    // 署名の armor の頭と同じ字の行・`-` で始まる行・`From ` で始まる行（gpg は既定で逃がす。RFC 4880 の 7.1 では任意）
    let body = "Contact: mailto:test@example.invalid\n-----BEGIN PGP SIGNATURE-----\n- dash\nFrom here\nPolicy: https://example.invalid/\n";
    let input = home.0.join("body.txt");
    std::fs::write(&input, body).unwrap();
    let signed = String::from_utf8(gpg(&[
        "--clearsign",
        "--output",
        "-",
        input.to_str().unwrap(),
    ]))
    .unwrap();
    assert!(
        signed.contains("\n- -----BEGIN PGP SIGNATURE-----\n"),
        "gpg が `-` で始まる行を逃がしていない（試験の入力が逃がしの道に入らない）：{signed}"
    );
    assert_eq!(crate::pages::cleartext_text(&signed).as_deref(), Some(body));
}

/// NRSD が決めるまで赤：適合報告（OpenACR）の連絡先（author・vendor の電子メールアドレス）。原稿はそのまま
/// `accessibility/` に写るので、security.txt の試験では見えない（P-6 の段1設計 決め23）。下書きの間は写さない
/// （決め24）ので、出力でなく原稿を読む（印でない訳で赤にならないため）。
#[test]
fn openacr_contact_is_filled() {
    for name in ["openacr.yaml", "openacr-wcag22.yaml"] {
        let t = std::fs::read_to_string(root().join("site/src").join(name)).unwrap();
        assert!(!t.contains("【未記入"), "{name} の連絡先が未記入（NRSD）");
    }
}

/// 適合報告の下書き（P-6 の段1設計 決め24）：原稿に未評価の印（not-evaluated。原稿が名乗る OpenACR の目録の語では
/// AAA にだけ使える）が1つでもある間は、頁を下書きと示し、報告の日と報告の版を出さず、YAML の2つを写さない。
/// 印が無くなれば（受け入れの試験が全件を判定した後）今までどおり出す。
#[test]
fn accessibility_is_a_draft_while_a_criterion_is_not_evaluated() {
    const FILES: [&str; 2] = [
        "accessibility/openacr.yaml",
        "accessibility/openacr-wcag22.yaml",
    ];
    let src = Sources::load(&root()).unwrap();
    assert!(
        openacr::is_draft(&src),
        "今の原稿には受け入れの試験の前の印がある"
    );
    let mut out = crate::Output::new();
    crate::pages::render_all(&src, &mut out).unwrap();
    for name in FILES {
        assert!(!out.contains_key(name), "下書きの間は {name} を出さない");
    }
    for lang in LANGS {
        let page = text(&out, &format!("{lang}/accessibility.html"));
        let esc = |k: &str| crate::html::esc(&src.string(k, lang));
        assert!(page.contains(&esc("a11y.draft")), "{lang}: 下書きの文");
        assert!(!page.contains(&esc("a11y.report_date")), "{lang}: 報告の日");
        assert!(!page.contains(&esc("a11y.version")), "{lang}: 報告の版");
        assert!(!page.contains("openacr.yaml"), "{lang}: YAML へのリンク");
    }
    // 全件を判定した後（印を supports に置き換えた原稿）
    let mut fin = Sources::load(&root()).unwrap();
    for doc in [&mut fin.openacr, &mut fin.openacr22] {
        for (_, body) in doc["chapters"].as_object_mut().unwrap() {
            for c in body["criteria"].as_array_mut().unwrap() {
                for comp in c["components"].as_array_mut().unwrap() {
                    if comp["adherence"]["level"] == "not-evaluated" {
                        comp["adherence"]["level"] = json!("supports");
                    }
                }
            }
        }
    }
    assert!(!openacr::is_draft(&fin));
    let mut out = crate::Output::new();
    crate::pages::render_all(&fin, &mut out).unwrap();
    for name in FILES {
        assert!(out.contains_key(name), "{name}");
    }
    for lang in LANGS {
        let page = text(&out, &format!("{lang}/accessibility.html"));
        let esc = |k: &str| crate::html::esc(&fin.string(k, lang));
        assert!(!page.contains(&esc("a11y.draft")), "{lang}");
        assert!(page.contains(&esc("a11y.report_date")), "{lang}");
        assert!(page.contains(&esc("a11y.version")), "{lang}");
        assert!(page.contains("/accessibility/openacr.yaml"), "{lang}");
    }
}

/// 安全の頁の VEX（第11章 5.3。P-6 の段1設計 決め17）：原稿に vex.json が無ければ「勧告は無い」だけを示し、
/// `security/vex.json` を出さない（勧告0件の文書は OASIS CSAF 2.0 の schema に合わない）。
#[test]
fn security_page_without_vex_shows_none_and_writes_no_file() {
    let mut src = Sources::load(&root()).unwrap();
    src.vex = None;
    let mut out = crate::Output::new();
    crate::pages::render_all(&src, &mut out).unwrap();
    assert!(!out.contains_key("security/vex.json"));
    for lang in LANGS {
        let page = text(&out, &format!("{lang}/security.html"));
        let none = crate::html::esc(&src.string("security.vex_none", lang));
        assert!(page.contains(&none), "{lang}");
        assert!(!page.contains("/security/vex.json"), "{lang}");
    }
}

/// 安全の頁の VEX の表（P-6 の段2設計 2026-12-11 の項2。PG3）：勧告と区分の組ごとに1行。製品は製品の木の名、
/// 当たらない（`known_not_affected`）は文言の鍵 `security.status.not_affected`、理由は第11章 5.3 の理由
/// （`flags` の `label`、種類 `impact` の `threats` の `details`。無ければ最初の `notes`）。勧告があれば vex.json を出す。
#[test]
fn security_page_lists_each_status_with_product_names() {
    let mut src = Sources::load(&root()).unwrap();
    src.vex = Some(json!({
        "document":{"category":"csaf_vex","csaf_version":"2.0","title":"c2pa4cosplayer VEX",
            "publisher":{"category":"vendor","name":"NRSD","namespace":"https://c2pa4cosplayer.nrsd.jp"},
            "tracking":{"id":"NRSD-VEX-2026-0002","status":"final","version":"2",
                "current_release_date":"2026-12-01T00:00:00Z","initial_release_date":"2026-10-03T00:00:00Z"}},
        "product_tree":{"branches":[{"category":"vendor","name":"NRSD","branches":[
            {"category":"product_name","name":"c2pa4cosplayer","branches":[
                {"category":"product_version","name":"2026.12.1",
                    "product":{"name":"c2pa4cosplayer 2026.12.1","product_id":"CSAFPID-0001"}},
                {"category":"product_version","name":"2026.12.2",
                    "product":{"name":"c2pa4cosplayer 2026.12.2","product_id":"CSAFPID-0002"}}]}]}]},
        "vulnerabilities":[
            {"cve":"CVE-2026-0001","notes":[{"category":"description","text":"flaw one"}],
                "product_status":{"known_not_affected":["CSAFPID-0001","CSAFPID-0002"]},
                "flags":[{"label":"vulnerable_code_not_in_execute_path",
                    "product_ids":["CSAFPID-0001","CSAFPID-0002"]}]},
            {"cve":"CVE-2026-0002","notes":[{"category":"description","text":"flaw two"}],
                "product_status":{"known_affected":["CSAFPID-0001"],"fixed":["CSAFPID-0002"]},
                "threats":[{"category":"impact","details":"reads outside the buffer",
                    "product_ids":["CSAFPID-0001"]}],
                "remediations":[{"category":"vendor_fix","details":"2026.12.2",
                    "product_ids":["CSAFPID-0001"]}]}]
    }));
    let mut out = crate::Output::new();
    crate::pages::render_all(&src, &mut out).unwrap();
    assert!(out.contains_key("security/vex.json"));
    let page = text(&out, "ja/security.html");
    assert!(!page.contains("[security.status"), "{page}");
    for label in ["当たらない", "当たる", "直した版あり"] {
        assert_eq!(
            page.matches(&format!("<td>{label}</td>")).count(),
            1,
            "{label}: {page}"
        );
    }
    for s in [
        "c2pa4cosplayer 2026.12.1, c2pa4cosplayer 2026.12.2",
        "vulnerable_code_not_in_execute_path",
        "reads outside the buffer",
        "flaw two",
        "/security/vex.json",
    ] {
        assert!(page.contains(s), "{s}: {page}");
    }
}

/// 公開ページの色（site/src/style.css の頭の注：字 7:1、境界 3:1。P-6 の段1設計 決め29）。明るい表示と暗い表示の
/// 2つの :root で、字の色6つが地と面に 7:1 以上、境界が 3:1 以上、:root の外に直の色が無い。
#[test]
fn site_colors_reach_their_contrast_targets() {
    fn lum(hex: &str) -> f64 {
        let h = hex.trim_start_matches('#');
        let ch = |i: usize| {
            let v = f64::from(u8::from_str_radix(&h[i..i + 2], 16).unwrap()) / 255.0;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * ch(0) + 0.7152 * ch(2) + 0.0722 * ch(4)
    }
    fn ratio(a: &str, b: &str) -> f64 {
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }
    let raw = std::fs::read_to_string(root().join("site/src/style.css")).unwrap();
    let re_comment = regex_lite_strip_comments(&raw);
    let mut blocks: Vec<BTreeMap<String, String>> = Vec::new();
    let mut outside = re_comment.clone();
    for (i, _) in re_comment.match_indices(":root") {
        let open = i + re_comment[i..].find('{').unwrap();
        let close = open + re_comment[open..].find('}').unwrap();
        let mut vars = BTreeMap::new();
        for decl in re_comment[open + 1..close].split(';') {
            if let Some((k, v)) = decl.trim().split_once(':') {
                if let Some(name) = k.trim().strip_prefix("--") {
                    vars.insert(name.to_string(), v.trim().to_string());
                }
            }
        }
        blocks.push(vars);
        outside.replace_range(open..=close, &" ".repeat(close - open + 1));
    }
    assert_eq!(blocks.len(), 2, "明るい表示と暗い表示の :root");
    let mut bad = Vec::new();
    for (n, vars) in blocks.iter().enumerate() {
        for bg in ["bg", "panel"] {
            for fg in ["fg", "muted", "accent", "ok", "warn", "bad"] {
                let r = ratio(&vars[fg], &vars[bg]);
                if r < 7.0 {
                    bad.push(format!("{n}: {fg} on {bg} {r:.2}"));
                }
            }
            let r = ratio(&vars["line"], &vars[bg]);
            if r < 3.0 {
                bad.push(format!("{n}: line on {bg} {r:.2}"));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
    assert!(!outside.contains('#'), ":root の外に直の色がある");
}

/// CSS の注（`/* … */`）を空白に置き換える（位置は変えない）。
fn regex_lite_strip_comments(css: &str) -> String {
    let mut out = css.to_string();
    let mut from = 0;
    while let Some(s) = out[from..].find("/*").map(|p| p + from) {
        let e = out[s..].find("*/").map(|p| p + s + 2).unwrap_or(out.len());
        out.replace_range(s..e, &" ".repeat(e - s));
        from = e;
    }
    out
}

#[test]
fn openacr_is_valid_and_covers_every_criterion_once() {
    let src = Sources::load(&root()).unwrap();
    let errs = openacr::validate(&src).unwrap();
    assert!(errs.is_empty(), "{errs:?}");
    let cat = openacr::catalog(&src).unwrap();
    assert_eq!(cat.len(), 87, "WCAG 2.1 の78 ＋ 2.2 の9");
    assert_eq!(cat.iter().filter(|r| r.added_in.is_some()).count(), 9);
    assert_eq!(cat.iter().filter(|r| r.removed_in.is_some()).count(), 1);
    // 1.4.10 は宣言した破れ（H-41）
    let a = &src.openacr["chapters"]["success_criteria_level_aa"]["criteria"];
    let r = a
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["num"] == "1.4.10")
        .unwrap();
    assert_eq!(r["components"][0]["adherence"]["level"], "does-not-support");
    // 壊した物は落ちる
    let mut bad = Sources::load(&root()).unwrap();
    bad.openacr["chapters"]["success_criteria_level_a"]["criteria"][0]["components"][0]
        ["adherence"]["level"] = json!("supports-fully");
    assert!(openacr::validate(&bad)
        .unwrap()
        .iter()
        .any(|e| e.contains("unknown level")));
    let mut bad2 = Sources::load(&root()).unwrap();
    bad2.openacr["chapters"]["success_criteria_level_a"]["criteria"]
        .as_array_mut()
        .unwrap()
        .remove(0);
    assert!(openacr::validate(&bad2)
        .unwrap()
        .iter()
        .any(|e| e.contains("is missing")));
    // 公式の形（GSA の schema openacr-0.1.0）にも当てる：連絡先（vendor）は email が要る（P-6 の段1設計 決め26）
    let mut bad3 = Sources::load(&root()).unwrap();
    bad3.openacr["vendor"] = json!({"name": "x"});
    assert!(
        openacr::validate(&bad3)
            .unwrap()
            .iter()
            .any(|e| e.contains("openacr.yaml: schema")),
        "公式の形の誤りが出る"
    );
}

#[test]
fn schemas_are_copied_verbatim_under_their_id_path() {
    let out = build(&root()).unwrap();
    let mut n = 0;
    for e in std::fs::read_dir(root().join("dev/schemas")).unwrap() {
        let p = e.unwrap().path();
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        let Some(stem) = name.strip_suffix(".json") else {
            continue;
        };
        let (nm, ver) = stem.rsplit_once('.').unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        let v: Value = serde_json::from_str(&text).unwrap();
        let id = v["$id"].as_str().unwrap();
        assert_eq!(
            id,
            format!("https://c2pa4cosplayer.nrsd.jp/schema/{nm}/{ver}"),
            "{name}"
        );
        assert_eq!(
            out.get(&format!("schema/{nm}/{ver}")).map(|b| b.as_slice()),
            Some(text.as_bytes()),
            "{name}"
        );
        n += 1;
    }
    assert!(n >= 40);
}

#[test]
fn rights_pages_have_every_law_row_and_terms_keep_versions() {
    let src = Sources::load(&root()).unwrap();
    let out = build(&root()).unwrap();
    for lang in LANGS {
        for c in crate::pages::countries(&src) {
            let html = text(&out, &format!("{lang}/rights/{c}.html"));
            let rows = src.laws.iter().filter(|l| l.country == c).count();
            assert_eq!(html.matches("<tr><td>").count(), rows, "{lang}/rights/{c}");
            for l in src.laws.iter().filter(|l| l.country == c) {
                assert!(
                    html.contains(&crate::html::esc(&l.url)),
                    "{lang}/rights/{c}: {}",
                    l.url
                );
            }
        }
        let v = &src.terms_meta.version;
        let t = text(&out, &format!("{lang}/terms/{v}.html"));
        assert!(t.contains(&src.terms_meta.effective_date));
        let idx = text(&out, &format!("{lang}/terms/index.html"));
        assert!(idx.contains(&format!("/{lang}/terms/{v}")));
    }
}

// ---- 試験ベクトル（B-322）

#[derive(serde::Deserialize)]
struct NoticeVector {
    name: String,
    spki_der: String,
    notice_code: String,
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap())
        .collect()
}
fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

struct Ident {
    store: Arc<IdentityStore>,
    keystore: Arc<Keystore>,
}

fn identity(root: &Path, handle: &str) -> Ident {
    let paths = Paths::new(&root.join("data"), &root.join("cache"), &root.join("logs"));
    paths.ensure_layout().unwrap();
    let keystore = Arc::new(Keystore::memory());
    let store = IdentityStore::open(
        paths.clone(),
        keystore.clone(),
        Arc::new(Schema::new()),
        ClockSource::Own(Clock::open_for_test(&paths.state_dir())),
    )
    .unwrap();
    let rules = vec![PlatformRule {
        id: PlatformId("x".into()),
        hosts: vec![HostPattern("x.com".into()), HostPattern("*.x.com".into())],
        paths: vec![PathPattern {
            kind: PathKind::Profile,
            glob: "/*".into(),
        }],
    }];
    let n = Validator::validate_input(
        &Input {
            handle: handle.into(),
            role: Some(Role::Cosplayer),
            accounts: vec!["https://x.com/sample_cos".into()],
        },
        &WhatwgNormalizer,
        &rules,
    )
    .unwrap();
    store.create(&n).unwrap();
    Ident {
        store: Arc::new(store),
        keystore,
    }
}

/// 固定の試験ベクトル（`dev/schemas/vectors/`）を書く。`NRSD_WRITE_VECTORS=1` の時だけ（作り直す時の道具）。
#[test]
fn write_fixed_vectors_when_asked() {
    if std::env::var_os("NRSD_WRITE_VECTORS").is_none() {
        return;
    }
    let dir = tempdir("vec");
    let id = identity(&dir, "sample_cos");
    let cur = id.store.current().unwrap();
    let root_der = cur.root_cert.clone();
    let root_info = core_identity::certs::inspect(&root_der).unwrap();
    let leaf_info = core_identity::certs::inspect(&cur.signing_cert).unwrap();
    let spki = core_store::jws::spki_der_of(&root_der).unwrap();
    let rfc3339 = |t: time::OffsetDateTime| {
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
            t.year(),
            u8::from(t.month()),
            t.day(),
            t.hour(),
            t.minute(),
            t.second()
        )
    };
    let certs = json!({
        "note": "A personal root (self-signed CA, notAfter after 2050 = GeneralizedTime) and its signing certificate, made by core-identity for the test vectors. Not a real user.",
        "notice_code": cur.notice_code.display(),
        "root": {"der": hex(&root_der), "spki_der": hex(&spki), "cn": root_info.subject_cn, "not_before": rfc3339(core_identity::certs::not_before()), "not_after": rfc3339(root_info.not_after), "is_ca": true},
        "signing": {"der": hex(&cur.signing_cert), "cn": leaf_info.subject_cn, "san": leaf_info.san_uris, "not_after": rfc3339(leaf_info.not_after)},
    });
    let mut vecs = vec![
        json!({"name": "root of certs.json", "spki_der": hex(&spki), "notice_code": cur.notice_code.display()}),
    ];
    for (name, bytes) in [
        ("empty", Vec::new()),
        ("abc", b"abc".to_vec()),
        ("91 zero bytes (P-256 SPKI length)", vec![0u8; 91]),
        ("deed vector holder", b"c2pa4cosplayer deed vector".to_vec()),
    ] {
        vecs.push(json!({"name": name, "spki_der": hex(&bytes), "notice_code": NoticeCode::from_spki_der(&bytes).display()}));
    }
    let vdir = root().join("dev/schemas/vectors");
    std::fs::create_dir_all(&vdir).unwrap();
    std::fs::write(
        vdir.join("certs.json"),
        format!("{}\n", serde_json::to_string_pretty(&certs).unwrap()),
    )
    .unwrap();
    std::fs::write(
        vdir.join("notice-code.json"),
        format!("{}\n", serde_json::to_string_pretty(&vecs).unwrap()),
    )
    .unwrap();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn fixed_vectors_agree_with_core_common_and_core_identity() {
    let vdir = root().join("dev/schemas/vectors");
    let vecs: Vec<NoticeVector> =
        serde_json::from_str(&std::fs::read_to_string(vdir.join("notice-code.json")).unwrap())
            .unwrap();
    assert!(vecs.len() >= 3);
    for v in &vecs {
        assert_eq!(
            NoticeCode::from_spki_der(&unhex(&v.spki_der)).display(),
            v.notice_code,
            "{}",
            v.name
        );
    }
    let certs: Value =
        serde_json::from_str(&std::fs::read_to_string(vdir.join("certs.json")).unwrap()).unwrap();
    let root_der = unhex(certs["root"]["der"].as_str().unwrap());
    let leaf_der = unhex(certs["signing"]["der"].as_str().unwrap());
    assert!(core_identity::certs::is_self_signed_ca(&root_der));
    assert_eq!(
        expected_notice_code(&[leaf_der.clone(), root_der.clone()])
            .unwrap()
            .display(),
        certs["notice_code"]
    );
    assert_eq!(expected_notice_code(std::slice::from_ref(&leaf_der)), None);
    assert_eq!(
        hex(&core_store::jws::spki_der_of(&root_der).unwrap()),
        certs["root"]["spki_der"]
    );
    let year: u32 = certs["root"]["not_after"].as_str().unwrap()[..4]
        .parse()
        .unwrap();
    assert!(year >= 2050, "GeneralizedTime の期限（第13章 5）：{year}");
}

#[test]
fn deed_vectors_cover_all_scopes_and_match_core_rights() {
    let src = Sources::load(&root()).unwrap();
    let v = vectors::deed_vectors(&src).unwrap();
    let cases = v["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 16);
    for c in cases {
        assert_eq!(c["offer"]["nrsd:scope"], c["scope"]);
        assert_eq!(c["offer"]["@type"], "Offer");
        for l in LANGS {
            assert!(
                !c["deed"][l]["can"].as_array().unwrap().is_empty(),
                "{} {l}",
                c["scope"]
            );
            assert_eq!(c["deed"][l]["conditions"].as_array().unwrap().len(), 4);
        }
    }
}

// ---- Node との突き合わせ（同じ計算、同じ試験ベクトル）

#[test]
fn node_unit_tests_pass() {
    let out = node(&["--test", "site/src/verify/verify.test.mjs"]);
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

fn photo(w: u32, h: u32) -> Image {
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            let base = if x < w / 2 { 40 } else { 220 };
            let n = ((x * 7 + y * 13) % 17) as u8;
            rgb.extend_from_slice(&[base + n, base.saturating_sub(n), base]);
        }
    }
    Image::new_rgb8(w, h, rgb)
}

fn rights(id: WorkId, enclosure: Option<Vec<(String, String)>>) -> NrsdRights {
    NrsdRights {
        work_id: id.display(),
        iscc: Some("ISCC:TEST".into()),
        original_sha256: "0".repeat(64),
        original_px: (320, 240),
        scope_id: "P2+A1".into(),
        scope_version: 1,
        enclosure_sha256: enclosure,
        co_rights_holder: None,
        co_rights_document_sha256: None,
        grantor: None,
        grant: None,
        ref_version: 1,
        text_file_hashes: vec![],
        shoot: None,
        watermark: false,
    }
}

/// 4形式に署名した画像を Node の verify.js が読み、Rust（core-identity）と同じ告知コード・ハンドルネーム・告知先を出す（第13章 5 の2行）。
#[test]
fn node_reads_four_formats_and_agrees_with_rust() {
    let dir = tempdir("img");
    let id = identity(&dir, "あや");
    let cur = id.store.current().unwrap();
    let expected = expected_notice_code(&[cur.signing_cert.clone(), cur.root_cert.clone()])
        .unwrap()
        .display();
    let orig = dir.join("orig.jpg");
    std::fs::write(
        &orig,
        Encoder::encode(
            &photo(320, 240),
            Format::Jpeg,
            &EncodeSettings::for_social(),
            None,
        )
        .unwrap(),
    )
    .unwrap();
    let certs = vec![cur.signing_cert.clone(), cur.root_cert.clone()];
    let wid = WorkId::from_bits(0x5555);
    let enclosure: Vec<(String, String)> = vec![
        ("00_RIGHTS_README.txt".into(), sha256_hex(b"README")),
        ("00_RIGHTS_JP.txt".into(), sha256_hex(b"JP")),
        ("00_RIGHTS.json".into(), sha256_hex(b"{}")),
    ];
    let mut results = BTreeMap::new();
    for (fmt, ext) in [
        (Format::Jpeg, "jpg"),
        (Format::Png, "png"),
        (Format::WebP, "webp"),
        (Format::Tiff, "tif"),
    ] {
        let source = Encoder::encode(
            &photo(320, 240),
            fmt,
            &EncodeSettings::for_delivery(fmt),
            None,
        )
        .unwrap();
        let input = ManifestInput {
            format: fmt,
            title: format!("aki-001.{ext}"),
            app_version: "0.1.0".into(),
            original_path: &orig,
            original_format: Format::Jpeg,
            actions: vec![ActionSpec::Resized],
            soft_binding_value: wid.to_bits().to_be_bytes().to_vec(),
            rights: rights(wid, Some(enclosure.clone())),
            cawg_metadata: cawg_metadata(
                &["あや".into()],
                "© 2026 あや",
                &[("en".into(), "Viewing and private print (P2+A1)".into())],
                "https://c2pa4cosplayer.nrsd.jp/en/rights/",
                "あや（https://x.com/sample_cos）",
            ),
            ai_allowed: false,
            date_time_original: None,
            thumbnail_jpeg: Vec::new(),
            redactions: Vec::new(),
            grant_doc: None,
            tsa_roots_pem: Vec::new(),
        };
        let mut b = ManifestBuilder::build(&input).unwrap();
        let (signed, _) = id
            .keystore
            .with_signing_key(|k| {
                let signer = NrsdSigner::new(k, certs.clone(), None, None).unwrap();
                ManifestBuilder::sign_with_timestamp(&mut b, &signer, fmt, &source)
            })
            .unwrap();
        let p = dir.join(format!("signed.{ext}"));
        std::fs::write(&p, &signed).unwrap();
        let out = node(&["site/src/verify/cli.mjs", "image", p.to_str().unwrap()]);
        assert!(
            out.status.success(),
            "{ext}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let v: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(
            v["format"],
            ext.replace("jpg", "jpeg").replace("tif", "tiff"),
            "{ext}"
        );
        assert_eq!(v["hasManifest"], true, "{ext}");
        assert_eq!(v["noticeCode"], expected, "{ext}: 告知コード");
        assert_eq!(v["selfSignatureChecked"], true, "{ext}");
        assert_eq!(v["claimVersion"], 2, "{ext}");
        assert_eq!(v["signer"]["handle"], "あや", "{ext}");
        assert_eq!(
            v["signer"]["accounts"][0], "https://x.com/sample_cos",
            "{ext}"
        );
        let year: u32 = v["signer"]["notAfter"].as_str().unwrap()[..4]
            .parse()
            .unwrap();
        assert!(
            year >= 2050,
            "{ext}: notAfter {year} は GeneralizedTime（2050 年以降）のはず"
        );
        assert_eq!(v["rights"]["scope_id"], "P2+A1", "{ext}");
        assert_eq!(
            v["rights"]["enclosure_sha256"].as_array().unwrap().len(),
            3,
            "{ext}"
        );
        results.insert(ext, p);
    }

    // 同封文書の確かめ：一致・不一致・無い・余分と、正当な訂正版（core-rights と同じ判定）
    let folder = dir.join("enclosure");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("00_RIGHTS_README.txt"), b"README").unwrap();
    std::fs::write(folder.join("00_RIGHTS_JP.txt"), b"JP changed").unwrap();
    std::fs::write(folder.join("00_RIGHTS_CN.txt"), b"CN").unwrap();
    let errata = format!(
        "c2pa4cosplayer errata\r\nreference: 1 -> 2\r\nreason: x / x / x\r\n\r\nfile: 00_RIGHTS_JP.txt\r\noriginal-sha256: {}\r\ncorrected-sha256: {}\r\n",
        sha256_hex(b"JP"),
        sha256_hex(b"JP changed")
    );
    std::fs::write(folder.join("00_RIGHTS_ERRATA.txt"), errata.as_bytes()).unwrap();
    let jws = id
        .keystore
        .with_signing_key(|k| IdentitySigner::sign_with(k, &certs, errata.as_bytes()))
        .unwrap();
    std::fs::write(
        folder.join("00_RIGHTS_ERRATA.txt.sig"),
        serde_json::to_vec_pretty(&jws).unwrap(),
    )
    .unwrap();
    let hashes: Vec<(String, core_common::Hash)> = enclosure
        .iter()
        .map(|(n, h)| {
            let mut a = [0u8; 32];
            a.copy_from_slice(&unhex(h));
            (n.clone(), a)
        })
        .collect();
    let rust = core_rights::EnclosureVerifier::verify(&folder, &hashes, Some(&cur.root_cert));
    let out = node(&[
        "site/src/verify/cli.mjs",
        "enclosure",
        results["jpg"].to_str().unwrap(),
        folder.to_str().unwrap(),
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    let list = |k: &str| -> Vec<String> {
        v[k].as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(list("matched"), rust.matched);
    assert_eq!(list("mismatched"), rust.mismatched);
    assert_eq!(list("missing"), rust.missing);
    assert_eq!(list("extra"), rust.extra);
    assert_eq!(rust.errata.len(), 1);
    assert!(
        matches!(&rust.errata[0].1, core_rights::ErrataVerdict::Legitimate(h) if h.is_empty()),
        "{:?}",
        rust.errata
    );
    assert_eq!(v["errata"][0]["verdict"], "legitimate", "{v}");

    // 手で壊した署名は両方とも「確かめられない」
    std::fs::write(
        folder.join("00_RIGHTS_ERRATA.txt"),
        errata.replace("reason: x", "reason: y").as_bytes(),
    )
    .unwrap();
    let rust2 = core_rights::EnclosureVerifier::verify(&folder, &hashes, Some(&cur.root_cert));
    assert!(matches!(
        rust2.errata[0].1,
        core_rights::ErrataVerdict::NotLegitimate(_)
    ));
    let out = node(&[
        "site/src/verify/cli.mjs",
        "enclosure",
        results["jpg"].to_str().unwrap(),
        folder.to_str().unwrap(),
    ]);
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["errata"][0]["verdict"], "not-legitimate");

    // 形の崩れた `transitions`（core-rights の実装の監査 I1）：Rust と JS の理由が同じ
    std::fs::write(folder.join("00_RIGHTS_ERRATA.txt"), errata.as_bytes()).unwrap();
    let both = |signed_by: &[Vec<u8>], transitions: Value| -> (Vec<String>, Value) {
        let jws = id
            .keystore
            .with_signing_key(|k| IdentitySigner::sign_with(k, signed_by, errata.as_bytes()))
            .unwrap();
        let mut sig = serde_json::to_value(&jws).unwrap();
        sig["transitions"] = transitions;
        std::fs::write(
            folder.join("00_RIGHTS_ERRATA.txt.sig"),
            serde_json::to_vec(&sig).unwrap(),
        )
        .unwrap();
        let rust = core_rights::EnclosureVerifier::verify(&folder, &hashes, Some(&cur.root_cert));
        let reasons = match &rust.errata[0].1 {
            core_rights::ErrataVerdict::NotLegitimate(r) => r.clone(),
            other => panic!("{other:?}"),
        };
        let out = node(&[
            "site/src/verify/cli.mjs",
            "enclosure",
            results["jpg"].to_str().unwrap(),
            folder.to_str().unwrap(),
        ]);
        let v: Value = serde_json::from_slice(&out.stdout).unwrap();
        (reasons, v["errata"][0]["reasons"].clone())
    };
    // 配列でなければ、ルートが一致していても両方とも signature
    let (r, j) = both(&certs, serde_json::json!("x"));
    assert_eq!(r, vec!["signature".to_string()]);
    assert_eq!(j, serde_json::json!(["signature"]));

    // 延ばした後の訂正版（第2章 3.1。同じ鍵の個人のルート）：画像は延ばす前のルート。宣言なしで両方とも正当（ルートは
    // 公開鍵で見る。core-store の決め53、P-6 の段1設計 決め16）
    id.store
        .set_epoch(time::Date::from_calendar_date(2026, time::Month::December, 1).unwrap())
        .unwrap();
    let extended = id.store.current().unwrap();
    assert_ne!(extended.root_cert, cur.root_cert, "延ばした証明書");
    let ext_certs = vec![extended.signing_cert.clone(), extended.root_cert.clone()];
    std::fs::write(folder.join("00_RIGHTS_ERRATA.txt"), errata.as_bytes()).unwrap();
    let jws = id
        .keystore
        .with_signing_key(|k| IdentitySigner::sign_with(k, &ext_certs, errata.as_bytes()))
        .unwrap();
    std::fs::write(
        folder.join("00_RIGHTS_ERRATA.txt.sig"),
        serde_json::to_vec_pretty(&jws).unwrap(),
    )
    .unwrap();
    let rust = core_rights::EnclosureVerifier::verify(&folder, &hashes, Some(&cur.root_cert));
    assert!(
        matches!(&rust.errata[0].1, core_rights::ErrataVerdict::Legitimate(h) if h.is_empty()),
        "{:?}",
        rust.errata
    );
    let out = node(&[
        "site/src/verify/cli.mjs",
        "enclosure",
        results["jpg"].to_str().unwrap(),
        folder.to_str().unwrap(),
    ]);
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["errata"][0]["verdict"], "legitimate", "{v}");

    // 作り直しを経た訂正版（第5章 3.4、第2章 3.6）：画像は作り直す前のルート。訂正版は作り直した後の鍵で署名する。
    // 宣言が無ければ両方とも root、全端末の履歴から選んだ宣言を添えれば両方とも正当で、経た作り直しが同じ
    let rotated = id
        .store
        .rotate_root(core_identity::identity::RotateReason::TwentyYears)
        .unwrap();
    let pool: Vec<core_rights::Transition> = id
        .store
        .root_transitions()
        .into_iter()
        .map(|t| serde_json::from_value(t).unwrap())
        .collect();
    // 起点は画像のルートの指紋（SPKI の SHA-256。core-store の決め53）
    let path = core_rights::transition_path(
        &core_store::jws::root_fingerprint(&cur.root_cert).unwrap(),
        &rotated.root_cert,
        &pool,
    )
    .unwrap();
    assert_eq!(path.len(), 1);
    let new_certs = vec![rotated.signing_cert.clone(), rotated.root_cert.clone()];
    std::fs::write(folder.join("00_RIGHTS_ERRATA.txt"), errata.as_bytes()).unwrap();
    for (ts, expect) in [(Vec::new(), "not-legitimate"), (path, "legitimate")] {
        let jws = id
            .keystore
            .with_signing_key(|k| IdentitySigner::sign_with(k, &new_certs, errata.as_bytes()))
            .unwrap();
        let mut sig = serde_json::to_value(&jws).unwrap();
        if !ts.is_empty() {
            sig["transitions"] = serde_json::to_value(&ts).unwrap();
        }
        std::fs::write(
            folder.join("00_RIGHTS_ERRATA.txt.sig"),
            serde_json::to_vec_pretty(&sig).unwrap(),
        )
        .unwrap();
        let rust = core_rights::EnclosureVerifier::verify(&folder, &hashes, Some(&cur.root_cert));
        let out = node(&[
            "site/src/verify/cli.mjs",
            "enclosure",
            results["jpg"].to_str().unwrap(),
            folder.to_str().unwrap(),
        ]);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let v: Value = serde_json::from_slice(&out.stdout).unwrap();
        let e = &v["errata"][0];
        assert_eq!(e["verdict"], expect, "{v}");
        match &rust.errata[0].1 {
            core_rights::ErrataVerdict::Legitimate(h) if expect == "legitimate" => {
                assert_eq!(h.len(), 1);
                assert_eq!(e["hops"][0]["old_code"], h[0].old_code.as_str());
                assert_eq!(e["hops"][0]["new_code"], h[0].new_code.as_str());
                assert_eq!(e["hops"][0]["at"], h[0].at.as_str());
                assert_eq!(e["hops"][0]["reason"], "twenty_years");
                assert_eq!(h[0].old_code, expected, "旧コードは画像の告知コード");
            }
            core_rights::ErrataVerdict::NotLegitimate(r) if expect == "not-legitimate" => {
                assert_eq!(r, &vec!["root".to_string()]);
                assert_eq!(e["reasons"], serde_json::json!(["root"]));
            }
            other => panic!("{expect}: {other:?}"),
        }
    }
    // 壊れた要素は両方とも transition 0
    let (r, j) = both(&new_certs, serde_json::json!([{ "payload": "x" }]));
    assert_eq!(r, vec!["transition 0".to_string()]);
    assert_eq!(j, serde_json::json!(["transition 0"]));
    let _ = std::fs::remove_dir_all(dir);
}

/// 試験の設計書 04 の D-2 の P-6（P-6 の段1設計 決め30）：c2pa-org の公開の試験ファイル（claim v1。good も bad も箱の形は
/// 保つ）を確かめる頁の JS に通すと、落ちずにマニフェストと署名者の連なりを読む。置き場は `tools/fetch_c2pa_testfiles.py` が
/// 置き、`NRSD_C2PA_SAMPLES` で渡して `--ignored` で流す（CI の test の job）。
#[test]
#[ignore]
fn verify_page_reads_public_samples() {
    let dir = PathBuf::from(
        std::env::var("NRSD_C2PA_SAMPLES").expect("NRSD_C2PA_SAMPLES に見本の置き場"),
    );
    for name in [
        "adobe-20220124-CA.jpg",
        "adobe-20220124-E-sig-CA.jpg",
        "adobe-20220124-E-dat-CA.jpg",
        "nikon-20221019-building.jpeg",
        "truepic-20230212-camera.jpg",
    ] {
        let p = dir.join(name);
        let out = node(&["site/src/verify/cli.mjs", "image", p.to_str().unwrap()]);
        assert!(
            out.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let v: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(v["format"], "jpeg", "{name}");
        assert_eq!(v["hasManifest"], true, "{name}");
        assert_eq!(v["claimVersion"], 1, "{name}");
        assert!(
            v["signer"]["chainLength"].as_u64().unwrap_or(0) >= 1,
            "{name}: {v}"
        );
    }
}

/// 置いた自分の出力（試験の設計書 01 の DT-1-8。core-sign の段1設計 決め68）を確かめる頁の JS に通すと、claim v2、署名者の
/// 名（試験の身元）、期待される告知コード（自己署名の root）が読める。前の版の出力を後の版の頁が読める事を見る。
#[test]
fn verify_page_reads_stored_own_outputs() {
    let dir = root().join("dev/src/core-sign/tests/own-outputs");
    let mut n = 0;
    for e in std::fs::read_dir(&dir).unwrap() {
        let p = e.unwrap().path();
        if !p
            .extension()
            .and_then(|x| x.to_str())
            .is_some_and(|x| ["jpg", "png", "tif", "webp"].contains(&x))
        {
            continue;
        }
        let out = node(&["site/src/verify/cli.mjs", "image", p.to_str().unwrap()]);
        assert!(
            out.status.success(),
            "{}: {}",
            p.display(),
            String::from_utf8_lossy(&out.stderr)
        );
        let v: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(v["hasManifest"], true, "{}", p.display());
        assert_eq!(v["claimVersion"], 2, "{}", p.display());
        assert_eq!(v["signer"]["handle"], "あやD10MARKNAME", "{}", p.display());
        assert!(v["noticeCode"].is_string(), "{}: {v}", p.display());
        assert_eq!(v["selfSignatureChecked"], true, "{}", p.display());
        n += 1;
    }
    // 版ごとに足していく（試験の設計書 04 の D-11）。今は SNS 用1つと受け渡し用4形式
    assert!(n >= 5, "{n}");
}

#[test]
fn node_deed_matches_rust_for_every_scope_and_language() {
    let src = Sources::load(&root()).unwrap();
    let v = vectors::deed_vectors(&src).unwrap();
    for c in v["cases"].as_array().unwrap() {
        for l in LANGS {
            let p = root().join(format!("reference/src/texts/scope.{l}.md"));
            let out = node(&[
                "site/src/verify/cli.mjs",
                "deed",
                c["scope"].as_str().unwrap(),
                p.to_str().unwrap(),
            ]);
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            let got: Value = serde_json::from_slice(&out.stdout).unwrap();
            assert_eq!(got, c["deed"][l], "{} {l}", c["scope"]);
        }
    }
}

// ---- 日付の算術（RFC 9116 の Expires の確かめ用。Howard Hinnant の式）
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}
