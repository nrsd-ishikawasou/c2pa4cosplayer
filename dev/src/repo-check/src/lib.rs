// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! リポジトリの骨格の試験の土台（P-11 README 等、P-10 骨格と CI）。中身の試験は `tests.rs`。

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;

/// リポジトリの最上位（この crate は `dev/src/repo-check`）。
pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .expect("repo root")
}

pub fn read(rel: &str) -> String {
    let p = repo_root().join(rel);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// `git ls-files`（追跡中と、まだ追跡していないが `.gitignore` の下でないファイル）。
pub fn tracked_files() -> Vec<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo_root())
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .output()
        .expect("git ls-files");
    assert!(out.status.success(), "git ls-files failed");
    String::from_utf8(out.stdout)
        .unwrap()
        .split('\0')
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

pub fn sha256_hex(path: &Path) -> String {
    use sha2::{Digest, Sha256};
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut h = Sha256::new();
    h.update(&bytes);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Deserialize)]
#[serde(untagged)]
pub enum OneOrMany {
    One(String),
    Many(Vec<String>),
}

impl OneOrMany {
    pub fn all(&self) -> Vec<&str> {
        match self {
            OneOrMany::One(s) => vec![s.as_str()],
            OneOrMany::Many(v) => v.iter().map(String::as_str).collect(),
        }
    }
}

/// `REUSE.toml` の `[[annotations]]`（REUSE 3.3 の鍵と、素材の目録の `nrsd-` の鍵）。
#[derive(Deserialize)]
pub struct Annotation {
    pub path: OneOrMany,
    #[serde(rename = "SPDX-FileCopyrightText")]
    pub copyright: Option<OneOrMany>,
    #[serde(rename = "SPDX-License-Identifier")]
    pub license: Option<OneOrMany>,
    #[serde(rename = "nrsd-kind")]
    pub kind: Option<String>,
    #[serde(rename = "nrsd-sha256")]
    pub sha256: Option<String>,
    #[serde(rename = "nrsd-size")]
    pub size: Option<u64>,
}

#[derive(Deserialize)]
pub struct Reuse {
    pub version: u64,
    #[serde(default)]
    pub annotations: Vec<Annotation>,
}

pub fn reuse_toml() -> Reuse {
    toml::from_str(&read("REUSE.toml")).expect("REUSE.toml")
}

/// REUSE 3.3 の glob（`*` は `/` 以外、`**` は何でも）を正規表現にする。
pub fn glob_matches(pattern: &str, path: &str) -> bool {
    let mut re = String::from("^");
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '*' => {
                if chars.peek() == Some(&'*') {
                    chars.next();
                    re.push_str(".*");
                } else {
                    re.push_str("[^/]*");
                }
            }
            other => re.push_str(&regex::escape(&other.to_string())),
        }
    }
    re.push('$');
    regex::Regex::new(&re).unwrap().is_match(path)
}

/// SPDX の式に現れるライセンスの識別子（`AND`・`OR`・`WITH`・括弧を除く）。
pub fn identifiers(expr: &str) -> Vec<String> {
    expr.split(|c: char| c.is_whitespace() || c == '(' || c == ')')
        .filter(|t| !t.is_empty() && !matches!(*t, "AND" | "OR" | "WITH"))
        .map(|t| t.trim_end_matches('+').to_string())
        .collect()
}

/// Markdown の相対リンクと画像の先（`http` と `#` は除く。`%20` は戻す）。
pub fn relative_links(md: &str) -> Vec<String> {
    let re = regex::Regex::new(r"\]\(([^)\s]+)\)").unwrap();
    re.captures_iter(md)
        .map(|c| c[1].to_string())
        .filter(|l| !l.starts_with("http") && !l.starts_with('#') && !l.starts_with("mailto:"))
        .map(|l| l.replace("%20", " "))
        .collect()
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_reference;
#[cfg(test)]
mod tests_tools;
#[cfg(test)]
mod tests_assets;
