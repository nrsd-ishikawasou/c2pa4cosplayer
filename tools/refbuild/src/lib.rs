// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! P-6 公開ページの生成（第8章 3.3）。源は `site/src/`・`reference/src/`・`dev/schemas/`、出力は `site/`。
//! 出力は決定的（同じ源から同じバイト列）。`check` は入れてある出力と一致するかを見る（CI の確かめ）。
//! `site/reference/`・`site/tuf/`・`site/update/` は運営者ツール（app-operator）の物で触らない。

pub mod html;
pub mod openacr;
pub mod pages;
pub mod sources;
pub mod vectors;

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub type Result<T> = std::result::Result<T, String>;

pub const LANGS: [&str; 3] = ["ja", "zh", "en"];
pub const BASE_URL: &str = "https://c2pa4cosplayer.nrsd.jp/";
pub const DOMAIN: &str = "c2pa4cosplayer.nrsd.jp";
/// 生成したファイルの一覧（次の生成で古い物を消すため）。
pub const FILES_LIST: &str = "refbuild-files.txt";

/// 生成物：`site/` からの相対パス → 中身。
pub type Output = BTreeMap<String, Vec<u8>>;

/// 源を読んで全部を作る。
pub fn build(root: &Path) -> Result<Output> {
    let src = sources::Sources::load(root)?;
    let mut out = Output::new();
    pages::render_all(&src, &mut out)?;
    vectors::write_vectors(root, &src, &mut out)?;
    let list: Vec<String> = out.keys().cloned().collect();
    let mut text = list.join("\n");
    text.push('\n');
    out.insert(FILES_LIST.to_string(), text.into_bytes());
    Ok(out)
}

/// 出力を `site/` に書き、前回の一覧にあって今回無い物を消す。
pub fn write(root: &Path, out: &Output) -> Result<Vec<String>> {
    let site = root.join("site");
    let mut removed = Vec::new();
    if let Ok(prev) = std::fs::read_to_string(site.join(FILES_LIST)) {
        for p in prev.lines().map(str::trim).filter(|l| !l.is_empty()) {
            if !out.contains_key(p) && site.join(p).is_file() {
                std::fs::remove_file(site.join(p)).map_err(|e| format!("{p}: {e}"))?;
                removed.push(p.to_string());
            }
        }
    }
    for (p, bytes) in out {
        let path = site.join(p);
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
        }
        if std::fs::read(&path).ok().as_deref() != Some(bytes.as_slice()) {
            std::fs::write(&path, bytes).map_err(|e| format!("{p}: {e}"))?;
        }
    }
    Ok(removed)
}

/// 入れてある `site/` と比べる。違い（無い・中身が違う・一覧に無い余り）を返す。空なら一致。
pub fn check(root: &Path) -> Result<Vec<String>> {
    let out = build(root)?;
    let site = root.join("site");
    let mut diffs = Vec::new();
    for (p, bytes) in &out {
        match std::fs::read(site.join(p)) {
            Ok(b) if b == *bytes => {}
            Ok(_) => diffs.push(format!("differs: {p}")),
            Err(_) => diffs.push(format!("missing: {p}")),
        }
    }
    if let Ok(prev) = std::fs::read_to_string(site.join(FILES_LIST)) {
        for p in prev.lines().map(str::trim).filter(|l| !l.is_empty()) {
            if !out.contains_key(p) {
                diffs.push(format!("stale: {p}"));
            }
        }
    }
    Ok(diffs)
}

/// リポジトリの最上位（`reference/src` と `site/src` がある所）。
pub fn find_root(start: &Path) -> Result<PathBuf> {
    let mut p = start.to_path_buf();
    loop {
        if p.join("site/src").is_dir() && p.join("reference/src").is_dir() {
            return Ok(p);
        }
        if !p.pop() {
            return Err("repository root not found (needs site/src and reference/src)".into());
        }
    }
}

/// `site/verify-sha256.txt` の3行を `reference/src/minimum-version.yaml` の `verify_page_sha256` に写す（第8章 3.3・3.4。リリースの手順 02）。
/// 既にある `verify_page_sha256:` の塊（次の最上位の鍵まで）を置き換え、無ければ末尾に足す。戻りは変えたかどうか。
pub fn write_reference_sums(root: &Path, out: &Output) -> Result<bool> {
    let p = root.join("reference/src/minimum-version.yaml");
    let text = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
    let mut block = String::from("verify_page_sha256:\n");
    for lang in LANGS {
        let b = out
            .get(&format!("{lang}/verify.html"))
            .ok_or_else(|| format!("{lang}/verify.html is not built"))?;
        block.push_str(&format!("  {lang}: {}\n", sha256_hex(b)));
    }
    let lines: Vec<&str> = text.lines().collect();
    let mut new_lines: Vec<String> = Vec::new();
    let mut i = 0;
    let mut replaced = false;
    while i < lines.len() {
        if lines[i].starts_with("verify_page_sha256:") {
            new_lines.push(block.trim_end().to_string());
            i += 1;
            while i < lines.len() && (lines[i].starts_with(' ') || lines[i].is_empty()) {
                i += 1;
            }
            replaced = true;
            continue;
        }
        new_lines.push(lines[i].to_string());
        i += 1;
    }
    let mut new_text = new_lines.join("\n");
    new_text.push('\n');
    if !replaced {
        new_text.push_str(
            "# 「確かめる」頁の SHA-256（第8章 3.3）。`refbuild sums --write-reference` が書く。\n",
        );
        new_text.push_str(&block);
    }
    if new_text == text {
        return Ok(false);
    }
    std::fs::write(&p, new_text).map_err(|e| format!("{}: {e}", p.display()))?;
    Ok(true)
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    let h = sha2::Sha256::digest(bytes);
    h.iter().map(|b| format!("{b:02x}")).collect()
}
