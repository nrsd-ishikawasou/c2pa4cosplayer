// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 手順9：P-11 の試験（段1設計 14）。NRSD が置くまで赤いもの：【未記入】の印、入れ方の画像。

use std::collections::BTreeSet;
use std::process::Command;

use crate::{
    glob_matches, identifiers, read, relative_links, repo_root, reuse_toml, sha256_hex,
    tracked_files,
};

const LANGS: [(&str, &str); 3] = [("ja", "## 日本語"), ("zh", "## 中文"), ("en", "## English")];
const ITEMS_JA: [&str; 7] = [
    "### 1. 何ができるか",
    "### 2. ダウンロード",
    "### 3. 入れ方",
    "### 4. 公式版の見分け方",
    "### 5. 照合の手順",
    "### 6. アプリの消し方と記録の扱い",
    "### 7. 関与しないこと・集めないこと",
];
const ITEMS_ZH: [&str; 7] = [
    "### 1. 能做什么",
    "### 2. 下载",
    "### 3. 安装方法",
    "### 4. 如何辨别官方版本",
    "### 5. 比对步骤",
    "### 6. 卸载方法与记录的处理",
    "### 7. 不涉及的事与不收集的信息",
];
const ITEMS_EN: [&str; 7] = [
    "### 1. What it does",
    "### 2. Download",
    "### 3. How to install",
    "### 4. How to tell the official build",
    "### 5. How to check who signed a photo",
    "### 6. Uninstalling and what happens to your records",
    "### 7. What it does not do and does not collect",
];

fn section<'a>(md: &'a str, heading: &str) -> &'a str {
    let start = md
        .find(heading)
        .unwrap_or_else(|| panic!("heading {heading}"));
    let rest = &md[start + heading.len()..];
    let end = rest.find("\n## ").map(|i| i + 1).unwrap_or(rest.len());
    &rest[..end]
}

/// `reuse lint`（REUSE 3.3）。道具が無ければ落とす（飛ばさない）。
#[test]
fn reuse_lint_is_compliant() {
    let bin = std::env::var("REUSE_BIN").unwrap_or_else(|_| "reuse".to_string());
    let out = Command::new(&bin)
        .arg("--root")
        .arg(repo_root())
        .args(["lint", "--lines"])
        .output()
        .unwrap_or_else(|e| panic!("{bin}: {e}（pip で reuse を入れ、REUSE_BIN で場所を渡す）"));
    assert!(
        out.status.success(),
        "reuse lint:\n{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// README は3言語の節を持ち、各節に第9章 5 の①〜⑦が同じ順で並ぶ（段1設計 1）。
#[test]
fn readme_has_three_languages_with_the_seven_items_in_order() {
    let md = read("README.md");
    for ((_, heading), items) in LANGS.iter().zip([&ITEMS_JA, &ITEMS_ZH, &ITEMS_EN]) {
        let sec = section(&md, heading);
        let mut last = 0;
        for item in items.iter() {
            let i = sec
                .find(item)
                .unwrap_or_else(|| panic!("{heading}: {item}"));
            assert!(i >= last, "{heading}: {item} の順");
            last = i;
        }
    }
}

/// 2 の区画（リリースの道具が書き換える）が3言語にある（段1設計 2）。
#[test]
fn readme_has_the_dist_blocks() {
    let md = read("README.md");
    for (lang, heading) in LANGS {
        let sec = section(&md, heading);
        assert!(
            sec.contains(&format!("<!-- dist:{lang}:begin -->")),
            "{lang}"
        );
        assert!(sec.contains(&format!("<!-- dist:{lang}:end -->")), "{lang}");
    }
    assert!(
        section(&md, "## 中文").contains("镜像"),
        "中文の節だけミラー（第9章 5）"
    );
}

/// README の公式の入手先の文（第9章 3.2）と Flathub の識別子、出どころの確かめ方（第11章 6）。
#[test]
fn readme_states_the_official_sources_and_provenance() {
    let md = read("README.md");
    let ja = section(&md, "## 日本語");
    assert!(ja.contains("公式の入手先は、GitHub のリリース、ここに載せた NRSD のミラー、Flathub の3つです。他のサイトで配られているものは公式ではありません。"));
    for (code, heading) in LANGS {
        let sec = section(&md, heading);
        assert!(
            sec.contains("`jp.nrsd.c2pa4cosplayer`"),
            "{heading}: Flathub の識別子"
        );
        // 公式版の見分け方の本は SHA-256 と出どころの証明・リリースの証明で、コード署名は署名がある版だけの手がかり
        // （第9章 DD-9-3。P-11 段1設計 24）
        let lead = match code {
            "ja" => "公式版かどうかは、配布物の SHA-256",
            "zh" => "是否为官方版本，请用安装包的 SHA-256",
            _ => "To tell whether a build is official, check the SHA-256",
        };
        assert!(sec.contains(lead), "{heading}: 見分け方の本");
        assert!(
            sec.contains("gh attestation verify"),
            "{heading}: 出どころの証明"
        );
        // 改変できないリリースの証明（第8章 3.5 の「利用者の確かめ」。P-11 段1設計 決め16）
        assert!(
            sec.contains("gh release verify v"),
            "{heading}: リリースの証明"
        );
        assert!(
            sec.contains("gh release verify-asset v"),
            "{heading}: 手元の配布物とリリース"
        );
        assert!(sec.contains("verify"), "{heading}: 確かめる頁");
    }
}

/// 持ち主の名は追跡のファイル（生成物と試験を除く）の全部で1つ（組織へ移す時に一部だけ替えると赤。P-11 段1設計
/// 決め17・21、段2設計 2026-12-11 の項2・RB1・RB2、2026-12-17 の項）。
#[test]
fn owner_name_is_the_same_everywhere() {
    // 生成物（site/ の site/src の外）と、見本の名を使う試験のファイルは見ない
    let skip = |f: &str| {
        (f.starts_with("site/") && !f.starts_with("site/src/"))
            || f.ends_with("tests.rs")
            || f.ends_with("testing.rs")
            || f.contains("/tests/")
    };
    let mut found: BTreeSet<(String, String)> = BTreeSet::new();
    for f in tracked_files() {
        if skip(&f) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(repo_root().join(&f)) else {
            continue;
        };
        for name in owner_names(&text) {
            found.insert((name, f.clone()));
        }
    }
    let names: BTreeSet<&str> = found.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names.len(), 1, "持ち主の名が1つでない：{found:?}");
    // 殻の取得先（GitHub Pages）も読む（移したリポジトリの Pages は転送されない。P-11 段1設計 決め21）
    assert!(
        found
            .iter()
            .any(|(_, f)| f == "dev/src/app-tauri/src/main.rs"),
        "殻の取得先の名を読んでいない：{found:?}"
    );
}

/// 持ち主の名の形（P-11 段1設計 決め17・21）。当たった名を小文字で返す。
fn owner_names(text: &str) -> Vec<String> {
    let re = regex::Regex::new(
        r"github\.com/([A-Za-z0-9-]+)/c2pa4cosplayer|githubusercontent\.com/([A-Za-z0-9-]+)/c2pa4cosplayer|([A-Za-z0-9-]+)\.github\.io/c2pa4cosplayer|--owner ([A-Za-z0-9-]+)|-R ([A-Za-z0-9-]+)/c2pa4cosplayer",
    )
    .unwrap();
    re.captures_iter(text)
        .filter_map(|c| {
            c.iter()
                .skip(1)
                .flatten()
                .next()
                .map(|m| m.as_str().to_ascii_lowercase())
        })
        .collect()
}

#[test]
fn owner_name_forms_are_read() {
    let text = "https://github.com/Nrsd/c2pa4cosplayer/releases \
                https://raw.githubusercontent.com/nrsd/c2pa4cosplayer/v1/a.png \
                https://NRSD.github.io/c2pa4cosplayer/ \
                gh attestation verify x --owner nrsd \
                gh release verify v1 -R nrsd/c2pa4cosplayer \
                https://iipc.github.io/warc-specifications/ \
                https://github.com/other/thing";
    assert_eq!(owner_names(text), vec!["nrsd"; 5]);
}

/// README の相対リンクと画像の先が存在する（入れ方の画像は NRSD が置くまで赤）。
#[test]
fn readme_links_and_images_exist() {
    let md = read("README.md");
    let root = repo_root();
    let missing: Vec<String> = relative_links(&md)
        .into_iter()
        .filter(|l| !root.join(l).exists())
        .collect();
    assert!(missing.is_empty(), "無い参照先: {missing:?}");
}

/// 【未記入】の印が残っていない（NRSD が置く物の印の見張り。電子メールアドレスは 2026-12-18 に置き、署名の名の行は
/// 2026-12-26 に「—」へ替えた：署名は資格がある時だけ。P-11 段1設計 24）。
#[test]
fn no_unfilled_markers_in_readme_and_security() {
    for f in ["README.md", "SECURITY.md"] {
        let s = read(f);
        let n = s.matches("【未記入").count();
        assert_eq!(n, 0, "{f} に【未記入】が {n} 箇所");
    }
}

/// NOTICE は第11章 9 の表記（製品名、著作権、developed at）だけ。
#[test]
fn notice_is_the_apache_form() {
    let s = read("NOTICE");
    assert_eq!(
        s,
        "c2pa4cosplayer\nCopyright © 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)\n\nThis product includes software developed at\n株式会社流山ソフトウェア開発 (https://nrsd.jp/).\n"
    );
    let lic = read("LICENSE");
    assert!(lic.contains("Apache License") && lic.contains("Version 2.0, January 2004"));
}

/// SECURITY.md：3言語、非公開の報告の2経路、7日、security.txt、Scorecard の語（段1設計 11）。
#[test]
fn security_policy_has_the_required_parts() {
    let s = read("SECURITY.md");
    for (_, heading) in LANGS {
        assert!(s.contains(heading), "{heading}");
    }
    assert!(s.contains("Report a vulnerability"));
    assert!(s.contains("https://c2pa4cosplayer.nrsd.jp/.well-known/security.txt"));
    assert!(s.contains("7 日") || s.contains("7 天") || s.contains("7 days"));
    assert!(s.contains("7 days") && s.contains("disclos") && s.contains("vulnerab"));
    assert!(s.contains("/ja/security") && s.contains("/zh/security") && s.contains("/en/security"));
}

/// REUSE.toml に現れるライセンスの識別子と `LICENSES/` が往復で一致する。
#[test]
fn licenses_dir_matches_the_identifiers_in_use() {
    let r = reuse_toml();
    assert_eq!(r.version, 1);
    let mut used: BTreeSet<String> = BTreeSet::new();
    for a in &r.annotations {
        for e in a.license.as_ref().map(|l| l.all()).unwrap_or_default() {
            used.extend(identifiers(e));
        }
    }
    // 見出しの札そのものをこのファイルに書くと reuse が見出しと読むので、2つに割って組む。
    let tag = ["SPDX-License-", "Identifier:"].concat();
    let re = regex::Regex::new(&format!(r"{tag}\s*([^\n*]+)")).unwrap();
    for f in tracked_files() {
        // 生成物（fixtures 等）は本文にライセンスの一覧を含み得るので見ない
        if f.starts_with("LICENSES/") || f == "REUSE.toml" || f.starts_with("dev/generated/") {
            continue;
        }
        if let Ok(s) = std::fs::read_to_string(repo_root().join(&f)) {
            for c in re.captures_iter(&s).take(1) {
                used.extend(identifiers(c[1].trim().trim_end_matches("-->").trim()));
            }
        }
    }
    let present: BTreeSet<String> = std::fs::read_dir(repo_root().join("LICENSES"))
        .unwrap()
        .map(|e| {
            e.unwrap()
                .file_name()
                .to_string_lossy()
                .trim_end_matches(".txt")
                .to_string()
        })
        .collect();
    assert_eq!(used, present);
}

/// 素材の注記の SHA-256・大きさが実ファイルと合う（第11章 6）。追跡していない物は `assets/runtime/` だけ。
#[test]
fn asset_annotations_match_the_files() {
    let r = reuse_toml();
    let tracked: BTreeSet<String> = tracked_files().into_iter().collect();
    let mut n = 0;
    for a in r.annotations.iter().filter(|a| a.kind.is_some()) {
        let p = a.path.all()[0].to_string();
        let sha = a.sha256.as_deref().expect("nrsd-sha256");
        if tracked.contains(&p) {
            let file = repo_root().join(&p);
            assert_eq!(sha256_hex(&file), sha, "{p}");
            if let Some(size) = a.size {
                assert_eq!(std::fs::metadata(&file).unwrap().len(), size, "{p}");
            }
            n += 1;
        } else {
            assert!(p.starts_with("assets/runtime/"), "追跡していない素材 {p}");
        }
    }
    assert_eq!(n, 11, "モデル3＋フォント7＋合言葉の一覧1（P-8）");
}

/// 注記の path が追跡中のファイルに1つ以上当たる（空振りの注記を残さない）。
#[test]
fn every_annotation_path_matches_a_tracked_file() {
    let r = reuse_toml();
    let tracked = tracked_files();
    for a in &r.annotations {
        for pat in a.path.all() {
            if pat.starts_with("assets/runtime/") {
                continue;
            }
            assert!(
                tracked.iter().any(|f| glob_matches(pat, f)),
                "空振り: {pat}"
            );
        }
    }
    assert!(glob_matches("**/*.json", "ui/package.json"));
    assert!(!glob_matches("*.json", "ui/package.json"));
    assert!(glob_matches("docs/**", "docs/jp/design/fig/a.png"));
}

/// 第1章 10.4「文は英語に固定する」（P-11 の段1設計 決め18。(31)）：本体の源の記録（tracing）の呼びの文（最後の字句）に
/// 仮名・漢字が無い。試験の源（tests.rs・tests の下・testing.rs）は利用者の記録に出ないので見ない。
#[test]
fn log_messages_are_english() {
    let call =
        regex::Regex::new(r"(?s)tracing::(?:trace|debug|info|warn|error)!\((.*?)\);").unwrap();
    let lit = regex::Regex::new(r#""((?:[^"\\]|\\.)*)""#).unwrap();
    let cjk = regex::Regex::new(r"[\p{Hiragana}\p{Katakana}\p{Han}]").unwrap();
    let mut bad = Vec::new();
    for f in tracked_files() {
        let in_src = f.starts_with("dev/src/") || f.starts_with("tools/refbuild/src/");
        if !in_src
            || !f.ends_with(".rs")
            || f.ends_with("tests.rs")
            || f.ends_with("testing.rs")
            || f.contains("/tests/")
        {
            continue;
        }
        let text = read(&f);
        for m in call.captures_iter(&text) {
            let body = m.get(1).unwrap().as_str();
            if let Some(last) = lit.captures_iter(body).last() {
                if cjk.is_match(&last[1]) {
                    let line = text[..m.get(0).unwrap().start()].matches('\n').count() + 1;
                    bad.push(format!("{f}:{line} {}", &last[1]));
                }
            }
        }
    }
    assert!(
        bad.is_empty(),
        "日本語の記録の文 {}:\n{}",
        bad.len(),
        bad.join("\n")
    );
}

/// 第1章 10.4「文は英語に固定する」（P-11 の段1設計 決め19。(36)）：異常検出の説明（`Fault` の `detail`）も記録の1行に
/// 書かれる（`Fault::raise`）。`fault_here!` の字句、`Fault {` の `detail` の字句、名が `fault` で終わる関数の呼びの字句と、
/// その呼びに渡す同じファイルの `const 名: &str` の字に仮名・漢字が無い。
#[test]
fn fault_details_are_english() {
    let here = regex::Regex::new(r"(?s)fault_here!\((.*?)\)").unwrap();
    let block = regex::Regex::new(r"(?s)Fault\s*\{[^}]*?detail:([^\n]*)").unwrap();
    let call = regex::Regex::new(r"\b(\w*fault)\(([^\n]*)").unwrap();
    let ident = regex::Regex::new(r"\b([A-Z][A-Z0-9_]*)\b").unwrap();
    let lit = regex::Regex::new(r#""((?:[^"\\]|\\.)*)""#).unwrap();
    let cjk = regex::Regex::new(r"[\p{Hiragana}\p{Katakana}\p{Han}]").unwrap();
    let mut bad = Vec::new();
    for f in tracked_files() {
        let in_src = f.starts_with("dev/src/") || f.starts_with("tools/refbuild/src/");
        if !in_src
            || !f.ends_with(".rs")
            || f.ends_with("tests.rs")
            || f.ends_with("testing.rs")
            || f.contains("/tests/")
        {
            continue;
        }
        let text = read(&f);
        let line_of = |at: usize| text[..at].matches('\n').count() + 1;
        let cjk_lits = |s: &str| -> Vec<String> {
            lit.captures_iter(s)
                .filter(|l| cjk.is_match(&l[1]))
                .map(|l| l[1].to_string())
                .collect()
        };
        for m in here.captures_iter(&text).chain(block.captures_iter(&text)) {
            for s in cjk_lits(m.get(1).unwrap().as_str()) {
                bad.push(format!("{f}:{} {s}", line_of(m.get(0).unwrap().start())));
            }
        }
        for m in call.captures_iter(&text) {
            let at = m.get(0).unwrap().start();
            // 定義（`fn …fault(`）は呼びでない。`default(`（`unwrap_or_default(` 等）は異常検出でない
            if text[..at].trim_end().ends_with("fn") || m[1].ends_with("default") {
                continue;
            }
            let args = m.get(2).unwrap().as_str();
            for s in cjk_lits(args) {
                bad.push(format!("{f}:{} {s}", line_of(at)));
            }
            for id in ident.captures_iter(args) {
                let decl = format!(r#"const {}: &str = ""#, &id[1]);
                if let Some(p) = text.find(&decl) {
                    let rest = &text[p + decl.len() - 1..];
                    if let Some(l) = lit.captures(rest) {
                        if cjk.is_match(&l[1]) {
                            bad.push(format!("{f}:{} const {} {}", line_of(p), &id[1], &l[1]));
                        }
                    }
                }
            }
        }
    }
    bad.sort();
    bad.dedup();
    assert!(
        bad.is_empty(),
        "日本語の異常検出の説明 {}:\n{}",
        bad.len(),
        bad.join("\n")
    );
}

/// core-common の段1設計 決め58：OS の一時のフォルダーの下の名は `core_common::atomic::unique_temp_path` で作る（工程の番号と
/// 時刻で作ると並んだ呼び手で重なり、片方の後始末がもう片方の物を消す）。試験の源と testing.rs は見ない。
#[test]
fn temp_names_come_from_the_shared_maker() {
    let mut bad = Vec::new();
    for f in tracked_files() {
        let in_src = f.starts_with("dev/src/") || f.starts_with("tools/refbuild/src/");
        if !in_src
            || !f.ends_with(".rs")
            || f.ends_with("tests.rs")
            || f.ends_with("testing.rs")
            || f.contains("/tests/")
            || f == "dev/src/core-common/src/atomic.rs"
        {
            continue;
        }
        let text = read(&f);
        for n in temp_name_sites(&text) {
            bad.push(format!("{f}:{n}"));
        }
    }
    assert!(
        bad.is_empty(),
        "一時の名を自前で作る所:\n{}",
        bad.join("\n")
    );
}

/// 源の字から、OS の一時のフォルダーに `format!` で名を作る所の行の番号（`temp_dir()` の行）。行をまたぐ鎖も拾う。
fn temp_name_sites(text: &str) -> Vec<usize> {
    let re = regex::Regex::new(r"temp_dir\(\)\s*\.join\(\s*format!").unwrap();
    re.find_iter(text)
        .map(|m| text[..m.start()].matches('\n').count() + 1)
        .collect()
}

/// 試験の探し方：rustfmt が鎖を折った形（`temp_dir()` と `.join(format!(` が別の行）も拾う。
#[test]
fn temp_name_sites_see_split_chains() {
    let one = "let p = std::env::temp_dir().join(format!(\"a{}\", 1));\n";
    let split =
        "fn f() {}\nlet p = std::env::temp_dir()\n    .join(format!(\n        \"a{}\", 1));\n";
    assert_eq!(temp_name_sites(one), vec![1]);
    assert_eq!(temp_name_sites(split), vec![2]);
    assert!(temp_name_sites("let p = unique_temp_path(\"a\");\n").is_empty());
}
