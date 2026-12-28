// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 手順9：P-8 同梱の素材（残り）の試験（段1設計）。合言葉の一覧、初版の包みと TUF の root、仮の絵の一覧。
//! 設計どおり赤（NRSD が置くまで）：`bundled_reference_and_root_exist`・`bundled_art_is_real`・
//! `shell_has_no_unfilled_markers`（tools/known_red.txt）。`flathub_screenshots_exist` は 2026-12-29 に4枚を置いて緑。

use crate::{read, repo_root, reuse_toml, sha256_hex};

/// 第8章 5.2 の1：よく使われる合言葉の一覧は10万件、同梱、出典は素材の目録。
#[test]
fn passphrase_list_has_100000_entries_and_is_in_the_inventory() {
    let p = repo_root().join("assets/passwords/common.txt");
    let text = std::fs::read_to_string(&p).expect("assets/passwords/common.txt");
    let n = text.lines().filter(|l| !l.trim().is_empty()).count();
    assert_eq!(n, 100_000, "10万件");
    assert!(
        text.lines().any(|l| l == "password"),
        "よく使われる物が入っている"
    );
    let reuse = reuse_toml();
    let a = reuse
        .annotations
        .iter()
        .find(|a| a.path.all().contains(&"assets/passwords/common.txt"))
        .expect("REUSE.toml の注記");
    assert_eq!(a.kind.as_deref(), Some("passwords"));
    assert_eq!(a.sha256.as_deref(), Some(sha256_hex(&p).as_str()));
    assert_eq!(a.size, Some(std::fs::metadata(&p).unwrap().len()));
    // tauri の resources に入る（core-backup が assets_dir/passwords/common.txt を読む）
    let conf = read("dev/src/app-tauri/tauri.conf.json");
    assert!(conf.contains("\"../../../assets/passwords\": \"assets/passwords\""));
}

/// 第8章 3.4「同梱の包み」・第9章 4.3「root.json を内に持つ」：組み込みの元（公開ページの源の TUF の root と包み）は
/// NRSD が運営者ツールで写しに書いて commit する（赤のまま＝穴）。殻の資源へは組む前に `tools/bundle_assets.py` が
/// 写すので、`assets/` ではなく元を見る（P-9 の段1設計 決め32）。
#[test]
fn bundled_reference_and_root_exist() {
    let root = repo_root();
    assert!(
        root.join("site/tuf/1.root.json").is_file(),
        "site/tuf/1.root.json が無い（nrsd-operator tuf-init。NRSD）"
    );
    let has_bundle = std::fs::read_dir(root.join("site/reference"))
        .map(|rd| {
            rd.flatten().any(|e| {
                e.file_name()
                    .to_str()
                    .is_some_and(|n| n.parse::<u32>().is_ok())
                    && e.path().join("index.json").is_file()
            })
        })
        .unwrap_or(false);
    assert!(
        has_bundle,
        "site/reference/<版>/index.json が無い（nrsd-operator build。NRSD）"
    );
}

/// 殻に組み込む NRSD の値（更新の電子署名の公開鍵、取得先のミラーの根）が置かれるまで赤（第9章 4.1 の段3、第1章 4.2。
/// P-9 の段1設計 決め31。置き方は手順書 02 の前提と 03 の作る段）。
#[test]
fn shell_has_no_unfilled_markers() {
    let f = "dev/src/app-tauri/src/main.rs";
    let n = read(f).matches("【未記入").count();
    assert_eq!(
        n, 0,
        "{f} に【未記入】が {n} 箇所（UPDATE_PUBKEY・SOURCES。手順書 02・03）"
    );
}

/// 仮の絵（assets/placeholders.txt）が無くなるまで赤（第10章 DD-10-1・DD-10-2 の本物の絵は NRSD）。
#[test]
fn bundled_art_is_real() {
    let text = read("assets/placeholders.txt");
    let rows: Vec<&str> = text
        .lines()
        .map(|l| l.split('#').next().unwrap().trim())
        .filter(|l| !l.is_empty())
        .collect();
    for r in &rows {
        assert!(repo_root().join(r).exists(), "{r} は一覧にあるが無い");
    }
    assert!(
        rows.is_empty(),
        "仮の絵が {} 件残っている：{rows:?}",
        rows.len()
    );
}

/// Flathub の screenshot（metainfo の image が指す PNG）が置かれるまで赤（Flathub は screenshot を求める。撮るのは NRSD：
/// 手順書 02 の「Flathub の screenshot」。P-9 の段1設計 決め38）。
#[test]
fn flathub_screenshots_exist() {
    let xml = read("dev/flatpak/jp.nrsd.c2pa4cosplayer.metainfo.xml");
    let re = regex::Regex::new(
        r"<image>https://raw\.githubusercontent\.com/[A-Za-z0-9-]+/c2pa4cosplayer/[^/<]+/([^<]+)</image>",
    )
    .unwrap();
    let paths: Vec<&str> = re
        .captures_iter(&xml)
        .map(|c| c.get(1).unwrap().as_str())
        .collect();
    assert!(!paths.is_empty(), "metainfo に screenshot の image が無い");
    let missing: Vec<&str> = paths
        .iter()
        .copied()
        .filter(|p| {
            !p.starts_with("dev/flatpak/screenshots/")
                || !std::fs::read(repo_root().join(p))
                    .is_ok_and(|b| b.starts_with(b"\x89PNG\r\n\x1a\n"))
        })
        .collect();
    assert!(
        missing.is_empty(),
        "Flathub の screenshot（PNG）が無い：{missing:?}（手順書 02）"
    );
}
